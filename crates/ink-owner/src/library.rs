//! The local library: drafts, recent designs with thumbnails, and recovery copies.
//!
//! Several Ink processes share one folder. The catalogue is changed under a lock, and drafts and
//! recovery copies each have a lock of their own that ends with the process using them.

mod chats;
mod checkpoints;
mod recovery;
pub use chats::ChatStore;
pub use checkpoints::{FrozenCheckpoint, NamedCheckpoint};
pub use recovery::{RecoveryAuthor, RecoveryDetails, RecoveryOriginal};

use crate::storage::{
    ExternalChange, Fingerprint, Project, Trouble, compare, fold, lock, parse, write_own,
};
use crate::{Checkpoint, Home, Owner, activity, history};
use anyhow::{Context, Result, anyhow, bail, ensure};
use ink_model::Document;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, Metadata, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const RECENT_FILES: usize = 200;
const RECOVERY: &str = "recovery";
/// A lock without its file can belong to a session that has not written anything yet.
const LOCK_GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// Saving updates the catalogue, so another process that hangs must not hold it up for good.
const CATALOGUE_WAIT: Duration = Duration::from_secs(5);

/// Where a design is kept.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    File(PathBuf),
    /// An untitled design in the library, by its library id. This is not the document id.
    Draft(String),
}

/// Whether a design holds nothing yet, whatever it is called.
pub(crate) fn is_blank(document: &Document) -> bool {
    *document
        == Document {
            id: document.id.clone(),
            name: document.name.clone(),
            ..Document::default()
        }
}

/// What to open after the current owner has released its locks.
#[derive(Serialize, Deserialize)]
pub enum Reopen {
    Stored(Place),
    Recovery(String),
    Blank,
}

impl Owner {
    pub fn close_for_restart(&self) -> Result<Reopen> {
        self.close()?;
        let store = self.store.lock();
        if self.dirty() {
            let slot = store.home.slot.as_ref().context("no recovery copy")?;
            ensure!(store.kept == Some(self.revision()), "unsaved edits changed");
            return Ok(Reopen::Recovery(slot.id.clone()));
        }
        let place = store.place().context("no file or draft")?;
        // An untouched new draft has a lock but no file.
        if matches!(place, Place::Draft(_))
            && store
                .home
                .project
                .as_ref()
                .is_some_and(|p| p.seen.is_none())
        {
            return Ok(Reopen::Blank);
        }
        Ok(Reopen::Stored(place))
    }
}

impl Place {
    /// The place of a file as owners report it, so that places can be compared.
    pub fn file(path: &Path) -> Result<Self> {
        Project::normalize(path).map(Self::File)
    }

    fn key(&self) -> String {
        match self {
            Self::File(path) => fold(path),
            Self::Draft(id) => format!("draft:{id}"),
        }
    }
}

/// A design to show on Home. Times are Unix milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub place: Place,
    pub name: String,
    pub opened: u64,
    pub edited: u64,
    pub created: u64,
    pub size: u64,
    pub pages: usize,
    pub layers: usize,
    /// A PNG of the first page with a transparent background.
    pub thumbnail: Option<PathBuf>,
    /// The file is not there now. Its drive or network folder may only be disconnected.
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Opened,
    Edited,
    Created,
    Name,
    Size,
}

pub fn sort(entries: &mut [Entry], by: Sort, descending: bool) {
    let name = |entry: &Entry| entry.name.to_lowercase();
    entries.sort_by(|a, b| {
        let order = match by {
            Sort::Opened => a.opened.cmp(&b.opened),
            Sort::Edited => a.edited.cmp(&b.edited),
            Sort::Created => a.created.cmp(&b.created),
            Sort::Name => name(a).cmp(&name(b)),
            Sort::Size => a.size.cmp(&b.size),
        };
        let order = if descending { order.reverse() } else { order };
        order
            .then_with(|| name(a).cmp(&name(b)))
            .then_with(|| a.place.cmp(&b.place))
    });
}

