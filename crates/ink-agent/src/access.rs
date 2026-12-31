//! What the user has allowed agents to do, in the open documents and outside them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use ink_owner::{EditPermit, Owner, OwnerIdentity, links};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::wire::Fault;

/// Permissions shared by every document served with it. By default agents can edit open documents,
/// write nothing else and read no other file.
#[derive(Clone)]
pub struct Access(Arc<Shared>, fn() -> Instant);

impl Default for Access {
    fn default() -> Self {
        Self::with_clock(Instant::now)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GrantDuration {
    Minutes15,
    Hour,
    Hours4,
    #[default]
    Disconnect,
}

impl GrantDuration {
    fn deadline(self, now: Instant) -> Option<Instant> {
        let minutes = match self {
            Self::Minutes15 => 15,
            Self::Hour => 60,
            Self::Hours4 => 240,
            Self::Disconnect => return None,
        };
        Some(now + Duration::from_secs(minutes * 60))
    }
}

#[derive(Clone, Debug)]
pub struct GrantInfo {
    pub variation: Option<String>,
    pub active: bool,
    pub remaining: Option<Duration>,
}

#[derive(Default)]
struct Shared {
    folders: RwLock<Vec<Folder>>,
    libraries: RwLock<Vec<LibraryFile>>,
    levels: RwLock<Levels>,
}

/// What an agent may do in open documents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Change, undo and save, and everything below.
    #[default]
    Edit,
    /// Read, capture, point at layers and comment.
    Review,
}

#[derive(Default)]
struct Levels {
    usual: Level,
    /// The same authenticated session can join several designs and reconnect.
    initial: HashMap<String, Level>,
    agents: HashMap<String, Level>,
    designs: Vec<Design>,
    grants: HashMap<String, EditPermit>,
    window: Vec<EditPermit>,
}

struct Design {
    owner: OwnerIdentity,
    closed: bool,
    /// Odd generations are paused. A request from before a pause cannot cross a resume.
    generation: u64,
    choices: HashMap<String, Level>,
}

#[derive(Clone)]
struct Folder {
    /// The only name agents see.
    alias: String,
    path: PathBuf,
}

/// A design agents can read to link or refresh a library. They cannot write to it.
#[derive(Clone, Debug)]
pub struct LibraryFile {
    /// What agents use to name it. A file that is allowed again gets another one.
    pub id: String,
    /// The file's name, which agents see.
    pub name: String,
    pub path: PathBuf,
}

impl Levels {
    fn join(&mut self, session: &str) {
        self.initial.entry(session.into()).or_insert(self.usual);
    }

    fn level(&self, session: &str) -> Level {
        self.agents
            .get(session)
            .or_else(|| self.initial.get(session))
            .copied()
            .unwrap_or(self.usual)
    }

    fn design(&mut self, owner: &Owner) -> &mut Design {
        self.designs.retain(|d| d.owner.is_alive());
        if let Some(i) = self.designs.iter().position(|d| d.owner.matches(owner)) {
            return &mut self.designs[i];
        }
        self.designs.push(Design {
            owner: owner.identity(),
            closed: false,
            generation: 0,
            choices: HashMap::new(),
        });
        self.designs.last_mut().unwrap()
    }

    fn choice(&self, session: &str, owner: &Owner) -> Option<Level> {
        let design = self.designs.iter().find(|d| d.owner.matches(owner))?;
        if design.closed {
            return Some(Level::Review);
        }
        design.choices.get(session).copied()
    }

    fn standing(&self, session: &str, owner: &Owner) -> Level {
        self.choice(session, owner)
            .unwrap_or_else(|| self.level(session))
    }

    fn invalidate_here(&mut self, session: &str, owner: &Owner) {
        if let Some(permit) = self.grants.get(session).filter(|p| p.belongs_to(owner)) {
            permit.revoke();
            self.grants.remove(session);
        }
        self.window.retain(|permit| {
            if permit.session() == session && permit.belongs_to(owner) {
                permit.revoke();
            }
            permit.valid()
        });
    }

    fn revoke_permits(&mut self, owner: &Owner) {
        for permit in self.grants.values().chain(&self.window) {
            if permit.belongs_to(owner) {
                permit.revoke();
            }
        }
        self.grants.retain(|_, p| p.valid());
        self.window.retain(EditPermit::valid);
    }

