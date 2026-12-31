//! Polygons, arcs, corner radii, icons and sticky notes: their tools, canvas handles and
//! inspector sections.

use ink_model::{ArcShape, Kind, Node, Patch, Polygon, Rect, ShapeStyle};
use rune::Tx;
use serde_json::{Value, json};

use crate::{
    canvas_tools::PolygonTool,
    edit, path,
    settings::{Action, Group, ready},
    state::{Ink, Tool, new_id, patch},
};

mod combined;
pub mod glyphs;
mod handles;
mod icons;
mod notes;
mod sections;
mod smoothing;
mod text_path;

pub use combined::{combine, glyph as boolean_glyph, open as open_booleans};
pub use handles::{Grip, drag, hit, overlay, release};
pub use icons::{dialogs, icons_open, open_icons};
pub use notes::{is_note, write as write_note};
pub use sections::{corners, fill_rule, sections};
pub use text_path::{remove_curve, section as text_path_section};

/// Sides of a polygon drawn with the tool.
const SIDES: u32 = 5;

#[derive(Default)]
pub struct State {
    /// The press this module or `path` is following.
    pub grip: path::Grip,
    pub drying: Option<path::Drying>,
    icons: icons::Picker,
    /// Color of the next note, as an index into `notes::COLORS`.
    note_color: usize,
}

pub const ACTIONS: &[Action] = &[
    Action {
        id: "polygon",
        title: "Polygon",
        group: Group::Tools,
        keys: "Y",
        words: "shape triangle pentagon hexagon sides draw",
        ready: ready::document,
        run: |s, _| crate::canvas::set_tool(s, Tool::Polygon),
    },
    Action {
        id: "note",
        title: "Sticky note",
        group: Group::Tools,
        keys: "N",
        words: "comment memo postit agent harness",
        ready: ready::document,
        run: |s, _| crate::canvas::set_tool(s, Tool::Note),
    },
    Action {
        id: "icons",
        title: "Insert icon…",
        group: Group::Tools,
        keys: "I",
        words: "symbol glyph lucide phosphor material library search",
        ready: ready::document,
        run: |s, tx| open_icons(s, tx),
    },
    Action {
        id: "send-notes",
        title: "Send note to agent",
        group: Group::Agents,
        keys: "",
        words: "sticky handoff agent task",
        ready: notes::ready,
        run: |s, _| notes::send(s, None),
    },
    Action {
        id: "note-done",
        title: "Mark note as done",
        group: Group::Agents,
        keys: "",
        words: "sticky resolve finish close",
        ready: notes::ready,
        run: |s, _| notes::set_status(s, ink_model::NoteStatus::Done),
    },
    Action {
        id: "edit-path",
        title: "Edit anchors",
        group: Group::Edit,
        keys: "~Enter",
        words: "path points vector bezier",
        ready: is_path,
        run: |s, _| {
            if let Some(id) = s.single().map(str::to_owned) {
                path::begin(s, &id);
            }
        },
    },
    Action {
        id: "text-on-path",
        title: "Put text on path",
        group: Group::Arrange,
        keys: "",
        words: "type curve circle arc shape follow bend",
        ready: text_path::ready,
        run: |s, _| text_path::join(s),
    },
    Action {
        id: "path-cut",
        title: "Cut path",
        group: Group::Edit,
        keys: if crate::settings::MAC { "~X ~C" } else { "~C" },
        words: "scissors knife slice split segment",
        ready: is_editing,
        run: |s, _| {
            let on = !path::is_cutting(s);
            path::set_cutting(s, on);
        },
    },
    Action {
        id: "path-join",
        title: "Join endpoints",
        group: Group::Edit,
        keys: "~Ctrl+J",
        words: "path connect close weld",
        ready: |s| {
            is_editing(s)?;
            if path::can_join(s) {
                Ok(())
            } else {
                Err("Select two endpoints of open paths")
            }
        },
        run: |s, _| path::join(s),
    },
    Action {
        id: "path-duplicate",
        title: "Duplicate anchors",
        group: Group::Edit,
        keys: "~Ctrl+D",
        words: "path points copy",
        ready: is_editing,
        run: |s, _| path::duplicate_points(s),
    },
    Action {
        id: "path-straighten",
        title: "Straighten segment",
        group: Group::Edit,
        keys: "",
        words: "path line curve flat",
        ready: is_editing,
        run: |s, _| path::straighten(s),
    },
];

