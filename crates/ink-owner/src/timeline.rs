//! Local history stays separate from the live snapshot served to agents.

use super::*;
use activity::{Action, Event, Log};
use ink_engine::{Historical, HistoryReader, HistoryStep};
mod frames;
pub use frames::{FramePreview, FrameVersion};

pub struct HistoryPreview {
    past: Historical,
    events: Vec<Arc<Event>>,
    snapshot: Snapshot,
}

impl HistoryPreview {
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// The live revision against which the designer reviewed this version.
    pub fn head(&self) -> u64 {
        self.past.head()
    }
}

impl Log {
    fn preview(&self, reader: HistoryReader, selected: &Arc<Event>) -> Option<HistoryPreview> {
        let events = self.since(selected)?;
        let steps: Vec<_> = events.iter().map(|event| step(event)).collect();
        let past = reader.rebuild(&steps)?;
        Some(HistoryPreview {
            snapshot: snapshot(past.document().clone()),
            past,
            events,
        })
    }

    fn since(&self, selected: &Arc<Event>) -> Option<Vec<Arc<Event>>> {
        if selected.lineage != self.lineage {
            return None;
        }
        let start = self
            .events
            .iter()
            .position(|event| Arc::ptr_eq(event, selected))?;
        if self
            .events
            .iter()
            .take(start)
            .any(|event| event.lineage == self.lineage && event.revision >= selected.revision)
        {
            return None;
        }
        let cutoff = library::now().saturating_sub(activity::RETENTION);
        self.events
            .iter()
            .skip(start)
            .map(|event| {
                (event.lineage == self.lineage && event.time_ms > cutoff).then(|| event.clone())
            })
            .collect()
    }
}

impl Owner {
    /// Run on a worker with the actual event returned by activity(). A revision number
    /// alone can refer to discarded work, even within the same saved lineage.
    pub fn preview_history(&self, selected: &Arc<Event>) -> Option<HistoryPreview> {
        if !matches!(self.authority, Authority::Local) {
            return None;
        }
        let (reader, log) = {
            let engine = self.engine.lock();
            (engine.history_reader(), self.live.lock().activity.clone())
        };
        log.preview(reader, selected)
    }

    /// Keep the preview on failure. A new review must capture a fresh head.
    pub fn restore_preview(
        &self,
        preview: &HistoryPreview,
        request_id: &str,
    ) -> Result<Change, Failure> {
        self.commit(|engine| {
            if !matches!(self.authority, Authority::Local)
                || !self
                    .live
                    .lock()
                    .activity
                    .since(&preview.events[0])
                    .is_some_and(|events| {
                        events.len() == preview.events.len()
                            && events
                                .iter()
                                .zip(&preview.events)
                                .all(|(a, b)| Arc::ptr_eq(a, b))
                    })
            {
                return Err(Failure {
                    revision: engine.document().revision,
                    message: "This history changed. Review the current design first.".into(),
                    conflicts: Vec::new(),
                });
            }
            engine.restore_revision(&preview.past, "human", request_id)
        })
    }
}

fn step(event: &Event) -> (u64, HistoryStep<'_>) {
    (
        event.revision,
        match &event.action {
            Action::Edit => HistoryStep::Edit,
            Action::Undo(ids) => HistoryStep::Undo(ids),
            Action::Redo(ids) => HistoryStep::Redo(ids),
        },
    )
}

fn snapshot(document: Arc<Document>) -> Snapshot {
    let scene = Arc::new(ink_scene::resolve_for_editor(&document));
    Snapshot {
        pages: Pages::new(&document, &scene),
        document,
        scene,
        presence: Vec::new(),
        history: Arc::default(),
        changes: Vec::new(),
    }
}

impl Library {
    /// Read a Home thumbnail without opening a session or acquiring a project lease.
    /// Reopening for restore must resolve the event against the new owner's log.
    pub fn saved_preview(&self, place: &Place, selected: &Event) -> Option<Snapshot> {
        let (design, path) = self.activity_paths(place)?;
        let stamp = activity::ActivityStamp::read(&design, &path)?;
        let (bytes, _) = storage::read_whole(&design).ok()?;
        let contents = history::contents(&bytes);
        let mut engine = Engine::new(storage::parse(&bytes).ok()?).ok()?;
        drop(bytes);
        let log = Log::read(&path, contents);
        let event = log.events.iter().find(|e| e.as_ref() == selected)?;
        let image = if event.revision == engine.document().revision {
            if log.since(event)?.len() != 1 {
                return None;
            }
            snapshot(engine.shared_document())
        } else {
            let saved = history::read(&path, engine.document(), contents)?;
            if !engine.restore_history(saved.edits) {
                return None;
            }
            log.preview(engine.history_reader(), event)?.snapshot
        };
        (activity::ActivityStamp::read(&design, &path)? == stamp).then_some(image)
    }

    pub fn draft_from_preview(&self, preview: &HistoryPreview, name: &str) -> Result<Owner> {
        let mut document = (**preview.past.document()).clone();
        document.name = name.trim().into();
        ensure!(!document.name.is_empty(), "Enter a draft name.");
        self.independent_draft(document)
    }
}
