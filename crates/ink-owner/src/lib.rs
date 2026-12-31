//! Serializes human and agent commands and publishes a consistent scene per revision.
//!
//! An owner made by a [`Library`] also protects its work on a thread of its own: it writes drafts
//! and recovery copies, saves when asked to, notices changes made outside Ink and draws thumbnails.

pub mod activity;
mod demo;
mod history;
pub mod icons;
mod keeper;
mod library;
pub mod links;
mod permissions;
pub mod ready;
mod sessions;
mod storage;
mod tasks;
mod timeline;
pub mod token_sync;
mod variations;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
pub use demo::{Starter, demo};
use history::Checkpoint;
use ink_engine::Engine;
use ink_model::{Batch, Change, Command, Document, Failure, Presence, Rect};
use ink_scene::Scene;
use library::Slot;
pub use library::{
    ChatStore, Entry, FrozenCheckpoint, Library, NamedCheckpoint, Place, Recovery, RecoveryAuthor,
    RecoveryDetails, RecoveryOriginal, Reopen, Restored, Sort, Status, sort,
};
use parking_lot::Mutex;
use permissions::Authority;
pub use permissions::{EditPermit, OwnerIdentity};
pub use sessions::{ACTIVITY_PALETTE, SESSION_SLOTS, fallback_slot};
use storage::Project;
pub use storage::{ExternalChange, explain, read_saved};
pub use timeline::{FramePreview, FrameVersion, HistoryPreview};

type Bounds = BTreeMap<String, Option<Rect>>;

/// Reads kept for an editor that has not looked yet.
const READINGS: usize = 64;

/// Layers a participant just read. Editors show it for a moment, and it is never saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub session: String,
    pub page_id: String,
    /// The revision they read.
    pub revision: u64,
    pub layers: Vec<String>,
}

#[derive(Clone)]
pub struct Owner {
    authority: Authority,
    // Lock order: store, engine, live. Drawing only needs the last published revision.
    store: Arc<Mutex<Store>>,
    engine: Arc<Mutex<Engine>>,
    live: Arc<Mutex<Live>>,
}

/// Published scenes for one commit, even if another editor writes immediately afterwards.
pub struct SceneChange {
    pub before: Arc<Scene>,
    pub after: Arc<Scene>,
    previous: Option<Arc<Pages>>,
}

impl Drop for SceneChange {
    fn drop(&mut self) {
        let before = std::mem::take(&mut self.before);
        free_later((before, self.previous.take()));
    }
}

/// Lets go of a large value on another thread. Freeing the last copy of a revision takes about as
/// long as making it, and nobody should wait for that.
pub fn free_later<T: Send + 'static>(value: T) {
    // Without a thread the value is freed right here.
    let _ = std::thread::Builder::new().spawn(move || drop(value));
}

#[derive(Clone)]
pub struct Snapshot {
    pub document: Arc<Document>,
    pub scene: Arc<Scene>,
    pub presence: Vec<Presence>,
    pub changes: Vec<Change>,
    pub history: Arc<[ink_engine::Entry]>,
    pages: Arc<Pages>,
}

impl Snapshot {
    /// The same revision with only one page's layers.
    pub fn page(&self, page_id: &str) -> Result<Self, String> {
        let (document, scene) = self.pages.view(page_id)?;
        Ok(Self {
            document,
            scene,
            ..self.clone()
        })
    }
}

type View = (Arc<Document>, Arc<Scene>);

/// Page views of one revision, laid out once and shared by everyone who looks.
struct Pages {
    document: Arc<Document>,
    scene: Arc<Scene>,
    views: BTreeMap<String, OnceLock<Result<View, String>>>,
}

impl Pages {
    fn new(document: &Arc<Document>, scene: &Arc<Scene>) -> Arc<Self> {
        Arc::new(Self {
            document: document.clone(),
            scene: scene.clone(),
            views: document
                .pages
                .iter()
                .map(|page| (page.id.clone(), OnceLock::new()))
                .collect(),
        })
    }

    fn view(&self, page_id: &str) -> Result<View, String> {
        if let [only] = self.document.pages.as_slice()
            && only.id == page_id
        {
            return Ok((self.document.clone(), self.scene.clone()));
        }
        let view = self
            .views
            .get(page_id)
            .ok_or_else(|| format!("unknown page {page_id}"))?;
        view.get_or_init(|| {
            let page = self.document.page_view(page_id)?;
            Ok(show(page, &self.scene))
        })
        .clone()
    }
}

