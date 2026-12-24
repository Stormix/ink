//! Says who made a change, so an agent that lost to it knows whose work it would overwrite.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ink_owner::Snapshot;

use crate::wire::Fault;

const MAX_CONFLICTS: usize = 100;

/// Names by session, kept after an agent disconnects.
#[derive(Default)]
pub struct Names(Mutex<HashMap<String, String>>);

impl Names {
    pub fn learn(&self, session: &str, name: &str) {
        self.lock().insert(session.into(), name.into());
    }

    /// Everyone who is not an agent works in Ink itself.
    pub fn of(&self, author: &str) -> String {
        if author == "disk" {
            return "the file on disk".into();
        }
        let known = self.lock().get(author).cloned();
        known.unwrap_or_else(|| {
            if author.starts_with("agent-") {
                "another agent".into()
            } else {
                "the user".into()
            }
        })
    }

    /// Adds the layer's name and the edit behind each conflict, as far as the change log reaches.
    pub fn explain(&self, fault: &mut Fault, snapshot: &Snapshot, session: &str) {
        fault.conflicts_omitted = fault.conflicts.len().saturating_sub(MAX_CONFLICTS);
        fault.conflicts.truncate(MAX_CONFLICTS);
        let mut latest = None;
        for clash in &mut fault.conflicts {
            let conflict = &clash.conflict;
            let node = snapshot.document.nodes.get(&conflict.id);
            clash.name = node.map(|node| node.name.clone());
            let Some(revision) = conflict.revision else {
                continue;
            };
            let mut changes = snapshot.changes.iter();
            if let Some(change) = changes.find(|change| change.revision == revision) {
                clash.changed_by = Some(self.of(&change.author));
                clash.yours = change.author == session;
                clash.label = Some(change.label.clone());
                latest = latest.max(Some(revision));
            }
        }
        let clash = latest.and_then(|latest| {
            let mut conflicts = fault.conflicts.iter();
            conflicts.find(|clash| clash.conflict.revision == Some(latest))
        });
        if let Some(clash) = clash {
            let who = match &clash.changed_by {
                _ if clash.yours => "you",
                Some(name) => name,
                None => return,
            };
            fault.message = format!(
                "{}. The latest of these changes is “{}” by {who}, revision {}",
                fault.message,
                clash.label.as_deref().unwrap_or_default(),
                latest.unwrap_or_default(),
            );
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
