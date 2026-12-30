//! Optional Home details. Listing and restoring work never depend on these reads.

use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Read,
};

use serde::Deserialize;

use super::{Library, RECOVERY, Recovery, Slot, checked, millis, read_header};
use crate::{
    ACTIVITY_PALETTE, SESSION_SLOTS,
    activity::{Action, Log},
    history,
    storage::LIMIT,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecoveryOriginal {
    Unsaved,
    Missing,
    Busy,
    Changed,
    Unchanged,
    #[default]
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RecoveryAuthor {
    pub author: String,
    /// The recorded session colors, or None for the designer.
    pub slot: Option<usize>,
    pub count: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RecoveryDetails {
    pub original: RecoveryOriginal,
    /// The unchanged file's modification time in Unix milliseconds.
    pub modified: Option<u64>,
    /// None when the log cannot account for every unsaved revision.
    pub changes: Option<Vec<RecoveryAuthor>>,
}

#[derive(Deserialize)]
struct Identity {
    id: String,
    revision: u64,
}

impl Library {
    /// Inspect a listed copy off the UI thread. Restore still checks the original and its lock.
    pub fn recovery_details(&self, work: &Recovery) -> RecoveryDetails {
        self.inspect_recovery(work).unwrap_or_default()
    }

    fn inspect_recovery(&self, work: &Recovery) -> Option<RecoveryDetails> {
        let id = checked(&work.id).ok()?;
        let copy = self.slot(id, RECOVERY);
        if !Slot::is_free(&self.slot(id, "lock")).ok()? {
            return None;
        }
        let (header, body) = read_header(&copy).ok()?;
        if header.document != work.document
            || header.revision != work.revision
            || header.kept != work.kept
            || header.path != work.path
        {
            return None;
        }
        let status = |original| {
            Some(RecoveryDetails {
                original,
                ..Default::default()
            })
        };
        let Some(path) = header.path else {
            return status(RecoveryOriginal::Unsaved);
        };
        if !path.try_exists().ok()? {
            return status(RecoveryOriginal::Missing);
        }
        if !Slot::is_free(&path.with_extension("ink.lock")).ok()? {
            return status(RecoveryOriginal::Busy);
        }
        let base = header.base?;
        if !path.metadata().ok()?.is_file() {
            return None;
        }
        let file = File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        if meta.len() != base.contents().0 {
            return status(RecoveryOriginal::Changed);
        }
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if history::contents(&bytes) != base.contents() {
            return status(RecoveryOriginal::Changed);
        }
        let saved: Identity = serde_json::from_slice(&bytes).ok()?;
        if saved.id != work.document {
            return None;
        }
        let modified = meta.modified().ok().map(millis).filter(|time| *time != 0);
        bytes.clear();
        let changes = (|| {
            body.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 > LIMIT {
                return None;
            }
            let recovered: Identity = serde_json::from_slice(&bytes).ok()?;
            if recovered.id != work.document || recovered.revision != work.revision {
                return None;
            }
            let log = Log::read(&copy, history::contents(&bytes));
            authors(&log, saved.revision, recovered.revision)
        })();
        Some(RecoveryDetails {
            original: RecoveryOriginal::Unchanged,
            modified,
            changes,
        })
    }
}

fn authors(log: &Log, saved: u64, kept: u64) -> Option<Vec<RecoveryAuthor>> {
    let mut revision = saved;
    let mut edits = HashMap::new();
    for event in log
        .events
        .iter()
        .filter(|e| e.lineage == log.lineage && e.revision > saved)
    {
        revision = revision.checked_add(1)?;
        if event.revision != revision
            || event.palette != ACTIVITY_PALETTE
            || event.slot.is_some_and(|slot| slot >= SESSION_SLOTS)
        {
            return None;
        }
        match &event.action {
            Action::Edit => {
                edits.insert(revision, (event, true));
            }
            Action::Undo(targets) | Action::Redo(targets) => {
                let active = matches!(event.action, Action::Redo(_));
                for target in targets {
                    // Replaying an edit from before the save cannot be explained by this range.
                    let (_, present) = edits.get_mut(target)?;
                    if *present == active {
                        return None;
                    }
                    *present = active;
                }
            }
        }
    }
    if revision != kept {
        return None;
    }
    let mut counts = BTreeMap::new();
    for (event, active) in edits.into_values() {
        if active {
            *counts.entry((event.slot, &event.author)).or_insert(0) += 1;
        }
    }
    Some(
        counts
            .into_iter()
            .map(|((slot, author), count)| RecoveryAuthor {
                author: author.clone(),
                slot,
                count,
            })
            .collect(),
    )
}