/// A page laid out as it is in the scene of its whole document.
fn show(page: Document, whole: &Scene) -> View {
    let scene = whole
        .page(&page)
        .unwrap_or_else(|| ink_scene::resolve_for_editor(&page));
    (Arc::new(page), Arc::new(scene))
}

struct Live {
    history: Arc<[ink_engine::Entry]>,
    activity: activity::Log,
    authors: HashMap<String, String>,
    document: Arc<Document>,
    scene: Arc<Scene>,
    pages: Arc<Pages>,
    saved: Option<u64>,
    saved_version: u32,
    place: Option<Place>,
    /// Where pending checkpoints belong if Save As forks a file before they reach disk.
    checkpoint_fork: Arc<OnceLock<Place>>,
    chat_write: u64,
    autosave: bool,
    external: Option<ExternalChange>,
    save_error: Option<String>,
    keep_error: Option<String>,
    keeper: Option<mpsc::Sender<()>>,
    clients: BTreeMap<String, Presence>,
    slots: sessions::Slots,
    variations: HashMap<String, variations::Claim>,
    permits: Vec<std::sync::Weak<permissions::Generation>>,
    presence_version: u64,
    readings: VecDeque<Reading>,
    /// How many there have been, including those no longer kept.
    read: u64,
    changes: VecDeque<(Change, Bounds)>,
    subscribers: Vec<mpsc::Sender<Change>>,
}

impl Live {
    fn dirty(&self) -> bool {
        self.saved != Some(self.document.revision)
    }

    fn upgrade(&self) -> Option<u64> {
        (matches!(self.place, Some(Place::File(_))) && self.document.version > self.saved_version)
            .then_some(self.document.revision)
    }

    fn wake_keeper(&self) {
        if let Some(keeper) = &self.keeper {
            let _ = keeper.send(());
        }
    }
}

/// Where a document lives when its owner starts.
#[derive(Default)]
struct Home {
    project: Option<Project>,
    /// Library id, when `project` is a draft.
    draft: Option<String>,
    library: Option<Library>,
    slot: Option<Slot>,
    /// The project already holds this document.
    clean: bool,
    /// Recovered work. It is not saved over the original until the user does so once.
    restored_from: Option<u32>,
    external: Option<ExternalChange>,
}

struct Store {
    home: Home,
    ready: Option<ready::Archive>,
    /// Revision in the recovery copy, or the one the user chose to discard.
    kept: Option<u64>,
    drawn: Option<u64>,
    drawn_at: Option<Instant>,
}

impl Store {
    fn place(&self) -> Option<Place> {
        match &self.home.draft {
            Some(id) => Some(Place::Draft(id.clone())),
            None => Some(Place::File(self.home.project.as_ref()?.path.clone())),
        }
    }

    /// The user's own file, which a draft does not have.
    fn file(&mut self) -> Option<&mut Project> {
        match self.home.draft {
            Some(_) => None,
            None => self.home.project.as_mut(),
        }
    }

    fn forget_copy(&mut self) -> Result<()> {
        self.kept = None;
        match &self.home.slot {
            Some(slot) => slot.clear(),
            None => Ok(()),
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // A draft that was never edited leaves nothing behind.
        if self.home.draft.is_some()
            && let Some(project) = &self.home.project
            && project.exists().is_ok_and(|exists| !exists)
        {
            let _ = std::fs::remove_file(project.path.with_extension("ink.lock"));
        }
    }
}

/// A separate document written for an agent or another person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedCopy {
    pub path: PathBuf,
    /// The copy's own document id.
    pub document: String,
    /// The revision of this document that was copied.
    pub revision: u64,
}

impl Owner {
    /// Owns a document in memory only. Use [`Library::create`] to keep it as a draft.
    pub fn new(document: Document) -> Result<Self> {
        let clean = library::is_blank(&document);
        Self::start(
            document,
            Home {
                clean,
                ..Home::default()
            },
        )
    }

    /// Opens or creates a file without a library, so without recovery copies or autosave.
    pub fn open(path: &Path) -> Result<Self> {
        let mut project = Project::acquire(path)?;
        let document = if project.exists()? {
            project.read()?
        } else {
            let document = Document {
                name: project
                    .path
                    .file_stem()
                    .context("invalid file name")?
                    .to_string_lossy()
                    .into_owned(),
                ..Document::default()
            };
            project.write(&document)?;
            document
        };
        Self::start(
            document,
            Home {
                project: Some(project),
                clean: true,
                ..Home::default()
            },
        )
    }

