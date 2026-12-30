//! Protects unsaved work in the background while an owner from a library is open.

use crate::library::{Library, Slot};
use crate::storage::{Fingerprint, explain};
use crate::{Checkpoint, Owner, Place, Snapshot, Store};
use anyhow::Result;
use parking_lot::Mutex;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How often to look for changes made outside Ink, and to retry after a failure.
const POLL: Duration = Duration::from_secs(3);
/// Wait for a pause in editing, but not longer than `LONGEST` during a steady stream.
const QUIET: Duration = Duration::from_millis(800);
const LONGEST: Duration = Duration::from_secs(5);
const REST_LIMIT: Duration = Duration::from_secs(30);
/// Each failed autosave writes the whole design beside the file, so failures space out.
const RETRY_LIMIT: Duration = Duration::from_secs(60);
const THUMBNAIL_INTERVAL: Duration = Duration::from_secs(20);
const THUMBNAIL_SIDE: f32 = 640.;

pub(crate) fn start(owner: &Owner) {
    let (wake, edits) = channel();
    // The document may already be ahead of the disk, like an import.
    let _ = wake.send(());
    owner.live.lock().keeper = Some(wake);
    // Only weak references, so that the last owner to go ends the thread.
    let (live, engine) = (Arc::downgrade(&owner.live), Arc::downgrade(&owner.engine));
    let store = Arc::downgrade(&owner.store);
    thread::spawn(move || {
        let mut retry = Retry::default();
        let mut drawing: Option<JoinHandle<()>> = None;
        loop {
            match edits.recv_timeout(POLL) {
                Ok(()) => {
                    let began = Instant::now();
                    while began.elapsed() < LONGEST && edits.recv_timeout(QUIET).is_ok() {}
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let began = Instant::now();
            {
                let (Some(live), Some(engine), Some(held)) =
                    (live.upgrade(), engine.upgrade(), store.upgrade())
                else {
                    return;
                };
                let owner = Owner {
                    authority: super::Authority::Local,
                    live,
                    engine,
                    store: held,
                };
                owner.watch_file();
                owner.protect(&mut retry);
                // A picture can take seconds, and edits made meanwhile need protection too.
                if drawing.as_ref().is_none_or(JoinHandle::is_finished) {
                    drawing = owner.sketch(false).map(|sketch| {
                        let store = store.clone();
                        thread::spawn(move || sketch.finish(&store))
                    });
                }
            }
            // Large documents take a while to write. Leave the machine mostly to the user.
            thread::sleep((began.elapsed() * 4).min(REST_LIMIT));
        }
    });
}

/// When a failing autosave may try again.
#[derive(Default)]
struct Retry(Option<(Instant, Duration)>);

impl Retry {
    fn is_due(&self) -> bool {
        self.0.is_none_or(|(failed, wait)| failed.elapsed() >= wait)
    }

    fn note(&mut self, failed: bool) {
        self.0 = failed.then(|| {
            let wait = self.0.map_or(POLL, |(_, wait)| wait * 2);
            (Instant::now(), wait.min(RETRY_LIMIT))
        });
    }
}

/// A thumbnail to draw. It does not keep the design open.
pub(crate) struct Sketch {
    library: Library,
    place: Place,
    revision: u64,
    contents: Option<Fingerprint>,
    snapshot: Snapshot,
}

impl Sketch {
    fn finish(self, store: &Weak<Mutex<Store>>) {
        let png = thumbnail(&self.snapshot);
        let library = &self.library;
        library.note(library.set_thumbnail(&self.place, png.as_deref(), self.contents));
        if let Some(store) = store.upgrade() {
            let mut store = store.lock();
            store.drawn = Some(self.revision);
            store.drawn_at = Some(Instant::now());
        }
    }
}

impl Owner {
    /// Notices when something else changes the file, before the user tries to save.
    fn watch_file(&self) {
        let mut store = self.store.lock();
        let known = self.live.lock().external.clone();
        let Some(project) = store.file() else { return };
        // An unreadable file is reported when saving. It may only be busy.
        if let Ok(change) = project.check(known.as_ref()) {
            self.live.lock().external = change;
        }
    }

    fn protect(&self, retry: &mut Retry) {
        let mut store = self.store.lock();
        if !self.dirty() {
            return;
        }
        let save = self.current();
        if retry.is_due() {
            retry.note(self.autosave(&mut store, &save));
        }
        let _ = self.keep_copy(&mut store, &save);
    }

    /// True when a save was needed and failed.
    pub(crate) fn autosave(&self, store: &mut Store, save: &Checkpoint) -> bool {
        let wanted = {
            let live = self.live.lock();
            live.autosave && live.dirty() && live.external.is_none() && live.upgrade().is_none()
        };
        // A failure is in the status, and the recovery copy still gets written.
        wanted
            && store.home.restored_from.is_none()
            && store.file().is_some()
            && self.save_file(store, save).is_err()
    }

    pub(crate) fn keep(&self) -> Result<()> {
        self.keep_copy(&mut self.store.lock(), &self.current())
    }

    /// Writes edits that are not in the project yet to the draft or the recovery copy.
    pub(crate) fn keep_copy(&self, store: &mut Store, save: &Checkpoint) -> Result<()> {
        if store.home.library.is_none() {
            return Ok(());
        }
        let revision = save.document.revision;
        let result = if self.live.lock().saved == Some(revision) {
            store.forget_copy()
        } else if store.home.draft.is_some() && self.write_draft(store, save) {
            Ok(())
        } else if store.kept == Some(revision) {
            return Ok(());
        } else {
            Self::write_copy(store, save)
        };
        self.live.lock().keep_error = result.as_ref().err().map(explain);
        result
    }

    pub(crate) fn write_draft(&self, store: &mut Store, save: &Checkpoint) -> bool {
        let document = &save.document;
        let Some(project) = store.home.project.as_mut() else {
            return false;
        };
        // Someone may have edited the file inside the library. Then use a recovery copy instead.
        if project.write(document).is_err() {
            return false;
        }
        self.live.lock().saved = Some(document.revision);
        save.store(&store.home);
        self.settled(store, document);
        true
    }

    /// Writes the recovery copy, claiming one for this session the first time.
    pub(crate) fn write_copy(store: &mut Store, save: &Checkpoint) -> Result<()> {
        let home = &mut store.home;
        let slot = match (&home.slot, &home.library) {
            (Some(slot), _) => slot,
            (None, Some(library)) => home.slot.insert(Slot::new(library)?),
            (None, None) => anyhow::bail!("this document has no library"),
        };
        let file = home.project.as_ref().filter(|_| home.draft.is_none());
        slot.write(
            save,
            file.map(|project| project.path.as_path()),
            file.and_then(|project| project.seen),
        )?;
        store.kept = Some(save.document.revision);
        Ok(())
    }

    /// Draws the first page as it is on disk.
    pub(crate) fn draw(&self, now: bool) {
        if let Some(sketch) = self.sketch(now) {
            sketch.finish(&Arc::downgrade(&self.store));
        }
    }

    /// What to draw, when the thumbnail is out of date.
    fn sketch(&self, now: bool) -> Option<Sketch> {
        let mut store = self.store.lock();
        let (library, place) = (store.home.library.clone()?, store.place()?);
        let recent = store
            .drawn_at
            .is_some_and(|at| at.elapsed() < THUMBNAIL_INTERVAL);
        let snapshot = self.snapshot();
        let revision = snapshot.document.revision;
        let blank = snapshot.document.nodes.is_empty() && matches!(place, Place::Draft(_));
        if self.dirty() || blank || store.drawn == Some(revision) || (recent && !now) {
            return None;
        }
        let contents = store.home.project.as_ref().and_then(|project| project.seen);
        if store.drawn.is_none() && contents.is_some_and(|seen| library.is_drawn(&place, seen)) {
            store.drawn = Some(revision);
            return None;
        }
        Some(Sketch {
            library,
            place,
            revision,
            contents,
            snapshot,
        })
    }
}

/// A design that can't be drawn goes without a picture. It must still save and close.
fn thumbnail(snapshot: &Snapshot) -> Option<Vec<u8>> {
    catch_unwind(AssertUnwindSafe(|| picture(snapshot))).ok()?
}

fn picture(snapshot: &Snapshot) -> Option<Vec<u8>> {
    let page = snapshot.document.pages.first()?;
    let view = snapshot.page(&page.id).ok()?;
    let area = view.scene.extent()?;
    let scale = (THUMBNAIL_SIDE / area.width.max(area.height)).min(2.);
    ink_scene::png(&view.document, &view.scene, None, scale).ok()
}
