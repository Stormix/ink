//! Runs design scripts and returns the document commands they ask for.
//!
//! A script sees a snapshot. It cannot reach files, the network or other programs, and it never
//! changes the document itself: the caller commits [`Output::commands`] as one ordinary batch at
//! the snapshot's revision, so conflicts, validation and undo work as they do for any edit.
//!
//! Each run happens in its own `ink-script-worker` process. QuickJS limits time and memory from
//! the inside, and killing the process covers native loops that QuickJS cannot interrupt.

pub mod api;
pub mod clip;
pub mod design;
mod header;
pub mod layout;
mod motion_styles;
mod presets;
mod process;
pub mod replay;
mod skills;
mod wire;

#[doc(hidden)]
pub use wire::decode_worker_request;

pub use header::{Header, Input, InputKind};
pub use presets::{PRESETS, Preset};
pub use skills::{SKILLS, Skill};

use std::collections::BTreeMap;
use std::sync::Arc;

use ink_model::{Command, Document, Point};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use layout::Issue;
use replay::FailedTest;

pub const MAX_COMMANDS: usize = 10_000;
/// Layers one generator script may return, counting nested ones.
pub const MAX_GENERATED: usize = 2_000;
/// Tools one program may line up for after its edits.
pub const MAX_AFTER: usize = 16;
pub const MAX_READ: usize = 256;
pub const TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    /// A revision from an engine, which the worker does not validate again.
    #[serde(with = "wire")]
    pub document: Arc<Document>,
    /// Where new top-level layers go.
    pub page_id: String,
    pub selection: Vec<String>,
    pub source: String,
    /// Used for the frame when the header has no name, such as the script's file name.
    pub name: String,
    /// Values for the inputs the header declares. Missing ones take their default.
    pub inputs: BTreeMap<String, Value>,
    /// A frame whose content the returned layers replace. Without one they get a new frame.
    pub target: Option<String>,
    /// Top left corner of that new frame. The default is beside the page's content.
    pub at: Option<Point>,
    /// Global variables kept from an earlier run in the same session.
    pub globals: Map<String, Value>,
    /// Lets the script change other pages and the document's settings too.
    pub whole_document: bool,
    /// Answers to the tools the script has called so far, in order. `None` turns tools off.
    ///
    /// A script cannot wait, so one that calls a tool stops there and reports it in
    /// [`Output::pending`]. The caller runs the tool and then the script again with the answer.
    pub replies: Option<Vec<Reply>>,
    /// Makes the ids of new layers the same each time the script runs. Random without one.
    pub seed: Option<String>,
    /// Compare the layout and the recorded tests before and after, and report new problems.
    pub check: bool,
    /// The caller commits the commands, which checks them. The worker then leaves out checking
    /// edits that the script did not read back. When the commit fails, run the script again
    /// without this to find the line at fault.
    pub unchecked: bool,
}

/// A tool outside the document that a script asked for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub tool: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reply {
    pub call: Call,
    pub outcome: Result<Value, Refusal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

impl Request {
    pub fn new(document: &Document, page_id: &str, source: &str) -> Self {
        Self::shared(Arc::new(document.clone()), page_id, source)
    }

    /// The same without copying the document.
    pub fn shared(document: Arc<Document>, page_id: &str, source: &str) -> Self {
        Self {
            document,
            page_id: page_id.into(),
            source: source.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    /// Empty when the script only read the document.
    pub commands: Vec<Command>,
    /// What the script returned, or null when it returned layers.
    pub result: Value,
    pub logs: Vec<String>,
    /// What the script asked to select.
    pub selection: Option<Vec<String>>,
    /// The frame that holds the returned layers.
    pub frame: Option<String>,
    pub globals: Map<String, Value>,
    /// The script stopped at this call and needs its answer. Everything else is empty then.
    pub pending: Option<Call>,
    /// Tools to run once the edits are committed.
    pub after: Vec<Call>,
    /// Layout problems the edits caused, when asked for.
    pub issues: Vec<Issue>,
    /// Recorded tests that passed until these edits, when asked for.
    pub tests_failed: Vec<FailedTest>,
    /// Layers the script looked at, up to [`MAX_READ`], in order.
    pub read: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptError {
    pub message: String,
    /// Line in the script, counting from 1.
    pub line: Option<u32>,
    pub logs: Vec<String>,
}

impl ScriptError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "Line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ScriptError {}

/// Runs a script to completion. Blocks for at most a few seconds.
pub fn run(mut request: Request) -> Result<Output, ScriptError> {
    request.inputs = Header::parse(&request.source)?.resolve(&request.inputs)?;
    process::run(request)
}