    fn start(document: Document, home: Home) -> Result<Self> {
        let history = history::project(&home)
            .map(|(path, contents)| history::load(&path, &document, contents))
            .unwrap_or_default();
        Self::start_with_history(document, home, history)
    }

    fn start_with_history(
        document: Document,
        home: Home,
        (saved, mut activity): history::Past,
    ) -> Result<Self> {
        // A recovery copy can already be v2 while the original is still v1.
        let saved_version = home.restored_from.unwrap_or(document.version);
        let mut engine = Engine::new(document).map_err(anyhow::Error::msg)?;
        let mut authors = HashMap::new();
        if let Some(saved) = saved
            && engine.restore_history(saved.edits)
        {
            authors = saved.names;
        } else {
            activity.new_lineage();
        }
        let history = engine.history().collect();
        let document = engine.shared_document();
        let scene = Arc::new(ink_scene::resolve_for_editor(&document));
        let protected = home.library.is_some();
        let external = home.external.clone();
        let store = Store {
            kept: home.slot.is_some().then_some(document.revision),
            ready: None,
            home,
            drawn: None,
            drawn_at: None,
        };
        let owner = Self {
            authority: Authority::Local,
            engine: Arc::new(Mutex::new(engine)),
            live: Arc::new(Mutex::new(Live {
                history,
                activity,
                authors,
                pages: Pages::new(&document, &scene),
                saved: store.home.clean.then_some(document.revision),
                saved_version,
                document,
                scene,
                place: store.place(),
                checkpoint_fork: Arc::default(),
                chat_write: 0,
                autosave: false,
                external,
                save_error: None,
                keep_error: None,
                keeper: None,
                clients: BTreeMap::new(),
                slots: sessions::Slots::default(),
                variations: HashMap::new(),
                permits: Vec::new(),
                presence_version: 0,
                readings: VecDeque::new(),
                read: 0,
                changes: VecDeque::new(),
                subscribers: vec![],
            })),
            store: Arc::new(Mutex::new(store)),
        };
        if protected {
            keeper::start(&owner);
        }
        Ok(owner)
    }

    pub fn revision(&self) -> u64 {
        self.live.lock().document.revision
    }

    pub fn history(&self) -> Vec<ink_engine::Entry> {
        self.live.lock().history.to_vec()
    }

    pub fn presence_version(&self) -> u64 {
        let mut live = self.live.lock();
        live.expire_variations();
        live.presence_version
    }

    /// Camera and pointer updates don't need the document's change history.
    pub fn presence_since(&self, version: u64) -> Option<(u64, Vec<Presence>)> {
        let mut live = self.live.lock();
        live.expire_variations();
        (live.presence_version != version).then(|| {
            (
                live.presence_version,
                live.clients.values().cloned().collect(),
            )
        })
    }
    pub fn dirty(&self) -> bool {
        self.live.lock().dirty()
    }