fn is_path(s: &Ink) -> Result<(), &'static str> {
    ready::single(s)?;
    let node = s.single().and_then(|id| s.shown().node(id));
    if node.is_some_and(Node::draws_path) {
        Ok(())
    } else {
        Err("Select a path first")
    }
}

fn is_editing(s: &Ink) -> Result<(), &'static str> {
    if s.editing.is_some() {
        Ok(())
    } else {
        Err("Open a path for editing first")
    }
}

// Inspector values

pub const FIELDS: &[&str] = &[
    "corner_tl",
    "corner_tr",
    "corner_br",
    "corner_bl",
    "sides",
    "arc_start",
    "arc_sweep",
    "arc_inner",
    text_path::FIELDS[0],
    text_path::FIELDS[1],
];

fn corner(key: &str) -> Option<usize> {
    ["corner_tl", "corner_tr", "corner_br", "corner_bl"]
        .iter()
        .position(|corner| *corner == key)
}

pub fn label(key: &str) -> Option<&'static str> {
    match key {
        "sides" => Some("Change sides"),
        "arc_start" | "arc_sweep" | "arc_inner" => Some("Change arc"),
        "text_slide" => Some("Slide text"),
        "text_lift" => Some("Lift text"),
        _ => corner(key).map(|_| "Round corners"),
    }
}

pub fn read(node: &Node, key: &str) -> Option<f32> {
    if text_path::FIELDS.contains(&key) {
        return text_path::read(node, key);
    }
    if let Some(index) = corner(key) {
        return Some(node.shape.corners.unwrap_or([node.radius; 4])[index]);
    }
    let arc = node.shape.arc.unwrap_or_default();
    match key {
        "sides" => Some(node.shape.polygon?.sides as f32),
        "arc_start" => Some(arc.start),
        "arc_sweep" => Some(arc.sweep),
        "arc_inner" => Some(arc.inner * 100.),
        _ => None,
    }
}

pub fn write(node: &Node, key: &str, value: f32) -> Option<Patch> {
    if text_path::FIELDS.contains(&key) {
        return text_path::write(node, key, value);
    }
    let mut shape = node.shape.clone();
    if let Some(index) = corner(key) {
        let mut corners = shape.corners.unwrap_or([node.radius; 4]);
        corners[index] = value.max(0.);
        shape.corners = Some(corners);
        return Some(shape_patch(node, &shape));
    }
    if key == "sides" {
        let range = Polygon::MIN as f32..=Polygon::MAX as f32;
        shape.polygon.as_mut()?.sides = value.round().clamp(*range.start(), *range.end()) as u32;
        return Some(shape_patch(node, &shape));
    }
    if node.kind != Kind::Ellipse {
        return None;
    }
    let mut arc = shape.arc.unwrap_or_default();
    match key {
        "arc_start" => arc.start = turned(value),
        "arc_sweep" => arc.sweep = value.clamp(-360., 360.),
        "arc_inner" => arc.inner = (value / 100.).clamp(0., 1.),
        _ => return None,
    }
    shape.arc = simplest(arc);
    Some(shape_patch(node, &shape))
}

/// One radius for all four corners.
pub fn set_radius(node: &Node, radius: f32) -> Patch {
    let mut fields = patch([("radius", json!(radius.max(0.)))]);
    if node.shape.corners.is_some() {
        let shape = ShapeStyle {
            corners: None,
            ..node.shape.clone()
        };
        fields.extend(shape_patch(node, &shape));
    }
    fields
}

/// The parts of a shape that changed, so edits to the others by someone else don't conflict.
fn shape_patch(node: &Node, shape: &ShapeStyle) -> Patch {
    let (Value::Object(old), Value::Object(mut new)) = (json!(node.shape), json!(shape)) else {
        return Patch::new();
    };
    new.retain(|key, value| old.get(key) != Some(value));
    if new.is_empty() {
        return Patch::new();
    }
    patch([("shape", Value::Object(new))])
}

