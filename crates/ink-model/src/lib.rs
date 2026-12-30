use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

mod commands;
pub use commands::*;
mod components;
pub use components::{Look, Looks, Staged};
mod script;
pub use script::*;
pub mod design;
pub use design::*;
mod appearance;
pub use appearance::*;
mod flow;
pub use flow::*;
mod export;
pub use export::*;
mod limits;
pub use limits::{MAX_TRACK_VALUE, MAX_TRACKS};
mod typography;
pub use typography::*;
mod shape;
pub use shape::*;
mod boolean;
mod smoothing;
mod text_path;
pub use text_path::TextPath;
mod comments;
pub use comments::*;
mod pages;
pub use pages::*;
mod motion;
pub use motion::*;
mod prototype;
pub use prototype::*;
mod states;
mod video;
pub use video::*;
mod validation;

pub type Patch = serde_json::Map<String, Value>;
pub const SECTIONS: &[&str] = &["design", "appearance", "flow", "shape", "typography"];
pub const MAX_ASSET_BYTES: usize = 128 * 1024 * 1024;

pub fn fresh_id() -> String {
    Uuid::new_v4().to_string()
}

/// Compose overrides without freezing sibling properties inherited from a master.
pub fn merge_patch(into: &mut Patch, from: &Patch) {
    for (field, value) in from {
        if let Some(fields) = value
            .as_object()
            .filter(|_| SECTIONS.contains(&field.as_str()))
        {
            let slot = into
                .entry(field.clone())
                .or_insert_with(|| Value::Object(Patch::new()));
            if let Some(previous) = slot.as_object_mut() {
                for (key, change) in fields {
                    if field == "design"
                        && let Some(map) = previous.get_mut(key).and_then(Value::as_object_mut)
                        && let Some(additions) = change.as_object()
                    {
                        map.extend(additions.clone());
                    } else {
                        previous.insert(key.clone(), change.clone());
                    }
                }
                continue;
            }
        }
        into.insert(field.clone(), value.clone());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PathData {
    pub contours: Vec<Contour>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contour {
    pub anchors: Vec<Anchor>,
    pub closed: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub position: Point,
    pub incoming: Option<Point>,
    pub outgoing: Option<Point>,
    #[serde(default)]
    pub smooth: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Frame,
    Group,
    #[default]
    Rectangle,
    Ellipse,
    Text,
    Path,
    Instance,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sizing {
    #[default]
    Fixed,
    Fit,
    Fill,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Free,
    Row,
    Column,
    /// Columns filled in layer order from left to right and top to bottom.
    Grid,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnTrack {
    Px(f32),
    Fr(f32),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    pub direction: Direction,
    pub gap: f32,
    /// Top, right, bottom, left.
    pub padding: [f32; 4],
    pub justify: Align,
    pub align: Align,
    /// For a row or column with a size: what does not fit goes on another line.
    pub wrap: bool,
    /// Space between wrapped lines or grid rows. Without it, they use `gap`.
    pub line_gap: Option<f32>,
    /// Columns in a grid, or the most it can have when `min_column` is set.
    pub columns: Option<u16>,
    /// Makes a grid use as many columns as fit at this width or wider.
    pub min_column: Option<f32>,
    /// Explicit grid widths, in place of a column count or minimum.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracks: Option<Vec<ColumnTrack>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub mime: String,
    #[serde(with = "image_bytes")]
    pub data: std::sync::Arc<[u8]>,
}

mod image_bytes {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&base64::display::Base64Display::new(bytes, &STANDARD))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Arc<[u8]>, D::Error> {
        let data = String::deserialize(de)?;
        STANDARD
            .decode(data)
            .map(Arc::from)
            .map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub offset: f32,
    pub color: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Stretch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Fill {
    Solid {
        color: String,
    },
    Linear {
        angle: f32,
        stops: Vec<Stop>,
    },
    Radial {
        center: Point,
        radius: f32,
        stops: Vec<Stop>,
    },
    Image {
        asset: String,
        #[serde(default)]
        fit: ImageFit,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub color: String,
    pub width: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub page_id: String,
    pub name: String,
    pub kind: Kind,
    pub children: Vec<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub opacity: f32,
    pub visible: bool,
    pub locked: bool,
    pub clip: bool,
    pub radius: f32,
    pub fill: Option<Fill>,
    pub stroke: Option<Stroke>,
    pub shadow: Option<Shadow>,
    pub text: String,
    pub font_size: f32,
    pub font_family: String,
    pub font_weight: u16,
    pub layout: Layout,
    pub width_mode: Sizing,
    pub height_mode: Sizing,
    pub path: PathData,
    pub even_odd: bool,
    pub view_box: Option<Rect>,
    pub design: NodeDesign,
    pub appearance: Appearance,
    pub flow: Flow,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub export_settings: Vec<ExportSetting>,
    pub shape: ShapeStyle,
    pub typography: Typography,
    pub script: Option<Generated>,
    pub component: bool,
    pub master: Option<String>,
    pub overrides: BTreeMap<String, Patch>,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            id: String::new(),
            page_id: DEFAULT_PAGE.into(),
            name: String::new(),
            kind: Kind::Rectangle,
            children: vec![],
            x: 0.,
            y: 0.,
            width: 100.,
            height: 100.,
            rotation: 0.,
            flip_x: false,
            flip_y: false,
            opacity: 1.,
            visible: true,
            locked: false,
            clip: false,
            radius: 0.,
            fill: None,
            stroke: None,
            shadow: None,
            text: String::new(),
            font_size: 16.,
            font_family: "Segoe UI".into(),
            font_weight: 400,
            layout: Layout::default(),
            width_mode: Sizing::Fixed,
            height_mode: Sizing::Fixed,
            path: PathData::default(),
            even_odd: false,
            view_box: None,
            design: Default::default(),
            appearance: Default::default(),
            flow: Default::default(),
            export_settings: vec![],
            shape: Default::default(),
            typography: Default::default(),
            script: None,
            component: false,
            master: None,
            overrides: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", deny_unknown_fields)]
pub struct Document {
    #[serde(getter = "Document::file_version")]
    pub version: u32,
    pub id: String,
    pub name: String,
    pub revision: u64,
    #[serde(default = "pages::initial")]
    pub pages: Vec<Page>,
    #[serde(default)]
    pub slides: Vec<String>,
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub design: DesignSystem,
    #[serde(default)]
    pub fonts: Vec<DocumentFont>,
    pub roots: Vec<String>,
    pub nodes: BTreeMap<String, Node>,
    #[serde(default)]
    pub assets: BTreeMap<String, Asset>,
}

impl Node {
    pub fn needs_v2(&self) -> bool {
        fn custom(patch: &Patch) -> bool {
            patch.get("layout").and_then(|v| v.get("tracks")).is_some_and(|v| !v.is_null())
        }
        let state = |(key, value): (&String, &Value)| {
            key.starts_with(IN) && value.as_object().is_some_and(custom)
        };
        self.layout.tracks.is_some()
            || self.design.prototype.iter().any(state)
            || self.overrides.values().any(|patch| {
                custom(patch) || patch.get("design")
                    .and_then(|d| d.get("prototype"))
                    .and_then(Value::as_object)
                    .is_some_and(|prototype| prototype.iter().any(state))
            })
            || self.design.replacements.values().any(|r| r.nodes.values().any(Node::needs_v2))
    }
}

impl Document {
    /// A subset or a clipboard selection can need a different format than its source.
    pub fn file_version(&self) -> u32 {
        if self.nodes.values().any(Node::needs_v2) { 2 } else { 1 }
    }
}

impl Serialize for Document {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Document::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let doc = Document::deserialize(deserializer)?;
        if doc.version == 1 && doc.file_version() == 2 {
            return Err(serde::de::Error::custom("custom grid columns require Ink format v2"));
        }
        Ok(doc)
    }
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: 1,
            id: fresh_id(),
            name: "Untitled".into(),
            revision: 0,
            pages: pages::initial(),
            slides: Vec::new(),
            comments: Vec::new(),
            design: DesignSystem::default(),
            fonts: Vec::new(),
            roots: vec![],
            nodes: BTreeMap::new(),
            assets: BTreeMap::new(),
        }
    }
}