    fn invalidate(&mut self, session: &str) {
        for design in &mut self.designs {
            design.choices.remove(session);
        }
        if let Some(grant) = self.grants.remove(session) {
            grant.revoke();
        }
        self.window.retain(|permit| {
            if permit.session() == session {
                permit.revoke();
            }
            permit.valid()
        });
    }

    fn restrict(&mut self, permit: EditPermit) {
        let session = permit.session().to_owned();
        self.invalidate(&session);
        self.initial.insert(session.clone(), Level::Review);
        self.agents.insert(session.clone(), Level::Review);
        self.grants.insert(session, permit);
    }
}

impl Access {
    pub(crate) fn join(&self, session: &str) {
        self.levels().join(session);
    }

    // Only the lifetime of the chat bounds these identities. Its CLI can reconnect.
    pub(crate) fn end_chat(&self, session: &str) {
        let mut levels = self.levels();
        levels.invalidate(session);
        levels.initial.remove(session);
        levels.agents.remove(session);
    }

    pub fn with_clock(now: fn() -> Instant) -> Self {
        Self(Arc::default(), now)
    }

    fn levels(&self) -> std::sync::RwLockWriteGuard<'_, Levels> {
        self.0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn generation(&self, owner: &Owner) -> u64 {
        self.0
            .levels
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .designs
            .iter()
            .find(|d| d.owner.matches(owner))
            .map_or(0, |d| d.generation)
    }

    pub fn paused(&self, owner: &Owner) -> bool {
        self.generation(owner) % 2 == 1
    }

    pub fn set_paused(&self, owner: &Owner, paused: bool) {
        let mut levels = self.levels();
        let design = levels.design(owner);
        if design.closed || (design.generation % 2 == 1) == paused {
            return;
        }
        design.generation = design.generation.wrapping_add(1);
        if paused {
            levels.revoke_permits(owner);
        }
    }

    pub fn grant_document(&self, session: &str, owner: &Owner, duration: GrantDuration) {
        let mut levels = self.levels();
        let design = levels.design(owner);
        if design.closed || design.generation % 2 == 1 {
            return;
        }
        let permit = owner
            .issue_permit(session, None, duration.deadline((self.1)()), self.1)
            .expect("document access has no assignment to match");
        levels.restrict(permit);
    }

    pub fn assign_variation(
        &self,
        session: &str,
        owner: &Owner,
        comment: &str,
        duration: GrantDuration,
    ) -> bool {
        let mut levels = self.levels();
        let design = levels.design(owner);
        if design.closed || design.generation % 2 == 1 {
            return false;
        }
        let Some(permit) = owner.issue_permit(
            session,
            Some(comment),
            duration.deadline((self.1)()),
            self.1,
        ) else {
            return false;
        };
        levels.restrict(permit);
        true
    }

    pub fn revoke(&self, session: &str) {
        self.set_level(session, Level::Review);
    }

    pub fn has_grant(&self, session: &str) -> bool {
        self.levels()
            .grants
            .get(session)
            .is_some_and(EditPermit::valid)
    }

    pub fn grant(&self, session: &str, owner: &Owner) -> Option<GrantInfo> {
        let levels = self.levels();
        let permit = levels
            .grants
            .get(session)
            .filter(|p| p.belongs_to(owner) && p.valid())?;
        Some(GrantInfo {
            variation: permit.variation().map(str::to_owned),
            active: permit.variation().is_none() || owner.variation_prefix(session).is_some(),
            remaining: permit.remaining(),
        })
    }

    pub fn level_for(&self, session: &str, owner: &Owner) -> Level {
        let levels = self.levels();
        if levels.grants.get(session).is_some_and(|p| {
            p.belongs_to(owner)
                && p.valid()
                && (p.variation().is_none() || owner.variation_prefix(session).is_some())
        }) {
            Level::Edit
        } else {
            levels.standing(session, owner)
        }
    }

    pub fn standing_level(&self, session: &str, owner: &Owner) -> Level {
        self.levels().standing(session, owner)
    }

    pub fn override_for(&self, session: &str, owner: &Owner) -> Option<Level> {
        let levels = self.levels();
        levels
            .choice(session, owner)
            .or_else(|| levels.agents.get(session).copied())
    }

    /// Choosing the default explicitly uses its current value for this design.
    pub fn set_for(&self, session: &str, owner: &Owner, choice: Option<Level>) {
        let mut levels = self.levels();
        if levels.design(owner).closed {
            return;
        }
        levels.join(session);
        let next = choice.unwrap_or(levels.usual);
        levels.invalidate_here(session, owner);
        if next == Level::Edit
            && let Some(grant) = levels.grants.remove(session)
        {
            grant.revoke();
        }
        levels.design(owner).choices.insert(session.into(), next);
    }