/// Degrees within half a turn of zero, which is how angles read best.
pub(crate) fn turned(degrees: f32) -> f32 {
    let turned = (degrees + 180.).rem_euclid(360.) - 180.;
    if turned == -180. { 180. } else { turned }
}

/// A whole ellipse needs no arc.
fn simplest(arc: ArcShape) -> Option<ArcShape> {
    (arc.sweep.abs() < 360. || arc.inner > 0.).then_some(arc)
}

/// Changes every selected layer with a function of its current properties.
fn change(s: &mut Ink, label: &str, fields: impl Fn(&Node) -> Option<Patch>) {
    s.finish_drafts();
    let commands = s
        .selection
        .iter()
        .filter_map(|id| {
            let fields = fields(s.committed().node(id)?).filter(|fields| !fields.is_empty())?;
            Some(s.set(id, fields))
        })
        .flatten()
        .collect();
    s.apply(label, commands);
}

// Drawing

pub fn polygon_outline(s: &Ink, width: f32, height: f32) -> Vec<ink_model::Point> {
    let style = s.ext.canvas_tools.polygon;
    if style == PolygonTool::Line {
        let (a, b) = if s.ext.canvas_tools.line_descends {
            (0., height)
        } else {
            (height, 0.)
        };
        return vec![
            crate::geometry::point(0., a),
            crate::geometry::point(width, b),
        ];
    }
    let count = match style {
        PolygonTool::Triangle => 3,
        PolygonTool::Star => 10,
        _ => SIDES,
    };
    let mut points: Vec<_> = (0..count)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / count as f32;
            let radius = if style == PolygonTool::Star && i % 2 == 1 {
                0.42
            } else {
                1.
            };
            crate::geometry::point(angle.sin() * radius, -angle.cos() * radius)
        })
        .collect();
    let extent = points
        .iter()
        .fold([0_f32; 2], |[x, y], p| [x.max(p.x), y.max(p.y)]);
    for p in &mut points {
        p.x = width * (p.x / extent[0] + 1.) / 2.;
        p.y = height * (p.y + 1.) / (1. + extent[1]);
    }
    points
}

fn drawn_shape(s: &Ink, mut area: Rect, clicked: bool) -> Option<Node> {
    let style = s.ext.canvas_tools.polygon;
    if matches!(style, PolygonTool::Line | PolygonTool::Star) {
        let line = style == PolygonTool::Line;
        if line && clicked {
            area.x -= 60.;
            area.width = 120.;
            area.height = 0.;
        }
        let anchors = polygon_outline(s, area.width, area.height)
            .into_iter()
            .map(|mut position| {
                position.x += area.x;
                position.y += area.y;
                ink_model::Anchor {
                    position,
                    ..Default::default()
                }
            })
            .collect();
        let mut node = edit::path_node(ink_model::PathData {
            contours: vec![ink_model::Contour {
                anchors,
                closed: !line,
            }],
        })?;
        node.name = if line { "Line" } else { "Star" }.into();
        if let Some(stroke) = &mut node.stroke {
            stroke.width = 3.;
            stroke.color = "#F2F2F2".into();
        }
        return Some(node);
    }
    let triangle = style == PolygonTool::Triangle;
    let mut node = Node {
        id: new_id("polygon"),
        name: if triangle { "Triangle" } else { "Polygon" }.into(),
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
        fill: edit::solid("#D4D4D8"),
        ..Node::default()
    };
    node.shape.polygon = Some(Polygon {
        sides: if triangle { 3 } else { SIDES },
    });
    Some(node)
}

/// Creates what the polygon and note tools draw. False for any other tool.
pub fn draw(s: &mut Ink, tool: Tool, area: Rect, clicked: bool, tx: &mut Tx) -> bool {
    match tool {
        Tool::Polygon => {
            if let Some(node) = drawn_shape(s, area, clicked) {
                edit::create(s, node, vec![]);
            }
        }
        Tool::Note => notes::create(s, area, clicked, tx),
        _ => return false,
    }
    true
}
