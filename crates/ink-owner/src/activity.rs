//! Local edit times. Only a matching project or recovery snapshot can supply replay targets.

mod storage;

use std::{collections::VecDeque, sync::Arc};

use anyhow::{Result, ensure};
use ink_engine::Entry;
use ink_model::{Change, Document};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{ACTIVITY_PALETTE, Authority, Live, Owner, fallback_slot, history, library::now};
pub use storage::ActivityStamp;
pub(crate) use storage::{moved, remove, sweep};

pub(crate) const RETENTION: u64 = 90 * 24 * 60 * 60 * 1000;
const MAX_EVENTS: usize = 20_000;
const MAX_TARGETS: usize = 100_000;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Edit,
    /// Original revisions in replay order, including every member of a task.
    Undo(Vec<u64>),
    Redo(Vec<u64>),
}

impl Action {
    fn targets(&self) -> usize {
        match self {
            Self::Edit => 0,
            Self::Undo(ids) | Self::Redo(ids) => ids.len(),
        }
    }

    fn between(before: &[Entry], after: &[Entry], revision: u64) -> Self {
        if after.last().is_some_and(|entry| entry.revision == revision) {
            return Self::Edit;
        }
        // Replay changes flags in place. New edits alone can evict an older entry.
        let changed = before
            .iter()
            .zip(after)
            .filter(|(a, b)| a.undone != b.undone);
        let mut targets = Vec::new();
        let mut undo = false;
        for (_, entry) in changed {
            targets.push(entry.revision);
            undo = entry.undone;
        }
        if undo {
            targets.reverse();
            Self::Undo(targets)
        } else {
            Self::Redo(targets)
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub time_ms: u64,
    pub revision: u64,
    pub lineage: u64,
    pub author: String,
    /// None for the designer.
    pub slot: Option<usize>,
    pub palette: u8,
    pub action: Action,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub pages_changed: bool,
    pub renamed: bool,
    pub comments_changed: bool,
}

// Presence names are supplied by clients. Never fall back to a session, request or label.
fn display_name(name: &str) -> &str {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 48
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " .-".contains(c))
        || name.split([' ', '.', '-']).any(|s| s.len() > 20)
        || ["bearer ", "sk-", "password ", "token "]
            .iter()
            .any(|prefix| name.to_ascii_lowercase().starts_with(prefix))
    {
        "Agent"
    } else {
        name
    }
}

impl Live {
    pub(super) fn record_activity(&mut self, change: &Change, doc: &Document, history: &[Entry]) {
        let human = self
            .clients
            .get(&change.author)
            .map_or(change.author == "human", |p| p.human);
        let (author, slot) = if human {
            ("You", None)
        } else {
            let slot = self
                .slots
                .get(&change.author)
                .unwrap_or_else(|| fallback_slot(&change.author));
            let name = self
                .authors
                .get(&change.author)
                .map_or("Agent", |s| display_name(s));
            (name, Some(slot))
        };
        let mut event = Event {
            time_ms: now(),
            revision: change.revision,
            lineage: self.activity.lineage,
            author: author.into(),
            slot,
            palette: ACTIVITY_PALETTE,
            action: Action::between(&self.history, history, change.revision),
            added: 0,
            changed: 0,
            removed: 0,
            pages_changed: self.document.pages != doc.pages,
            renamed: self.document.name != doc.name,
            comments_changed: self.document.comments != doc.comments,
        };
        for id in &change.affected {
            match (
                self.document.nodes.contains_key(id),
                doc.nodes.contains_key(id),
            ) {
                (false, true) => event.added += 1,
                (true, false) => event.removed += 1,
                (true, true) => event.changed += 1,
                _ => {}
            }
        }
        self.activity.push(event);
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Log {
    /// Events in older lineages can be shown, but never replayed against this engine.
    pub lineage: u64,
    pub events: VecDeque<Arc<Event>>,
    #[serde(skip)]
    targets: usize,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            lineage: Uuid::new_v4().as_u64_pair().0,
            events: VecDeque::new(),
            targets: 0,
        }
    }
}

impl Log {
    pub(crate) fn new_lineage(&mut self) {
        self.lineage = Uuid::new_v4().as_u64_pair().0;
    }

    fn push(&mut self, event: Event) {
        self.targets += event.action.targets();
        self.events.push_back(Arc::new(event));
        while self.events.len() > MAX_EVENTS || self.targets > MAX_TARGETS {
            self.targets -= self.events.pop_front().unwrap().action.targets();
        }
    }

    fn expire(&mut self) {
        let cutoff = now().saturating_sub(RETENTION);
        self.events.retain(|e| e.time_ms > cutoff);
        self.targets = self.events.iter().map(|e| e.action.targets()).sum();
    }
}

impl Owner {
    /// Revision and activity lineage under one lock. Clear changes only the lineage.
    pub fn activity_stamp(&self) -> Option<(u64, u64)> {
        if !matches!(self.authority, Authority::Local) {
            return None;
        }
        let live = self.live.lock();
        Some((live.document.revision, live.activity.lineage))
    }

    /// For local history views only. Activity is deliberately absent from Snapshot.
    pub fn activity(&self) -> Result<Log> {
        ensure!(
            matches!(self.authority, Authority::Local),
            "Activity is private"
        );
        let mut live = self.live.lock();
        live.activity.expire();
        Ok(live.activity.clone())
    }

    /// Recent activity for the close dialog, including undo and redo since the last save.
    pub fn unsaved_activity(&self, limit: usize) -> Vec<(Arc<Event>, Option<String>)> {
        if !matches!(self.authority, Authority::Local) {
            return vec![];
        }
        let live = self.live.lock();
        let saved = live.saved.unwrap_or(0);
        live.activity
            .events
            .iter()
            .rev()
            .take_while(|event| event.lineage == live.activity.lineage && event.revision > saved)
            .take(limit)
            .map(|event| {
                let label = live
                    .history
                    .iter()
                    .rev()
                    .find(|entry| entry.revision == event.revision)
                    .filter(|entry| !entry.label.is_empty())
                    .map(|entry| entry.label.clone());
                (event.clone(), label)
            })
            .collect()
    }

    /// Clear this design and its current recovery copy, serialized with saves and commits.
    pub fn clear_activity(&self) -> Result<()> {
        ensure!(
            matches!(self.authority, Authority::Local),
            "Activity is private"
        );
        let store = self.store.lock();
        let _engine = self.engine.lock();
        if let Some((path, _)) = history::project(&store.home) {
            remove(&path)?;
        }
        if let Some(slot) = &store.home.slot {
            remove(&slot.path)?;
        }
        self.live.lock().activity = Log::default();
        Ok(())
    }
}
