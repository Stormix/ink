use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Batch {
    pub author: String,
    pub request_id: String,
    pub base_revision: u64,
    #[serde(default)]
    pub label: String,
    pub commands: Vec<Command>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Explicitly allow a batch to address layers on more than one page.
    DocumentScope,
    CreatePage {
        id: String,
        name: String,
    },
    DuplicatePage {
        id: String,
        new_id: String,
        name: String,
    },
    RenamePage {
        id: String,
        name: String,
    },
    ReorderPage {
        id: String,
        index: usize,
    },
    DeletePage {
        id: String,
    },
    SetDocument {
        patch: Patch,
    },
    UnmakeComponent {
        id: String,
    },
    SwapComponent {
        id: String,
        master: String,
    },
    Create {
        node: Node,
        parent: Option<String>,
        index: Option<usize>,
    },
    Update {
        id: String,
        patch: Patch,
    },
    Reparent {
        id: String,
        parent: Option<String>,
        index: Option<usize>,
    },
    Reorder {
        id: String,
        index: usize,
    },
    Delete {
        id: String,
    },
    Duplicate {
        id: String,
        new_id: String,
        #[serde(default)]
        offset: Point,
    },
    PutAsset {
        id: String,
        asset: Asset,
    },
    EditPath {
        id: String,
        edit: PathEdit,
    },
    Boolean {
        ids: Vec<String>,
        operation: BooleanOp,
        new_id: String,
    },
    /// Puts shapes into a new group that draws their combined outline. They stay editable.
    BooleanGroup {
        ids: Vec<String>,
        operation: BooleanOp,
        new_id: String,
    },
    /// Turns a boolean group into the path it draws.
    Flatten {
        id: String,
    },
    MakeComponent {
        id: String,
    },
    Instantiate {
        master: String,
        id: String,
        parent: Option<String>,
        x: f32,
        y: f32,
    },
    Override {
        id: String,
        target: String,
        patch: Patch,
    },
    Reset {
        id: String,
        target: Option<String>,
    },
    Detach {
        id: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    Union,
    Subtract,
    Intersect,
    Xor,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathEdit {
    AddContour {
        contour: Contour,
    },
    DeleteContour {
        contour: usize,
    },
    Insert {
        contour: usize,
        index: usize,
        anchor: Anchor,
    },
    Delete {
        contour: usize,
        index: usize,
    },
    Move {
        contour: usize,
        index: usize,
        position: Point,
    },
    Handle {
        contour: usize,
        index: usize,
        incoming: bool,
        position: Option<Point>,
    },
    Smooth {
        contour: usize,
        index: usize,
        smooth: bool,
    },
    Close {
        contour: usize,
        closed: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    #[serde(default = "pages::default_id")]
    pub page_id: String,
    pub revision: u64,
    pub author: String,
    pub request_id: String,
    pub label: String,
    pub affected: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Failure {
    pub message: String,
    pub revision: u64,
    pub conflicts: Vec<Conflict>,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Failure {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Conflict {
    pub id: String,
    pub field: String,
    pub current: Value,
    /// The revision that last changed this field, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Presence {
    pub page_id: String,
    pub cursor: Option<Point>,
    pub session: String,
    pub name: String,
    pub selection: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reserved: Vec<String>,
    pub camera: Camera,
    pub human: bool,
    /// Only external clients can take requests. This is local to the serving editor.
    #[serde(skip)]
    pub accepts_requests: bool,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            page_id: DEFAULT_PAGE.into(),
            cursor: None,
            session: String::new(),
            name: String::new(),
            selection: Vec::new(),
            request: None,
            reserved: Vec::new(),
            camera: Camera::default(),
            human: false,
            accepts_requests: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            zoom: 1.,
        }
    }
}
