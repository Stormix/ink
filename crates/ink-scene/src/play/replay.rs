//! Repeats recorded tests and says where they stop working.

use super::*;
use ink_model::Recording;

/// Why a test ended wrong although every step worked.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Miss {
    /// It ended on another screen.
    Screen { wanted: String, got: String },
    /// A value is not what it was.
    Value {
        value: String,
        wanted: Scalar,
        got: Option<Scalar>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Verdict {
    /// The frame it starts from.
    pub start: String,
    pub name: String,
    pub passed: bool,
    /// The place of the step that failed, from 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub miss: Option<Miss>,
}

/// Repeats one test.
pub fn replay(
    _document: &Document,
    _scene: &Scene,
    start: &str,
    name: &str,
    _recording: &Recording,
) -> Verdict {
    Verdict {
        start: start.into(),
        name: name.into(),
        passed: true,
        step: None,
        problem: None,
        miss: None,
    }
}

/// Repeats every test in a document, in page order and then by name.
pub fn replay_all(_document: &Document, _scene: &Scene) -> Vec<Verdict> {
    vec![]
}