/// Unsaved work left by a session that ended without saving or discarding it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recovery {
    pub id: String,
    pub name: String,
    /// The file the work belongs to.
    pub path: Option<PathBuf>,
    pub document: String,
    pub revision: u64,
    /// When the copy was written, in Unix milliseconds.
    pub kept: u64,
    /// The file is gone or has other contents than the ones this work began from.
    pub changed_on_disk: bool,
}

pub struct Restored {
    pub owner: Owner,
    /// The original was gone or in use, so the work came back as a new draft.
    pub separate: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Card {
    place: Place,
    name: String,
    opened: u64,
    pages: usize,
    layers: usize,
    #[serde(default)]
    thumbnail: Option<String>,
    /// The file contents the thumbnail shows.
    #[serde(default)]
    drawn: Option<Fingerprint>,
}

#[derive(Default, Serialize, Deserialize)]
struct Catalogue {
    entries: BTreeMap<String, Card>,
}

/// First line of a recovery copy. The document follows on the next line.
#[derive(Serialize, Deserialize)]
struct Header {
    name: String,
    path: Option<PathBuf>,
    document: String,
    revision: u64,
    kept: u64,
    base: Option<Fingerprint>,
    #[serde(default)]
    base_version: Option<u32>,
}

#[derive(Clone)]
pub struct Library {
    pub(crate) root: Arc<Path>,
}

impl Library {
    pub fn read_session<T: serde::de::DeserializeOwned>(&self) -> Result<Option<T>> {
        match fs::read(self.root.join("dev-session.json")) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn write_session(&self, session: &impl Serialize) -> Result<()> {
        write_own(
            &self.root.join("dev-session.json"),
            &serde_json::to_vec(session)?,
        )
    }

    /// The user's library, or the one named by `INK_DATA_DIR`.
    pub fn open_default() -> Result<Self> {
        Self::at(&Self::default_root()?)
    }

    /// Ink's data folder, which might not exist yet.
    pub fn default_root() -> Result<PathBuf> {
        if let Some(path) = std::env::var_os("INK_DATA_DIR").filter(|path| !path.is_empty()) {
            return Ok(path.into());
        }
        #[cfg(windows)]
        let data = std::env::var_os("LOCALAPPDATA")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .context("Windows has no local data folder")?;
        #[cfg(target_os = "macos")]
        let data = std::env::home_dir()
            .filter(|path| path.is_absolute())
            .context("macOS has no home folder for this user")?
            .join("Library/Application Support");
        Ok(data.join("Ink"))
    }

    pub fn at(root: &Path) -> Result<Self> {
        for folder in ["drafts", RECOVERY, "thumbnails"] {
            fs::create_dir_all(root.join(folder)).context("Ink’s library is unavailable")?;
        }
        let library = Self {
            root: root.canonicalize()?.into(),
        };
        library.sweep();
        Ok(library)
    }

    /// Starts a draft. A blank one takes no space until its first edit.
    pub fn create(&self, document: Document) -> Result<Owner> {
        let blank = is_blank(&document);
        self.create_draft(document, blank, history::Past::default())
    }

    fn create_draft(
        &self,
        document: Document,
        blank: bool,
        history: history::Past,
    ) -> Result<Owner> {
        let id = Uuid::new_v4().to_string();
        Owner::start_with_history(
            document,
            Home {
                project: Some(Project::acquire(&self.draft(&id)?)?),
                draft: Some(id),
                library: Some(self.clone()),
                clean: blank,
                ..Home::default()
            },
            history,
        )
    }

    /// Opens a design that exists. Fails without side effects when any owner already has it open.
    pub fn open(&self, place: &Place) -> Result<Owner> {
        let (path, draft) = match place {
            Place::File(path) => {
                let path = Project::normalize(path)?;
                let id = self.draft_at(&path);
                (path, id)
            }
            Place::Draft(id) => (self.draft(id)?, Some(id.clone())),
        };
        ensure!(path.try_exists()?, Trouble::Missing);
        let mut project = Project::acquire(&path)?;
        let document = project.read()?;
        let owner = Owner::start(
            document,
            Home {
                project: Some(project),
                draft,
                library: Some(self.clone()),
                clean: true,
                ..Home::default()
            },
        )?;
        let (place, document) = (owner.status().place, owner.snapshot().document);
        if let Some(place) = place {
            self.note(self.record(&place, &document, true));
        }
        Ok(owner)
    }

    /// Recent files and every draft, most recently opened first. Reads the disk for each one.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let mut cards = self.catalogue()?.entries;
        for id in self.names("drafts", "ink")? {
            let place = Place::Draft(id.clone());
            if cards.contains_key(&place.key()) {
                continue;
            }
            // The catalogue was lost, or the process ended before it was updated.
            let Ok(document) = read_document(&self.draft(&id)?) else {
                continue;
            };
            // A full disk must not hide the drafts that are on it.
            self.note(self.record(&place, &document, false));
            cards.insert(place.key(), card(&place, &document));
        }
        let cards: Vec<_> = cards
            .into_values()
            .filter_map(|card| {
                let path = match &card.place {
                    Place::File(path) => path.clone(),
                    Place::Draft(id) => self.draft(id).ok()?,
                };
                Some((path, card))
            })
            .collect();
        let mut found = look(cards.iter().map(|(path, _)| path.as_path()));
        let mut entries: Vec<_> = cards
            .iter()
            .filter_map(|(path, card)| {
                let meta = found.remove(path.as_path());
                let card = card.clone();
                if meta.is_none() && matches!(card.place, Place::Draft(_)) {
                    return None;
                }
                let time = |time: Option<std::io::Result<SystemTime>>| {
                    time.and_then(Result::ok).map_or(0, millis)
                };
                Some(Entry {
                    name: match &card.place {
                        Place::File(path) => path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        Place::Draft(_) => card.name,
                    },
                    opened: card.opened,
                    edited: time(meta.as_ref().map(fs::Metadata::modified)),
                    created: time(meta.as_ref().map(fs::Metadata::created)),
                    size: meta.as_ref().map_or(0, fs::Metadata::len),
                    pages: card.pages,
                    layers: card.layers,
                    thumbnail: card
                        .thumbnail
                        .map(|name| self.thumbnail(&name))
                        .filter(|path| path.exists()),
                    missing: meta.is_none(),
                    place: card.place,
                })
            })
            .collect();
        sort(&mut entries, Sort::Opened, true);
        Ok(entries)
    }