    /// Where this design is kept and whether that is current. Never waits for the disk.
    pub fn status(&self) -> Status {
        let live = self.live.lock();
        Status {
            place: live.place.clone(),
            dirty: live.dirty(),
            autosave: live.autosave,
            upgrade: live.upgrade(),
            external: live.external.clone(),
            error: live.save_error.clone().or_else(|| live.keep_error.clone()),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut live = self.live.lock();
        live.expire_variations();
        Snapshot {
            document: live.document.clone(),
            scene: live.scene.clone(),
            presence: live.clients.values().cloned().collect(),
            changes: live.changes.iter().map(|(c, _)| c.clone()).collect(),
            history: live.history.clone(),
            pages: live.pages.clone(),
        }
    }

    pub fn bounds_at(&self, revision: u64) -> Option<Bounds> {
        self.live
            .lock()
            .changes
            .iter()
            .find(|(c, _)| c.revision == revision)
            .map(|(_, b)| b.clone())
    }

    pub fn subscribe(&self) -> mpsc::Receiver<Change> {
        let (tx, rx) = mpsc::channel();
        self.live.lock().subscribers.push(tx);
        rx
    }

    pub fn present(&self, mut presence: Presence) {
        let mut live = self.live.lock();
        live.sync_variation(&mut presence);
        if live.clients.get(&presence.session) != Some(&presence) {
            live.slots.present(&presence);
            live.clients.insert(presence.session.clone(), presence);
            live.presence_version += 1;
        }
    }

    /// Tells editors what a participant just read. Changes nothing in the document.
    pub fn note_reading(&self, reading: Reading) {
        let mut live = self.live.lock();
        live.readings.push_back(reading);
        live.read += 1;
        if live.readings.len() > READINGS {
            live.readings.pop_front();
        }
    }

    /// The reads after the first `seen`, and how many there have been.
    pub fn readings_since(&self, seen: u64) -> (u64, Vec<Reading>) {
        let live = self.live.lock();
        let new = live.read.saturating_sub(seen) as usize;
        let known = live.readings.len().saturating_sub(new);
        (
            live.read,
            live.readings.iter().skip(known).cloned().collect(),
        )
    }

    pub fn disconnect(&self, id: &str) {
        let mut live = self.live.lock();
        live.readings.retain(|reading| reading.session != id);
        live.variations.remove(id);
        if live.clients.remove(id).is_some() {
            live.slots.disconnect(id);
            live.presence_version += 1;
        }
    }

    pub fn apply(&self, batch: Batch) -> Result<Change, Failure> {
        self.commit(|engine| {
            if self
                .edit_root(engine.document(), &batch.author, &batch.request_id)?
                .is_some()
            {
                return Err(Failure {
                    message: "Use a page for variation edits".into(),
                    revision: engine.document().revision,
                    conflicts: vec![],
                });
            }
            engine.apply(batch)
        })
    }
    pub fn apply_on(&self, page_id: &str, batch: Batch) -> Result<Change, Failure> {
        self.apply_with_scenes(page_id, batch)
            .map(|(change, _)| change)
    }

    /// A replayed receipt has no new scenes to compare.
    pub fn apply_with_scenes(
        &self,
        page_id: &str,
        batch: Batch,
    ) -> Result<(Change, Option<SceneChange>), Failure> {
        self.apply_agent_batch(page_id, batch, None)
    }

    /// The reviewed comparison includes findings across the entire document.
    pub fn apply_reviewed(
        &self,
        page_id: &str,
        batch: Batch,
        author_name: &str,
        permission: &EditPermit,
    ) -> Result<Change, Failure> {
        let author = batch.author.clone();
        let request_id = batch.request_id.clone();
        self.commit_review(&author, &request_id, author_name, permission, |engine| {
            if engine.document().revision != batch.base_revision {
                return Err(Failure {
                    message: "The design changed. Ask for a new comparison.".into(),
                    revision: engine.document().revision,
                    conflicts: vec![],
                });
            }
            engine.apply_on(page_id, batch)
        })
    }

    pub fn apply_reviewed_layers(
        &self,
        preview: &ink_engine::ChangePreview,
        author_name: &str,
        permission: &EditPermit,
    ) -> Result<Change, Failure> {
        let Some((author, request_id)) = preview.proposal_request() else {
            return Err(Failure {
                message: "Choose a pending proposal.".into(),
                revision: self.revision(),
                conflicts: vec![],
            });
        };
        self.commit_review(author, request_id, author_name, permission, |engine| {
            engine.apply_changes(author, request_id, preview, false, None)
        })
    }

    fn commit_review(
        &self,
        author: &str,
        request_id: &str,
        author_name: &str,
        permission: &EditPermit,
        execute: impl FnOnce(&mut Engine) -> Result<Change, Failure>,
    ) -> Result<Change, Failure> {
        self.commit(|engine| {
            if !permission.valid()
                || !permission.belongs_to(self)
                || permission.session() != author
                || self
                    .edit_permit()
                    .is_some_and(|permit| !permit.same_generation(permission))
                || permission.variation().is_some()
                || self
                    .edit_root(engine.document(), author, request_id)?
                    .is_some()
            {
                return Err(Failure {
                    message: "This proposal no longer has edit access.".into(),
                    revision: engine.document().revision,
                    conflicts: vec![],
                });
            }
            let change = execute(engine)?;
            // A CLI can disconnect before the designer reviews its proposal.
            self.live
                .lock()
                .authors
                .entry(change.author.clone())
                .or_insert_with(|| author_name.into());
            Ok(change)
        })
    }

    pub fn undo(
        &self,
        author: &str,
        request_id: &str,
        target: Option<u64>,
        human: bool,
    ) -> Result<Change, Failure> {
        self.commit(|engine| {
            let root = self.edit_root(engine.document(), author, request_id)?;
            engine.undo_in_frame(author, request_id, target, human, root.as_deref())
        })
    }
    pub fn redo(
        &self,
        author: &str,
        request_id: &str,
        target: Option<u64>,
        human: bool,
    ) -> Result<Change, Failure> {
        self.commit(|engine| {
            let root = self.edit_root(engine.document(), author, request_id)?;
            engine.redo_in_frame(author, request_id, target, human, root.as_deref())
        })
    }

    fn commit(
        &self,
        execute: impl FnOnce(&mut Engine) -> Result<Change, Failure>,
    ) -> Result<Change, Failure> {
        self.commit_with_scenes(execute).map(|(change, _)| change)
    }

    fn commit_with_scenes(
        &self,
        execute: impl FnOnce(&mut Engine) -> Result<Change, Failure>,
    ) -> Result<(Change, Option<SceneChange>), Failure> {
        let mut engine = self.engine.lock();
        let before = engine.document().revision;
        let change = execute(&mut engine)?;
        // A replayed request returns its original receipt without publishing another event.
        let scenes = (before != engine.document().revision)
            .then(|| self.publish(&engine, change.clone(), None));
        Ok((change, scenes))
    }

    /// Shows the engine's document to everyone, with the bounds of whatever moved.
    fn publish(
        &self,
        engine: &Engine,
        change: Change,
        reloaded: Option<activity::Log>,
    ) -> SceneChange {
        let from_disk = reloaded.is_some();
        let doc = engine.shared_document();
        let (previous, prior, mut request) = {
            let live = self.live.lock();
            let request = live
                .clients
                .get(&change.author)
                .and_then(|client| client.request.as_deref())
                .filter(|id| {
                    live.document
                        .comments
                        .iter()
                        .any(|c| c.id == *id && c.offered_to(&change.author))
                })
                .map(Arc::<str>::from);
            (live.pages.clone(), live.history.clone(), request)
        };
        // Claims belong to this session. Undo and redo retain the original revision's claim.
        let mut earlier = prior.iter();
        let history: Arc<[ink_engine::Entry]> = engine
            .history()
            .map(|mut entry| {
                if !from_disk {
                    entry.request = if entry.revision == change.revision {
                        request.take()
                    } else {
                        earlier
                            .find(|old| old.revision == entry.revision)
                            .and_then(|old| old.request.clone())
                    };
                }
                entry
            })
            .collect();
        // Prepare the window's page here too. Otherwise the next frame has to copy and lay it out,
        // even when the edit was on another page.
        let active = if doc.pages.len() > 1 {
            let live = self.live.lock();
            let mut clients = live.clients.values();
            clients
                .find(|p| p.human && p.session != change.author)
                .map(|p| p.page_id.clone())
                // This revision may have removed the page.
                .filter(|page| doc.has_page(page))
        } else {
            None
        };
        let (scene, view) = std::thread::scope(|copies| {
            let doc = &*doc;
            let page = active
                .as_deref()
                .map(|id| (id, copies.spawn(move || doc.page_view(id))));
            let update = previous.scene.update(&previous.document, doc);
            let update = update.as_ref();
            std::thread::scope(|scope| {
                let page = page.map(|(id, view)| {
                    let shown = scope.spawn(move || {
                        let scene = update?.page(doc, id)?;
                        // Shown needs the open page's expanded nodes for the inspector.
                        scene.expanded()?;
                        Some(scene)
                    });
                    (view, shown)
                });
                let scene = update
                    .and_then(|update| update.scene(doc))
                    .unwrap_or_else(|| ink_scene::resolve_for_editor(doc));
                let view = page.map(|(view, shown)| {
                    let shown = shown
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                    let page = view
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                    page.map(|page| match shown {
                        Some(shown) => (Arc::new(page), Arc::new(shown)),
                        None => show(page, &scene),
                    })
                });
                (Arc::new(scene), view)
            })
        });
        let mut bounds: Bounds = change
            .affected
            .iter()
            .map(|id| (id.clone(), scene.get(id).map(|i| i.bounds)))
            .collect();
        for item in scene.changed_items(&previous.scene) {
            let id = &item.node.id;
            if previous
                .scene
                .get(id)
                .is_none_or(|before| before.bounds != item.bounds || before.node != item.node)
            {
                bounds.insert(id.clone(), Some(item.bounds));
            }
        }
        for item in previous.scene.changed_items(&scene) {
            let id = &item.node.id;
            if scene.get(id).is_none() {
                bounds.insert(id.clone(), None);
            }
        }
        let pages = Pages::new(&doc, &scene);
        if let (Some(page), Some(view)) = (active, view)
            && let Some(slot) = pages.views.get(&page)
        {
            let _ = slot.set(view);
        }
        let mut live = self.live.lock();
        let mut changed = false;
        live.invalidate_permits(&doc, from_disk);
        live.invalidate_variations(&doc, from_disk);
        for client in live.clients.values_mut() {
            let length = client.selection.len();
            client
                .selection
                .retain(|id| doc.nodes.contains_key(id) || scene.get(id).is_some());
            changed |= length != client.selection.len();
        }
        if changed {
            live.presence_version += 1;
        }
        live.pages = pages;
        if from_disk {
            live.authors.clear();
        } else if let Some(name) = live.clients.get(&change.author).map(|p| p.name.clone()) {
            live.authors.insert(change.author.clone(), name);
        }
        if let Some(activity) = reloaded {
            live.activity = activity;
        } else {
            live.record_activity(&change, &doc, &history);
        }
        live.history = history;
        live.document = doc;
        live.scene = scene;
        live.changes.push_back((change.clone(), bounds));
        if live.changes.len() > 256 {
            live.changes.pop_front();
        }
        live.subscribers
            .retain(|sender| sender.send(change.clone()).is_ok());
        if from_disk {
            live.saved = Some(change.revision);
            live.saved_version = live.document.version;
            live.external = None;
            live.save_error = None;
        } else {
            live.wake_keeper();
        }
        SceneChange {
            before: previous.scene.clone(),
            after: live.scene.clone(),
            previous: Some(previous),
        }
    }

    /// The user's file. `None` for drafts and documents in memory.
    pub fn path(&self) -> Option<PathBuf> {
        match &self.live.lock().place {
            Some(Place::File(path)) => Some(path.clone()),
            _ => None,
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_revision().map(|_| ())
    }

    /// Fails with an [`ExternalChange`] when the file has contents this owner has not seen.
    pub fn save_revision(&self) -> Result<u64> {
        let mut store = self.store.lock();
        let current = {
            let engine = self.engine.lock();
            self.check_save()?;
            self.checkpoint(&engine)
        };
        let revision = self.save_file(&mut store, &current)?;
        store.home.restored_from = None;
        Ok(revision)
    }

    /// The local user chose to replace the older file after reviewing this revision.
    pub fn save_as_v2(&self, revision: u64) -> Result<()> {
        ensure!(
            matches!(self.authority, Authority::Local),
            "Only the designer can upgrade a file"
        );
        let mut store = self.store.lock();
        let current = self.current();
        ensure!(
            current.document.revision == revision && self.live.lock().upgrade() == Some(revision),
            "The design changed. Review the columns before saving again."
        );
        self.write_file(&mut store, &current)?;
        store.home.restored_from = None;
        Ok(())
    }

    /// Saves over a change made outside Ink, once the user has chosen to. A later change to the
    /// file is reported again instead of being overwritten.
    pub fn save_over(&self, change: &ExternalChange) -> Result<u64> {
        let mut store = self.store.lock();
        let project = store.file().context("choose an Ink file first")?;
        ensure!(project.path == change.path, "the document has moved since");
        let before = std::mem::replace(&mut project.seen, change.found);
        let result = self.save_file(&mut store, &self.current());
        match &result {
            Ok(_) => store.home.restored_from = None,
            Err(_) => {
                if let Some(project) = store.file() {
                    project.seen = before;
                }
            }
        }
        result
    }

    fn current(&self) -> Checkpoint {
        self.checkpoint(&self.engine.lock())
    }

    fn save_file(&self, store: &mut Store, save: &Checkpoint) -> Result<u64> {
        ensure!(
            save.document.version <= self.live.lock().saved_version,
            "Custom columns need Ink v2. Older versions of Ink can’t open the upgraded file. Choose Save as v2 in Ink or save a separate copy."
        );
        self.write_file(store, save)
    }

    fn write_file(&self, store: &mut Store, save: &Checkpoint) -> Result<u64> {
        let document = &save.document;
        let project = store.file().context("choose an Ink file first")?;
        let result = project.write(document);
        let mut live = self.live.lock();
        if let Err(error) = result {
            match error.downcast_ref::<ExternalChange>() {
                Some(change) => live.external = Some(change.clone()),
                None => live.save_error = Some(explain(&error)),
            }
            return Err(error);
        }
        live.saved = Some(document.revision);
        live.saved_version = document.version;
        live.external = None;
        live.save_error = None;
        drop(live);
        save.store(&store.home);
        self.settled(store, document);
        Ok(document.revision)
    }

    /// Tidies up after the project was written.
    fn settled(&self, store: &mut Store, document: &Document) {
        let cleared = store.forget_copy();
        if let (Some(library), Some(place)) = (&store.home.library, store.place()) {
            library.note(cleared);
            library.note(library.record(&place, document, false));
        }
    }

    /// Moves to another file, which must not exist yet. A draft leaves the library.
    pub fn save_as(&self, path: &Path) -> Result<()> {
        let mut store = self.store.lock();
        let path = Project::normalize(path)?;
        if store.file().is_some_and(|project| project.path == path) {
            self.save_file(&mut store, &self.current())?;
            store.home.restored_from = None;
            return Ok(());
        }
        let save = self.current();
        let document = &save.document;
        let mut project = Project::acquire(&path)?;
        if project.exists()? {
            bail!(storage::Trouble::Exists);
        }
        ready::new_file(store.home.library.as_ref(), &path, &document.id)?;
        project.write(document)?;
        store.ready = None;
        let old = store.home.project.replace(project);
        let draft = store.home.draft.take();
        save.store(&store.home);
        store.home.restored_from = None;
        if let (Some(library), Some(place)) = (&store.home.library, store.place()) {
            let from = draft.clone().map(Place::Draft);
            library.note(library.rebind_chats(from.as_ref(), &place, &document.id));
            library.note(library.rebind_checkpoints(from.as_ref(), &place, document));
        }
        {
            let mut live = self.live.lock();
            live.saved = Some(document.revision);
            live.saved_version = document.version;
            if let Some(old @ Place::File(_)) = std::mem::replace(&mut live.place, store.place()) {
                live.chat_write += 1;
                let _ = std::mem::take(&mut live.checkpoint_fork).set(old);
            }
            live.external = None;
            live.save_error = None;
        }
        if let (Some(library), Some(place)) = (store.home.library.clone(), store.place()) {
            library.note(library.record(&place, document, true));
            if let (Some(id), Some(old)) = (draft, old) {
                library.note(library.erase_draft(&id, old));
            }
        }
        self.settled(&mut store, document);
        store.drawn = None;
        Ok(())
    }

    /// Writes the current revision to a new file as a document of its own. This owner's file, save
    /// state and recovery copy stay as they are. The caller decides which folders are allowed.
    pub fn save_copy(&self, folder: &Path, name: &str) -> Result<SavedCopy> {
        let current = {
            let engine = self.engine.lock();
            self.check_save()?;
            engine.shared_document()
        };
        let mut copy = (*current).clone();
        copy.id = uuid::Uuid::new_v4().to_string();
        let path = storage::write_copy(folder, name, &copy)?;
        Ok(SavedCopy {
            path,
            document: copy.id,
            revision: current.revision,
        })
    }

    /// Names the design and its file. The design's name is an ordinary edit that can be undone. A
    /// draft has no file name, and a document that was saved before is saved again.
    pub fn rename(&self, name: &str, author: &str, request_id: &str) -> Result<Option<PathBuf>> {
        let name = name.trim();
        ensure!(!name.is_empty(), "enter a name");
        let mut store = self.store.lock();
        let (document, was_dirty) = {
            let live = self.live.lock();
            (live.document.clone(), live.dirty())
        };
        let base = document.revision;
        let from = store.place();
        let mut old_stem = None;
        if let Some(project) = store.file() {
            let stem = storage::file_stem(name)?;
            old_stem = project
                .path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned());
            project.rename(&stem)?;
        }
        if document.name != name {
            let renamed = self.apply_name(name, author, request_id, &document);
            if let Err(failure) = renamed {
                if let (Some(project), Some(stem)) = (store.file(), &old_stem) {
                    project.rename(stem)?;
                }
                bail!("the design could not be renamed: {}", failure.message);
            }
        }
        let to = store.place();
        if let (Some(Place::File(old)), Some(Place::File(new))) = (&from, &to) {
            history::moved(store.home.library.as_ref(), old, new);
            ready::moved(&mut store, old, new, &document.id);
        }
        let document = self.live.lock().document.clone();
        // The recovery copy names the file it belongs to.
        store.kept = None;
        if let (Some(library), Some(from), Some(to)) = (&store.home.library, from, &to) {
            library.note(library.rebind_chats(Some(&from), to, &document.id));
            library.note(library.rebind_checkpoints(Some(&from), to, &document));
            if old_stem.is_some() {
                library.note(library.moved(&from, to, &document));
            }
        }
        self.live.lock().place = to;
        // Someone else's edit in the meantime is not this rename's to save. A failed save is in the
        // status, since the rename itself worked.
        if old_stem.is_some() && !was_dirty && document.revision <= base + 1 {
            let _ = self.save_file(&mut store, &self.current());
        } else {
            self.live.lock().wake_keeper();
        }
        Ok(store.file().map(|project| project.path.clone()))
    }

    fn apply_name(
        &self,
        name: &str,
        author: &str,
        request_id: &str,
        document: &Document,
    ) -> Result<Change, Failure> {
        // The name belongs to the whole design, but every batch is addressed to a page.
        let page_id = document.pages.first().map_or("", |page| page.id.as_str());
        let batch = Batch {
            author: author.into(),
            request_id: request_id.into(),
            base_revision: document.revision,
            label: "Rename design".into(),
            commands: vec![Command::SetDocument {
                patch: [("name".to_owned(), name.into())].into_iter().collect(),
            }],
        };
        self.apply_on(page_id, batch)
    }

    /// Takes the file's current contents as a new revision. Undo starts over, and older base
    /// revisions stop being valid. Unsaved edits stay behind as a recovery copy.
    pub fn reload(&self) -> Result<u64> {
        let mut store = self.store.lock();
        let project = store.file().context("this document has no file")?;
        let (mut document, seen) = project.load()?;
        if document.id != self.live.lock().document.id {
            bail!(storage::Trouble::Different);
        }
        document.validate().map_err(anyhow::Error::msg)?;
        // Keep edits serialized through the recovery copy and replacement.
        let mut engine = self.engine.lock();
        let left_edits = {
            let live = self.live.lock();
            let dirty = live.dirty();
            if dirty && (store.home.slot.is_none() || store.kept != Some(live.document.revision)) {
                ensure!(
                    store.home.library.is_some(),
                    "save or copy the unsaved edits first"
                );
                drop(live);
                Self::write_copy(&mut store, &self.checkpoint(&engine))?;
            }
            dirty
        };
        document.revision = document.revision.max(engine.document().revision) + 1;
        let revision = document.revision;
        let page_id = document
            .pages
            .first()
            .map(|page| page.id.clone())
            .unwrap_or_default();
        *engine = Engine::new(document).map_err(anyhow::Error::msg)?;
        let mut activity = activity::Log::saved(&store.home);
        activity.new_lineage();
        if let Some((path, _)) = history::project(&store.home) {
            activity.store(&path, seen.contents());
        }
        self.publish(
            &engine,
            Change {
                page_id,
                revision,
                author: "disk".into(),
                request_id: format!("reload-{revision}"),
                label: "Reload from disk".into(),
                affected: vec![],
            },
            Some(activity),
        );
        let document = engine.shared_document();
        drop(engine);
        if let Some(project) = store.file() {
            project.seen = Some(seen);
        }
        if left_edits {
            // Giving up its lock turns the copy into recoverable work.
            store.home.slot = None;
        }
        store.home.restored_from = None;
        self.settled(&mut store, &document);
        Ok(revision)
    }

    /// Saves changes to an existing file as they happen. Off until the user turns it on. Untitled
    /// designs are never affected, and recovered work waits for one deliberate save.
    pub fn set_autosave(&self, on: bool) {
        let mut live = self.live.lock();
        if live.autosave != on {
            live.autosave = on;
            live.wake_keeper();
        }
    }

    /// Brings the draft or recovery copy and the thumbnail up to date before the last owner goes.
    /// Stop serving agents first, or their later edits may miss it.
    pub fn close(&self) -> Result<()> {
        {
            let mut store = self.store.lock();
            let engine = self.engine.lock();
            let save = self.checkpoint(&engine);
            self.autosave(&mut store, &save);
            self.keep_copy(&mut store, &save)?;
        }
        self.draw(true);
        Ok(())
    }

    /// Drops the recovery copy of the current revision because the user chose not to save it. A
    /// draft stays in the library.
    pub fn discard(&self) -> Result<()> {
        ensure!(
            self.discard_revision(self.revision())?,
            "the design changed before closing"
        );
        Ok(())
    }

    /// Returns false if a new edit arrived after the user chose which revision to discard.
    pub fn discard_revision(&self, approved: u64) -> Result<bool> {
        let mut store = self.store.lock();
        let engine = self.engine.lock();
        if engine.document().revision != approved {
            return Ok(false);
        }
        let cleared = store.forget_copy();
        if let Some(library) = &store.home.library {
            library.note(cleared);
        } else {
            cleared?;
        }
        let saved = activity::Log::saved(&store.home);
        let mut live = self.live.lock();
        live.activity = saved;
        live.autosave = false;
        store.kept = Some(live.document.revision);
        Ok(true)
    }
}