    /// Pin the permission before handing a request to a worker.
    pub fn for_request(&self, session: &str, owner: &Owner) -> Owner {
        self.join(session);
        self.for_member(session, owner)
    }

    pub(crate) fn for_member(&self, session: &str, owner: &Owner) -> Owner {
        let mut levels = self.levels();
        // A connected CLI can still send requests after its chat grant has been dropped.
        if !levels.initial.contains_key(session) || levels.design(owner).generation % 2 == 1 {
            return owner.for_request(None);
        }
        let permit = if levels.standing(session, owner) == Level::Edit {
            levels.window.retain(EditPermit::valid);
            let existing = levels
                .window
                .iter()
                .find(|p| p.session() == session && p.belongs_to(owner));
            if let Some(permit) = existing {
                Some(permit.clone())
            } else {
                let permit = owner
                    .issue_permit(session, None, None, self.1)
                    .expect("window access has no assignment to match");
                levels.window.push(permit.clone());
                Some(permit)
            }
        } else {
            levels
                .grants
                .get(session)
                .filter(|p| p.belongs_to(owner) && p.valid())
                .cloned()
        };
        owner.for_request(permit)
    }

    pub(crate) fn disconnect(&self, session: &str, owner: &Owner, chat: bool) {
        let mut levels = self.levels();
        // A chat's proposal belongs to its conversation across CLI reconnects.
        if chat {
            if let Some(permit) = levels.grants.get(session).filter(|p| p.belongs_to(owner)) {
                permit.revoke();
                levels.grants.remove(session);
            }
            return;
        }
        levels.invalidate_here(session, owner);
        let design = levels.design(owner);
        if design.choices.get(session) == Some(&Level::Edit) {
            design.choices.insert(session.into(), Level::Review);
        }
    }

    pub(crate) fn close(&self, owner: &Owner) {
        let mut levels = self.levels();
        // The receive loop can still be draining when Server starts shutting down.
        let design = levels.design(owner);
        design.closed = true;
        design.choices.clear();
        levels.revoke_permits(owner);
    }

    /// Window-level override for hosts that do not expose per-design controls.
    pub fn level_override(&self, session: &str) -> Option<Level> {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.agents.get(session).copied()
    }

    pub fn level(&self, session: &str) -> Level {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.level(session)
    }

    pub fn set_level(&self, session: &str, level: Level) {
        self.set_override(session, Some(level));
    }

    pub fn set_override(&self, session: &str, level: Option<Level>) {
        let mut levels = self
            .0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(level) = level {
            levels.agents.insert(session.into(), level);
        } else {
            levels.agents.remove(session);
        }
        levels.invalidate(session);
    }

    pub fn usual_level(&self) -> Level {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.usual
    }

    /// Only sessions that have not joined this window yet inherit the change.
    pub fn set_usual_level(&self, level: Level) {
        let mut levels = self
            .0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        levels.usual = level;
    }

    /// Lets agents save copies directly inside `folder`. Returns the name they use for it.
    pub fn allow_copies(&self, folder: &Path) -> Result<String> {
        let path = folder
            .canonicalize()
            .with_context(|| format!("{} is not available", folder.display()))?;
        ensure!(path.is_dir(), "{} is not a folder", folder.display());
        let mut folders = self
            .0
            .folders
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = folders.iter().find(|known| known.path == path) {
            return Ok(known.alias.clone());
        }
        let alias = unique_alias(&path, folders.iter().map(|folder| folder.alias.as_str()));
        folders.push(Folder {
            alias: alias.clone(),
            path,
        });
        Ok(alias)
    }

    /// Works for a folder that no longer exists too.
    pub fn revoke_copies(&self, folder: &Path) {
        let path = folder.canonicalize();
        self.0
            .folders
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|known| known.path != folder && path.as_ref().ok() != Some(&known.path));
    }

    pub fn copy_folders(&self) -> Vec<(String, PathBuf)> {
        self.folders()
            .into_iter()
            .map(|folder| (folder.alias, folder.path))
            .collect()
    }

    pub(crate) fn aliases(&self) -> Vec<String> {
        self.folders()
            .into_iter()
            .map(|folder| folder.alias)
            .collect()
    }