    pub(super) fn activity_paths(&self, place: &Place) -> Option<(PathBuf, PathBuf)> {
        let design = match place {
            Place::File(path) => path.clone(),
            Place::Draft(id) => self.draft(id).ok()?,
        };
        let history = history::path(Some(self), &design)?;
        Some((design, history))
    }

    /// Check a listed entry's cached summary off the UI thread, without reading either file.
    pub fn activity_stamp(&self, place: &Place) -> Option<activity::ActivityStamp> {
        let (design, history) = self.activity_paths(place)?;
        activity::ActivityStamp::read(&design, &history)
    }

    /// Read saved activity for Home off the UI thread, without opening a session or taking a lease.
    pub fn saved_activity(&self, place: &Place) -> Option<activity::Log> {
        let (design, history) = self.activity_paths(place)?;
        let stamp = activity::ActivityStamp::read(&design, &history)?;
        let contents = {
            let (bytes, _) = crate::storage::read_whole(&design).ok()?;
            history::contents(&bytes)
        };
        let log = activity::Log::read(&history, contents);
        (!log.events.is_empty() && activity::ActivityStamp::read(&design, &history)? == stamp)
            .then_some(log)
    }

    /// Takes a file off the recent list. The file stays where it is.
    pub fn forget(&self, place: &Place) -> Result<()> {
        ensure!(
            matches!(place, Place::File(_)),
            "drafts are always listed; delete the draft instead"
        );
        self.remove(place)
    }

    /// Deletes a draft for good. Fails while it is open.
    pub fn delete_draft(&self, id: &str) -> Result<()> {
        let project = Project::acquire(&self.draft(id)?)?;
        self.erase_draft(id, project)?;
        self.delete_draft_chats(id)
    }

