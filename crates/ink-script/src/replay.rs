//! Recorded tests that an edit broke, each with a plain reason.

use ink_model::Document;
use ink_scene::Scene;
use ink_scene::play::{recorded, replay_until, words};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FailedTest {
    pub name: String,
    /// The frame it starts from.
    pub start: String,
    /// The place of the step that failed, from 0. Without one every step worked and it ended wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    pub reason: String,
}

impl FailedTest {
    /// Whether the test of this name passes in another version of the document. Nothing when `end`
    /// comes first.
    pub fn passes(&self, document: &Document, scene: &Scene, end: Instant) -> Option<bool> {
        let (start, name) = (&self.start, &self.name);
        let node = document.nodes.get(start);
        let Some(test) = node.and_then(|node| node.own_recordings().remove(name)) else {
            return Some(false);
        };
        let verdict = replay_until(document, scene, start, name, &test, Some(end))?;
        Some(verdict.passed)
    }
}

/// Whether any frame has recorded tests, without reading them.
pub fn has_tests(document: &Document) -> bool {
    let mut roots = document.roots.iter();
    roots.any(|id| {
        let node = document.nodes.get(id);
        node.is_some_and(|node| node.own_tests().is_some())
    })
}

/// Tests that fail, and whether all of them were repeated before `end`.
pub fn failing(document: &Document, scene: &Scene, end: Instant) -> (Vec<FailedTest>, bool) {
    let mut failed = vec![];
    for (start, name, test) in recorded(document) {
        let Some(verdict) = replay_until(document, scene, start, &name, &test, Some(end)) else {
            return (failed, false);
        };
        if !verdict.passed {
            failed.push(FailedTest {
                reason: words(&verdict, document),
                step: verdict.step,
                start: start.into(),
                name,
            });
        }
    }
    (failed, true)
}