    /// Lets agents read one design, to use it as a library.
    pub fn allow_library(&self, file: &Path) -> Result<LibraryFile> {
        let path = links::resolve(file).map_err(anyhow::Error::msg)?;
        ensure!(path.is_file(), "{} is not available", links::display(file));
        let mut libraries = self
            .0
            .libraries
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = libraries.iter().find(|known| known.path == path) {
            return Ok(known.clone());
        }
        let library = LibraryFile {
            id: format!("file-{}", &Uuid::new_v4().simple().to_string()[..12]),
            name: unique_alias(&path, libraries.iter().map(|known| known.name.as_str())),
            path,
        };
        libraries.push(library.clone());
        Ok(library)
    }

    /// Applies from the next read. Copies that are already in a document stay there.
    pub fn revoke_library(&self, id: &str) {
        self.0
            .libraries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|known| known.id != id);
    }

    pub fn library_files(&self) -> Vec<LibraryFile> {
        self.0
            .libraries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn library_file(&self, id: &str) -> Option<LibraryFile> {
        self.library_files()
            .into_iter()
            .find(|known| known.id == id)
    }

    fn folders(&self) -> Vec<Folder> {
        self.0
            .folders
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// A short name for `path` that no other entry uses, ignoring case.
pub(crate) fn unique_alias<'a>(path: &Path, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<_> = taken.map(str::to_lowercase).collect();
    let name = path
        .file_name()
        .map_or_else(|| "root".into(), |name| name.to_string_lossy().into_owned());
    (1..)
        .map(|n| {
            if n == 1 {
                name.clone()
            } else {
                format!("{name} {n}")
            }
        })
        .find(|name| !taken.contains(&name.to_lowercase()))
        .expect("the range is unbounded")
}

pub(crate) fn check_edit(owner: &Owner) -> Result<&EditPermit, Fault> {
    owner
        .edit_permit()
        .filter(|permit| {
            let prefix = owner.variation_prefix(permit.session());
            prefix.as_deref() == owner.request_prefix()
                && (permit.variation().is_none() || prefix.is_some())
        })
        .ok_or_else(|| {
            Fault::new(
                "not_allowed",
                "This edit needs current access to the document or a claimed variation.",
            )
        })
}

pub(crate) fn check_document(owner: &Owner) -> Result<&EditPermit, Fault> {
    check_edit(owner).and_then(|permit| {
        if permit.variation().is_none() && owner.variation_prefix(permit.session()).is_none() {
            Ok(permit)
        } else {
            Err(Fault::new(
                "not_allowed",
                "This operation needs edit access to the whole document.",
            ))
        }
    })
}

pub fn save_copy(owner: &Owner, access: &Access, folder: &str, name: &str) -> Result<Value, Fault> {
    let folders = access.folders();
    let Some(folder) = folders.iter().find(|known| known.alias == folder) else {
        let allowed: Vec<_> = folders.iter().map(|folder| &folder.alias).collect();
        return Err(Fault::new(
            "not_allowed",
            if allowed.is_empty() {
                "the user has not allowed any folder for copies; ask them to add one in Ink".into()
            } else {
                format!("'{folder}' is not an allowed folder; choose one of {allowed:?}")
            },
        ));
    };
    // A folder swapped for a link since it was allowed is not the folder the user chose.
    if folder.path.canonicalize().ok().as_ref() != Some(&folder.path) {
        return Err(Fault::new(
            "not_allowed",
            format!("'{}' has moved or is no longer available", folder.alias),
        ));
    }
    let name = file_name(name)?;
    if folder.path.join(&name).symlink_metadata().is_ok() {
        return Err(Fault::new(
            "exists",
            format!("'{name}' already exists there; choose a new name"),
        ));
    }
    let copy = owner.save_copy(&folder.path, &name).map_err(|error| {
        eprintln!("ink-agent: could not save a copy: {error:#}");
        Fault::new("save_failed", "Ink could not write the copy; try a different file name, or ask the user to check the folder")
    })?;
    Ok(json!({
        "folder": folder.alias,
        "file": name,
        "copy_document_id": copy.document,
        "revision": copy.revision,
    }))
}

fn file_name(name: &str) -> Result<String, Fault> {
    let bad = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    if name.trim().is_empty() || name.len() > 200 || name.contains(bad) || name.starts_with('.') {
        return Err(Fault::invalid(
            "file_name must be a plain file name without a folder",
        ));
    }
    let name = match name.rsplit_once('.') {
        Some((_, extension)) if extension.eq_ignore_ascii_case("ink") => name.to_owned(),
        _ => format!("{name}.ink"),
    };
    Ok(name)
}