    pub(crate) fn erase_draft(&self, id: &str, project: Project) -> Result<()> {
        match fs::remove_file(&project.path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).context("the draft could not be deleted");
            }
            _ => {}
        }
        // Draft ids are never reused, so nobody can be waiting for this lock.
        if let Some(path) = history::path(Some(self), &project.path) {
            let _ = activity::remove(&path);
            let _ = fs::remove_file(&path);
            let _ = fs::remove_dir_all(path.with_extension("ready"));
        }
        let _ = fs::remove_file(project.path.with_extension("ink.lock"));
        self.remove(&Place::Draft(id.to_owned()))
    }

    /// Unsaved work from sessions that are no longer running, newest first.
    pub fn recoveries(&self) -> Result<Vec<Recovery>> {
        let mut found = Vec::new();
        for id in self.names(RECOVERY, RECOVERY)? {
            // One copy that can't be examined must not hide the others.
            if !Slot::is_free(&self.slot(&id, "lock")).unwrap_or(false) {
                continue;
            }
            // An unreadable copy stays on disk for a newer version of Ink.
            let Ok((header, _)) = read_header(&self.slot(&id, RECOVERY)) else {
                continue;
            };
            let changed_on_disk = match (&header.path, header.base) {
                (Some(path), Some(base)) => compare(path, base, None).is_ok_and(|now| now.is_err()),
                _ => false,
            };
            found.push(Recovery {
                id,
                name: header.name,
                path: header.path,
                document: header.document,
                revision: header.revision,
                kept: header.kept,
                changed_on_disk,
            });
        }
        found.sort_by(|a, b| b.kept.cmp(&a.kept).then_with(|| a.id.cmp(&b.id)));
        Ok(found)
    }

    /// Reopens unsaved work on its original file, still unsaved. The file itself is not written.
    pub fn restore(&self, id: &str) -> Result<Restored> {
        let slot = Slot::claim(self, id)?;
        let (header, mut rest) = read_header(&slot.path)?;
        let mut bytes = Vec::new();
        rest.read_to_end(&mut bytes)?;
        drop(rest);
        let mut document = parse(&bytes)?;
        let saved = history::load(
            &slot.path.with_extension("history"),
            &document,
            history::contents(&bytes),
        );
        drop(bytes);

        if let Some((mut project, base)) = original(&header) {
            project.seen = Some(base);
            let external = project.check(None)?;
            let place = Place::File(project.path.clone());
            let owner = Owner::start_with_history(
                document,
                Home {
                    project: Some(project),
                    library: Some(self.clone()),
                    slot: Some(slot),
                    restored_from: Some(header.base_version.unwrap_or(1)),
                    external,
                    ..Home::default()
                },
                saved,
            )?;
            self.note(self.record(&place, &owner.snapshot().document, true));
            return Ok(Restored {
                owner,
                separate: false,
            });
        }

        // The original may be open elsewhere under the same id.
        document.id = Uuid::new_v4().to_string();
        let owner = self.create_draft(document, false, saved)?;
        // The draft must be on disk before its only other copy goes.
        owner.keep()?;
        slot.clear()?;
        Ok(Restored {
            owner,
            separate: true,
        })
    }

    pub fn discard_recovery(&self, id: &str) -> Result<()> {
        Slot::claim(self, id)?.clear()
    }

    /// Notes what a design holds now. Only `opened` moves it up the recent list.
    pub(crate) fn record(&self, place: &Place, document: &Document, opened: bool) -> Result<()> {
        self.change(|entries| {
            let old = entries.remove(&place.key());
            let mut card = card(place, document);
            if let Some(old) = old {
                card.thumbnail = old.thumbnail;
                card.drawn = old.drawn;
                if !opened {
                    card.opened = old.opened;
                }
            }
            entries.insert(place.key(), card);
            prune(entries)
        })
    }

    /// Follows a design to a new place, keeping its history and thumbnail.
    pub(crate) fn moved(&self, from: &Place, to: &Place, document: &Document) -> Result<()> {
        self.change(|entries| {
            let mut card = card(to, document);
            if let Some(old) = entries.remove(&from.key()) {
                card.opened = old.opened;
                card.thumbnail = old.thumbnail;
                card.drawn = old.drawn;
            }
            let replaced = entries.insert(to.key(), card);
            replaced
                .and_then(|card| card.thumbnail)
                .into_iter()
                .collect()
        })
    }

    /// Whether the thumbnail already shows these file contents.
    pub(crate) fn is_drawn(&self, place: &Place, contents: Fingerprint) -> bool {
        self.catalogue().is_ok_and(|catalogue| {
            catalogue.entries.get(&place.key()).is_some_and(|card| {
                card.drawn
                    .is_some_and(|drawn| drawn.same_contents(&contents))
                    && card
                        .thumbnail
                        .as_ref()
                        .is_none_or(|name| self.thumbnail(name).exists())
            })
        })
    }

    pub(crate) fn set_thumbnail(
        &self,
        place: &Place,
        png: Option<&[u8]>,
        contents: Option<Fingerprint>,
    ) -> Result<()> {
        // A new name each time, so a viewer never shows a cached older picture.
        let name = png
            .map(|png| {
                let name = Uuid::new_v4().to_string();
                write_own(&self.thumbnail(&name), png).map(|()| name)
            })
            .transpose()?;
        self.change(|entries| match entries.get_mut(&place.key()) {
            Some(card) => {
                card.drawn = contents;
                std::mem::replace(&mut card.thumbnail, name)
                    .into_iter()
                    .collect()
            }
            // The design was moved or removed while its picture was drawn.
            None => name.into_iter().collect(),
        })
    }

    /// The library is a convenience, so a failure there never fails the user's own save.
    pub(crate) fn note(&self, result: Result<()>) {
        if let Err(error) = result {
            eprintln!("ink-owner: the recent designs list was not updated: {error:#}");
        }
    }

    fn remove(&self, place: &Place) -> Result<()> {
        self.change(|entries| {
            entries
                .remove(&place.key())
                .and_then(|card| card.thumbnail)
                .into_iter()
                .collect()
        })
    }

    /// Edits the catalogue. The edit returns thumbnails that are no longer used.
    fn change(&self, edit: impl FnOnce(&mut BTreeMap<String, Card>) -> Vec<String>) -> Result<()> {
        let _lock = self.lock_index("library.lock")?;
        let mut catalogue = self.catalogue()?;
        let unused = edit(&mut catalogue.entries);
        write_own(
            &self.root.join("library.json"),
            &serde_json::to_vec_pretty(&catalogue)?,
        )?;
        for name in unused {
            let _ = fs::remove_file(self.thumbnail(&name));
        }
        Ok(())
    }

    fn lock_index(&self, name: &str) -> Result<File> {
        Self::lock_at(&self.root, name)
    }

    pub(crate) fn lock_at(root: &Path, name: &str) -> Result<File> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(name))?;
        let began = Instant::now();
        while let Err(error) = lock.try_lock() {
            match error {
                TryLockError::WouldBlock if began.elapsed() < CATALOGUE_WAIT => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                TryLockError::WouldBlock => bail!("another Ink process is holding the list"),
                TryLockError::Error(error) => return Err(error.into()),
            }
        }
        Ok(lock)
    }

    fn catalogue(&self) -> Result<Catalogue> {
        let path = self.root.join("library.json");
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Catalogue::default()),
            Err(error) => return Err(error).context("the recent designs list is unavailable"),
        };
        Ok(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // Drafts are found again from their files. Keep the damaged list for inspection.
            let _ = fs::copy(&path, self.root.join("library.damaged.json"));
            Catalogue::default()
        }))
    }

    fn draft(&self, id: &str) -> Result<PathBuf> {
        Ok(self
            .root
            .join("drafts")
            .join(format!("{}.ink", checked(id)?)))
    }

    /// The draft a path leads to, when someone opens one from its folder.
    fn draft_at(&self, path: &Path) -> Option<String> {
        let id = path.file_stem()?.to_str()?;
        (path.parent()? == self.root.join("drafts") && checked(id).is_ok()).then(|| id.to_owned())
    }

    fn slot(&self, id: &str, extension: &str) -> PathBuf {
        self.root.join(RECOVERY).join(format!("{id}.{extension}"))
    }

    fn thumbnail(&self, name: &str) -> PathBuf {
        self.root.join("thumbnails").join(format!("{name}.png"))
    }

    /// Library ids of the files with an extension in one of the library's folders.
    fn names(&self, folder: &str, extension: &str) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for file in fs::read_dir(self.root.join(folder))? {
            let path = file?.path();
            if path.extension().is_some_and(|ext| ext == extension)
                && let Some(id) = path.file_stem().and_then(|stem| stem.to_str())
                && checked(id).is_ok()
            {
                names.push(id.to_owned());
            }
        }
        Ok(names)
    }

    /// Removes locks left by crashed sessions that had nothing to keep, and files they were still
    /// writing.
    fn sweep(&self) {
        self.sweep_checkpoints();
        activity::sweep(self);
        for folder in ["", "drafts", RECOVERY, "thumbnails", "history", "chats"] {
            for file in fs::read_dir(self.root.join(folder))
                .into_iter()
                .flatten()
                .flatten()
            {
                let name = file.file_name();
                let staged = name
                    .to_str()
                    .is_some_and(|name| name.starts_with(".ink-") && name.ends_with(".tmp"));
                if staged && is_old(&file) {
                    let _ = fs::remove_file(file.path());
                }
            }
        }
        for (folder, kept, suffix) in [
            ("drafts", "ink", ".ink.lock"),
            (RECOVERY, RECOVERY, ".lock"),
        ] {
            let folder = self.root.join(folder);
            for file in fs::read_dir(&folder).into_iter().flatten().flatten() {
                let name = file.file_name();
                let Some(id) = name.to_str().and_then(|name| name.strip_suffix(suffix)) else {
                    continue;
                };
                if is_old(&file)
                    && checked(id).is_ok()
                    && !folder.join(format!("{id}.{kept}")).exists()
                    && let Ok(Some(_held)) = lock(&file.path())
                {
                    let _ = fs::remove_file(file.path());
                }
            }
        }
    }
}

