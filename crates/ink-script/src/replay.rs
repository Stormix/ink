//! Recorded tests that an edit broke, each with a plain reason.

use ink_model::Document;
use ink_scene::Scene;
use ink_scene::play::{Verdict, replay, replay_all, words};
use serde::{Deserialize, Serialize};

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
    /// Whether the test of this name passes in another version of the document.
    pub fn passes(&self, document: &Document, scene: &Scene) -> bool {
        let Some(node) = document.nodes.get(&self.start) else {
            return false;
        };
        let tests = node.own_recordings();
        tests
            .get(&self.name)
            .is_some_and(|test| replay(document, scene, &self.start, &self.name, test).passed)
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

pub fn failing(document: &Document, scene: &Scene) -> Vec<FailedTest> {
    replay_all(document, scene)
        .into_iter()
        .filter(|verdict| !verdict.passed)
        .map(|verdict| {
            let reason = words(&verdict, document);
            let Verdict {
                name, start, step, ..
            } = verdict;
            FailedTest {
                name,
                start,
                step,
                reason,
            }
        })
        .collect()
}