/// Library ids become file names, and places can come from saved settings.
fn checked(id: &str) -> Result<&str> {
    ensure!(Uuid::parse_str(id).is_ok(), "'{id}' is not a library id");
    Ok(id)
}

fn card(place: &Place, document: &Document) -> Card {
    Card {
        place: place.clone(),
        name: document.name.clone(),
        opened: now(),
        pages: document.pages.len(),
        layers: document.nodes.len(),
        thumbnail: None,
        drawn: None,
    }
}

fn is_old(file: &fs::DirEntry) -> bool {
    file.metadata()
        .and_then(|meta| meta.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > LOCK_GRACE))
}

/// Looks at files on every drive and share at once. One that is disconnected takes long to say so,
/// so it is asked only once.
fn look<'a>(paths: impl Iterator<Item = &'a Path>) -> HashMap<&'a Path, Metadata> {
    let mut roots: BTreeMap<&Path, Vec<&Path>> = BTreeMap::new();
    for path in paths {
        roots
            .entry(path.ancestors().last().unwrap_or(path))
            .or_default()
            .push(path);
    }
    std::thread::scope(|scope| {
        let looks: Vec<_> = roots
            .into_iter()
            .map(|(root, paths)| {
                scope.spawn(move || {
                    let gone = fs::metadata(root)
                        .is_err_and(|error| error.kind() != ErrorKind::PermissionDenied);
                    paths
                        .into_iter()
                        .take_while(|_| !gone)
                        .filter_map(|path| Some((path, fs::metadata(path).ok()?)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        looks
            .into_iter()
            .flat_map(|look| look.join().unwrap_or_default())
            .collect()
    })
}

/// Drops the oldest files beyond the limit and returns their thumbnails. Drafts always stay.
fn prune(entries: &mut BTreeMap<String, Card>) -> Vec<String> {
    let mut files: Vec<_> = entries
        .iter()
        .filter(|(_, card)| matches!(card.place, Place::File(_)))
        .map(|(key, card)| (card.opened, key.clone()))
        .collect();
    files.sort_by(|a, b| match b.0.cmp(&a.0) {
        Ordering::Equal => a.1.cmp(&b.1),
        order => order,
    });
    files
        .into_iter()
        .skip(RECENT_FILES)
        .filter_map(|(_, key)| entries.remove(&key)?.thumbnail)
        .collect()
}

/// The file some unsaved work belongs to, when it is there and free.
fn original(header: &Header) -> Option<(Project, Fingerprint)> {
    let (path, base) = (header.path.as_ref()?, header.base?);
    if !path.try_exists().ok()? {
        return None;
    }
    Some((Project::acquire(path).ok()?, base))
}

fn read_document(path: &Path) -> Result<Document> {
    Ok(serde_json::from_reader(BufReader::new(File::open(path)?))?)
}

fn read_header(path: &Path) -> Result<(Header, impl Read + use<>)> {
    let mut file = BufReader::new(File::open(path)?);
    let mut line = Vec::new();
    file.read_until(b'\n', &mut line)?;
    let header =
        serde_json::from_slice(&line).map_err(|error| anyhow!(error).context(Trouble::Damaged))?;
    Ok((header, file))
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

pub(crate) fn now() -> u64 {
    millis(SystemTime::now())
}

/// One session's recovery copy. Holding its lock marks the session as running.
pub(crate) struct Slot {
    id: String,
    pub(crate) path: PathBuf,
    lock: PathBuf,
    _lease: File,
}

impl Slot {
    pub fn new(library: &Library) -> Result<Self> {
        Self::claim(library, &Uuid::new_v4().to_string())
    }

    fn claim(library: &Library, id: &str) -> Result<Self> {
        let id = checked(id)?;
        let lock_path = library.slot(id, "lock");
        // Listing takes the lock for an instant.
        for _ in 0..10 {
            if let Some(lease) = lock(&lock_path)? {
                return Ok(Self {
                    id: id.to_owned(),
                    path: library.slot(id, RECOVERY),
                    lock: lock_path,
                    _lease: lease,
                });
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        bail!(Trouble::Open)
    }

    fn is_free(lock: &Path) -> Result<bool> {
        let file = match File::open(lock) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(error.into()),
        };
        match file.try_lock_shared() {
            Ok(()) => Ok(true),
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub fn write(
        &self,
        save: &Checkpoint,
        path: Option<&Path>,
        base: Option<Fingerprint>,
    ) -> Result<()> {
        let document = &save.document;
        let mut bytes = serde_json::to_vec(&Header {
            name: document.name.clone(),
            path: path.map(Path::to_owned),
            document: document.id.clone(),
            revision: document.revision,
            kept: now(),
            base,
            base_version: Some(save.base_version),
        })?;
        bytes.push(b'\n');
        let start = bytes.len();
        serde_json::to_writer(&mut bytes, document)?;
        write_own(&self.path, &bytes).context("could not write the recovery copy")?;
        save.write(
            &self.path.with_extension("history"),
            history::contents(&bytes[start..]),
        );
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(error).context("could not remove the recovery copy")
            }
            _ => {
                let _ = fs::remove_file(self.path.with_extension("history"));
                let _ = activity::remove(&self.path);
                Ok(())
            }
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if !self.path.exists() {
            let _ = fs::remove_file(&self.lock);
        }
    }
}

/// Reported by owners so that the editor can show it without touching the disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// `None` for a design that is only in memory.
    pub place: Option<Place>,
    /// Edits are not on disk yet. For a draft that means the library's copy is behind.
    pub dirty: bool,
    pub autosave: bool,
    /// Revision that needs a local decision before replacing a version 1 file.
    pub upgrade: Option<u64>,
    /// Saving is refused until the user reloads, overwrites or saves elsewhere.
    pub external: Option<ExternalChange>,
    /// The last save or recovery copy failed.
    pub error: Option<String>,
}
