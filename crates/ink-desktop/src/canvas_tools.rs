//! Canvas actions beyond dragging: moving through the hierarchy, flips and turns, scaling, held
//! zooms, wrapping and auto layout.

use ink_model::{
    Align, Camera, Command, Direction, Kind, Layout, MAX_TRACKS, Node, Patch, Point, Rect, Sizing,
};
use rune::{ClipboardContent, El, Icon, Mods, TextEdit, Tx, col, el, row, text, text_input};
use serde_json::json;

use crate::{
    canvas,
    design::tokens::{self, Subject},
    edit::{self, in_flow, is_flowed, oriented, outermost, whole},
    geometry::{MAX_ZOOM, Transform, center, contains, corners, intersects, point, union},
    prototype::posing,
    settings::{self, t},
    state::{Ink, Shown, is_virtual, new_id, patch},
    theme::{ink, kit},
    widgets::{CONTROL, choices, control_inset, is_tight, mini, pair, word_pair},
};

/// A zoom that lasts while its key is held.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lens {
    #[default]
    Off,
    /// The next drag picks a region to zoom into.
    Zoom,
    /// Everything is in view. Holds the camera to go back to.
    Overview(Camera),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PolygonTool {
    #[default]
    Regular,
    Triangle,
    Star,
    Line,
}

pub struct State {
    pub polygon: PolygonTool,
    pub line_descends: bool,
    pub shape_preview: Option<usize>,
    pub last_shape: usize,
    pub(crate) shape_morph: Option<Box<crate::settings::toolbar::Morph>>,
    pub pictures: Option<rune::ImageCache>,
    pub lens: Lens,
    /// Handles scale layers with everything in them instead of resizing their boxes.
    pub scaling: bool,
    /// Where the pointer last was on the canvas, in document coordinates.
    pub pointer: Option<Point>,
    /// The point that stays put when scaling by an amount, as shares of the selection's size.
    pivot: [f32; 2],
    typing: Option<Typing>,
    /// Whether the inspector shows the scaling controls.
    scale_open: bool,
    /// Whether the inspector was made to show or hide the size limits, and for which layers.
    limits: Option<(Vec<String>, bool)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            polygon: PolygonTool::Regular,
            line_descends: true,
            shape_preview: None,
            last_shape: 0,
            shape_morph: None,
            pictures: None,
            lens: Lens::Off,
            scaling: false,
            pointer: None,
            pivot: [0.5, 0.5],
            typing: None,
            scale_open: false,
            limits: None,
        }
    }
}

impl State {
    /// The pointer for other participants, in whole units so that they aren't told of every twitch.
    pub fn cursor(&self) -> Option<Point> {
        self.pointer.map(|at| point(at.x.round(), at.y.round()))
    }
}

/// Forgets what belongs to the document or page being left.
pub fn reset(s: &mut Ink) {
    s.ext.canvas_tools = State {
        pivot: s.ext.canvas_tools.pivot,
        ..State::default()
    };
}

/// The selection without locked layers or layers inside other selected ones.
pub fn movable(s: &Ink) -> Vec<String> {
    let shown = s.shown();
    let mut ids = outermost(shown, &s.selection);
    ids.retain(|id| !shown.is_locked(id));
    ids
}

fn pickable(shown: &Shown, id: &str) -> bool {
    shown
        .item(id)
        .is_some_and(|item| item.visible && !item.locked)
}

/// Selects layers and brings them into view if none of them are.
fn visit(s: &mut Ink, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    s.select(ids);
    let Some(area) = s.bounds(&s.selection) else {
        return;
    };
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let [a, b] = [[left, top], [width - right, height - bottom]].map(|at| s.view.to_world(at));
    let seen = Rect {
        x: a.x,
        y: a.y,
        width: b.x - a.x,
        height: b.y - a.y,
    };
    if !intersects(area, seen) {
        let (from, to) = (center(seen), center(area));
        let camera = s.view.camera;
        s.set_camera(Camera {
            x: camera.x + to.x - from.x,
            y: camera.y + to.y - from.y,
            ..camera
        });
    }
}

// Moving through the hierarchy

/// Selects the front layer inside each selected container. False when there is none.
pub fn enter_children(s: &mut Ink) -> bool {
    let shown = s.shown();
    let inside: Vec<String> = s
        .selection
        .iter()
        .filter_map(|id| {
            let children = &shown.node(id)?.children;
            children.iter().rev().find(|id| pickable(shown, id))
        })
        .cloned()
        .collect();
    let found = !inside.is_empty();
    visit(s, inside);
    found
}

/// Selects what contains the selection. Layers on the canvas itself stay selected.
pub fn select_parents(s: &mut Ink) {
    let mut ids: Vec<String> = vec![];
    for id in &s.selection {
        let above = s.shown().parent(id).unwrap_or(id);
        if !ids.iter().any(|id| id == above) {
            ids.push(above.to_owned());
        }
    }
    visit(s, ids);
}

pub fn next_sibling(s: &mut Ink) {
    step(s, true);
}

pub fn previous_sibling(s: &mut Ink) {
    step(s, false);
}

/// Steps through the layers beside the selected one in the order the layer list shows them.
fn step(s: &mut Ink, down: bool) {
    let shown = s.shown();
    let current = if down {
        s.selection.last()
    } else {
        s.selection.first()
    };
    let siblings = match current {
        Some(id) => shown.siblings(id),
        None => &shown.document.roots,
    };
    // The list shows the front layer, which comes last here, at the top.
    let order: Vec<&String> = siblings
        .iter()
        .rev()
        .filter(|id| Some(*id) == current || pickable(shown, id))
        .collect();
    let count = order.len();
    if count == 0 {
        return;
    }
    let next = match order.iter().position(|id| Some(*id) == current) {
        Some(at) if down => (at + 1) % count,
        Some(at) => (at + count - 1) % count,
        None if down => 0,
        None => count - 1,
    };
    let id = order[next].clone();
    visit(s, vec![id]);
}

// Flips and turns

pub fn flip_horizontal(s: &mut Ink) {
    flip(s, 0);
}

pub fn flip_vertical(s: &mut Ink) {
    flip(s, 1);
}

/// Mirrors the selection about its own middle, as seen on the canvas.
fn flip(s: &mut Ink, axis: usize) {
    let ids = movable(s);
    let Some(area) = s.bounds(&ids) else { return };
    let middle = center(area);
    // Mirroring a box from the origin to twice the middle mirrors about the middle.
    let around = Rect {
        x: 0.,
        y: 0.,
        width: middle.x * 2.,
        height: middle.y * 2.,
    };
    let mirror = Transform::mirror(around, [axis == 0, axis == 1]);
    let shown = s.shown();
    let commands = ids
        .iter()
        .filter_map(|id| {
            let node = shown.node(id)?;
            let to = shown
                .world(id)
                .then(mirror)
                .then(shown.parent_world(id).inverse());
            // Flipping either way round gives the same picture. Take the one that turns less.
            let away = |flips: [bool; 2]| {
                let by = (to.orientation(flips).0 - node.rotation).rem_euclid(360.);
                by.min(360. - by)
            };
            let own = [node.flip_x, node.flip_y];
            let along = |axis: usize| {
                let mut flips = own;
                flips[axis] = !flips[axis];
                flips
            };
            let (straight, across) = (along(axis), along(1 - axis));
            let flips = if away(across) + 0.01 < away(straight) {
                across
            } else {
                straight
            };
            let mut fields = oriented(shown, id, to, flips)?;
            if is_flowed(shown, id) {
                fields.remove("x");
                fields.remove("y");
            }
            Some(s.set(id, fields))
        })
        .flatten()
        .collect();
    let label = if axis == 0 {
        "Flip horizontally"
    } else {
        "Flip vertically"
    };
    s.apply(label, commands);
}

pub fn turn_right(s: &mut Ink) {
    turn(s, 90.);
}

pub fn turn_left(s: &mut Ink) {
    turn(s, -90.);
}

fn turn(s: &mut Ink, by: f32) {
    let ids = movable(s);
    let Some(area) = s.bounds(&ids) else { return };
    let parts = canvas::parts(s.shown(), &ids);
    let commands = canvas::rotate(s, center(area), by, &parts);
    s.apply("Rotate", commands);
}

// Scaling

pub fn toggle_scale(s: &mut Ink) {
    let on = !s.ext.canvas_tools.scaling;
    canvas::set_tool(s, crate::state::Tool::Select);
    s.ext.canvas_tools.scaling = on;
}

/// Commands that scale layers and everything in them, keeping one point on the canvas still.
pub fn scaled(s: &Ink, ids: &[String], factor: f32, pivot: Point) -> Vec<Command> {
    let shown = s.committed();
    let (posed, layers): (Vec<_>, Vec<_>) = ids
        .iter()
        .map(|id| (id.clone(), shown.parent_world(id).inverse().apply(pivot)))
        .partition(|(id, _)| posing::covers(s, id));
    let mut commands = shown.document.scale(&layers, factor).unwrap_or_default();
    commands.extend(posing::scaled(s, &posed, factor));
    commands
}

/// Scales what was selected when the amount was typed.
fn scale_by(s: &mut Ink, base: u64, ids: &[String], percent: f32) {
    let factor = percent / 100.;
    if factor <= 0. || factor == 1. {
        return;
    }
    let shown = s.shown();
    let mut ids = outermost(shown, ids);
    ids.retain(|id| !shown.is_locked(id));
    let [x, y] = s.ext.canvas_tools.pivot;
    let pivot = match ids.as_slice() {
        [id] => shown.local(id).map(|local| {
            shown
                .world(id)
                .apply(point(local.width * x, local.height * y))
        }),
        ids => s
            .bounds(ids)
            .map(|area| point(area.x + area.width * x, area.y + area.height * y)),
    };
    if let Some(pivot) = pivot {
        let commands = scaled(s, &ids, factor, pivot);
        s.apply_from(base, "Scale", commands);
    }
}

// Held zooms

/// Starts a zoom that lasts while its key is held.
pub fn hold(s: &mut Ink, overview: bool) {
    if s.ext.canvas_tools.lens != Lens::Off {
        return;
    }
    if !overview {
        s.ext.canvas_tools.lens = Lens::Zoom;
        return;
    }
    let camera = s.view.camera;
    let roots = s.shown().document.roots.clone();
    let Some(area) = s.bounds(&roots) else { return };
    let whole = s.view.fit(area, s.insets(), camera.zoom);
    s.ext.canvas_tools.lens = Lens::Overview(camera);
    s.set_camera(whole);
}

/// Ends a held zoom. False when there was none.
pub fn release(s: &mut Ink) -> bool {
    match std::mem::take(&mut s.ext.canvas_tools.lens) {
        Lens::Off => return false,
        Lens::Zoom => {}
        Lens::Overview(camera) => s.set_camera(camera),
    }
    true
}

/// Leaves the overview for the point that was pressed, at the zoom from before.
pub fn land(s: &mut Ink, at: Point) {
    if let Lens::Overview(camera) = std::mem::take(&mut s.ext.canvas_tools.lens) {
        s.set_camera(Camera {
            x: at.x,
            y: at.y,
            ..camera
        });
    }
}

/// Fills the canvas with a dragged region. A plain click zooms one step at the pointer.
pub fn zoom_into(s: &mut Ink, area: Rect, at: [f32; 2], mods: Mods) {
    let zoom = s.view.camera.zoom;
    let camera = if area.width.max(area.height) * zoom > 6. {
        s.view.fit(area, s.insets(), MAX_ZOOM)
    } else {
        s.view.zoom_at(at, zoom * if mods.alt { 0.5 } else { 2. })
    };
    s.set_camera(camera);
}

// Preferences

fn announce(s: &mut Ink, on: bool, yes: &str, no: &str) {
    s.say(t(if on { yes } else { no }), "");
}

pub fn toggle_pixel_snap(s: &mut Ink) {
    settings::change(|p| p.snap_pixels = !p.snap_pixels);
    let on = settings::prefs().snap_pixels;
    announce(s, on, "Snapping to pixels", "Not snapping to pixels");
}

pub fn toggle_layer_snap(s: &mut Ink) {
    settings::change(|p| p.snap_layers = !p.snap_layers);
    let on = settings::prefs().snap_layers;
    announce(s, on, "Snapping to layers", "Not snapping to layers");
}

pub fn toggle_pixel_grid(s: &mut Ink) {
    settings::change(|p| p.pixel_grid = !p.pixel_grid);
    let on = settings::prefs().pixel_grid;
    announce(s, on, "Pixel grid shows from 800%", "Pixel grid is hidden");
}

// Clipboard

pub fn paste_to_replace(tx: &mut Tx) {
    tx.read_clipboard(|s: &mut Ink, content: &ClipboardContent, tx: &mut Tx| {
        edit::replace(s, content, tx)
    });
}

// Frames and auto layout

fn frame() -> Node {
    Node {
        id: new_id("frame"),
        name: "Frame".into(),
        kind: Kind::Frame,
        ..Node::default()
    }
}

pub fn wrap_in_frame(s: &mut Ink) {
    let Some(ids) = edit::structural(s) else {
        return;
    };
    let ids = edit::in_paint_order(s.shown(), ids);
    edit::wrap(s, "Wrap in frame", ids, frame());
}

pub fn has_auto_layout(s: &Ink) -> bool {
    let shown = s.shown();
    s.single()
        .filter(|id| !is_virtual(id) && !shown.is_instance(id))
        .and_then(|id| shown.node(id))
        .is_some_and(|node| {
            matches!(node.kind, Kind::Frame | Kind::Group)
                && node.layout.direction != Direction::Free
        })
}

/// Turns auto layout on or off for one frame. Anything else is wrapped in a new frame that has it.
pub fn toggle_auto_layout(s: &mut Ink) {
    let Some(ids) = edit::structural(s) else {
        return;
    };
    let shown = s.shown();
    if let [id] = ids.as_slice()
        && !shown.is_instance(id)
        && let Some(node) = shown.node(id)
        && matches!(node.kind, Kind::Frame | Kind::Group)
        && !node.is_boolean()
    {
        let (label, commands) = if node.layout.direction == Direction::Free {
            ("Add auto layout", start_flow(s, node))
        } else {
            ("Remove auto layout", end_flow(s, node))
        };
        s.apply(label, commands);
        return;
    }
    let boxes = ids
        .iter()
        .filter_map(|id| Some((id.clone(), shown.item(id)?.bounds)))
        .collect();
    let (layout, order) = arrangement(boxes);
    let node = Node {
        layout,
        width_mode: Sizing::Fit,
        height_mode: Sizing::Fit,
        ..frame()
    };
    edit::wrap(s, "Add auto layout", order, node);
}

/// The row or column that layers already look like, and their order in it.
fn arrangement(mut boxes: Vec<(String, Rect)>) -> (Layout, Vec<String>) {
    let span = |r: &Rect, axis: usize| match axis {
        0 => (r.x, r.x + r.width),
        _ => (r.y, r.y + r.height),
    };
    let gaps = |boxes: &mut Vec<(String, Rect)>, axis: usize| -> Vec<f32> {
        boxes.sort_by(|(_, a), (_, b)| span(a, axis).0.total_cmp(&span(b, axis).0));
        boxes
            .windows(2)
            .map(|pair| span(&pair[1].1, axis).0 - span(&pair[0].1, axis).1)
            .collect()
    };
    let overlap = |gaps: Vec<f32>| -> f32 { gaps.into_iter().map(|gap| (-gap).max(0.)).sum() };
    let across = overlap(gaps(&mut boxes, 0));
    let down = overlap(gaps(&mut boxes, 1));
    let extent = union(boxes.iter().map(|(_, r)| *r)).unwrap_or_default();
    let axis = usize::from(down < across || (down == across && extent.height > extent.width));

    let mut gaps = gaps(&mut boxes, axis);
    gaps.sort_by(f32::total_cmp);
    let gap = gaps
        .get(gaps.len() / 2)
        .map_or(8., |gap| whole(gap.max(0.)));
    let uneven = |share: f32| {
        let at = boxes.iter().map(|(_, r)| {
            let (from, to) = span(r, 1 - axis);
            from + (to - from) * share
        });
        let [low, high] = at.fold([f32::MAX, f32::MIN], |[low, high], at| {
            [low.min(at), high.max(at)]
        });
        high - low
    };
    let align = [(Align::Start, 0.), (Align::Center, 0.5), (Align::End, 1.)]
        .into_iter()
        .min_by(|a, b| uneven(a.1).total_cmp(&uneven(b.1)))
        .map_or(Align::Start, |(align, _)| align);
    let layout = Layout {
        direction: if axis == 0 {
            Direction::Row
        } else {
            Direction::Column
        },
        gap,
        align,
        ..Layout::default()
    };
    (layout, boxes.into_iter().map(|(id, _)| id).collect())
}

fn start_flow(s: &Ink, node: &Node) -> Vec<Command> {
    let shown = s.shown();
    let flowing = |id: &String| {
        shown
            .node(id)
            .is_some_and(|n| n.visible && !n.flow.absolute)
    };
    let boxes: Vec<(String, Rect)> = node
        .children
        .iter()
        .filter(|id| flowing(id))
        .filter_map(|id| Some((id.clone(), shown.local(id)?)))
        .collect();
    let filled = union(boxes.iter().map(|(_, r)| *r));
    let (mut layout, order) = arrangement(boxes);
    if let (Some(filled), Some(own)) = (filled, shown.local(&node.id)) {
        layout.padding = [
            filled.y,
            own.width - filled.x - filled.width,
            own.height - filled.y - filled.height,
            filled.x,
        ]
        .map(|side| whole(side.max(0.)));
    }
    let mut commands = s.set(&node.id, patch([("layout", json!(layout))]));
    // Hidden and absolute layers keep their depth. The rest take turns in the places left.
    let mut order = order.into_iter();
    let sorted: Vec<String> = node
        .children
        .iter()
        .filter_map(|id| {
            if flowing(id) {
                order.next()
            } else {
                Some(id.clone())
            }
        })
        .collect();
    if sorted != node.children {
        let places = sorted.into_iter().enumerate();
        commands.extend(places.map(|(index, id)| Command::Reorder { id, index }));
    }
    commands
}

/// Turns a row or column into a free frame with everything left where it is.
fn end_flow(s: &Ink, node: &Node) -> Vec<Command> {
    let shown = s.shown();
    let fixed = |node: &Node, modes: &[Sizing]| {
        let mut fields = patch([]);
        let Some(local) = shown.local(&node.id) else {
            return fields;
        };
        if modes.contains(&node.width_mode) {
            fields.insert("width".into(), json!(local.width));
            fields.insert("width_mode".into(), json!(Sizing::Fixed));
        }
        if modes.contains(&node.height_mode) {
            fields.insert("height".into(), json!(local.height));
            fields.insert("height_mode".into(), json!(Sizing::Fixed));
        }
        fields
    };
    let mut fields = fixed(node, &[Sizing::Fit]);
    let layout = Layout {
        direction: Direction::Free,
        tracks: None,
        ..node.layout.clone()
    };
    fields.insert("layout".into(), json!(layout));
    let mut commands = s.set(&node.id, fields);
    for id in &node.children {
        let (Some(child), Some(local)) = (shown.node(id), shown.local(id)) else {
            continue;
        };
        if child.flow.absolute {
            continue;
        }
        let mut fields = fixed(child, &[Sizing::Fill]);
        fields.insert("x".into(), json!(local.x));
        fields.insert("y".into(), json!(local.y));
        commands.extend(s.set(id, fields));
    }
    commands
}

/// Lets layers in a row or column sit anywhere in it, or puts them back in line.
pub fn toggle_absolute(s: &mut Ink) {
    let shown = s.shown();
    let ids: Vec<&String> = s
        .selection
        .iter()
        .filter(|id| in_flow(shown, id) && !shown.is_locked(id))
        .collect();
    let on = !ids.iter().all(|id| !is_flowed(shown, id));
    let commands = ids
        .iter()
        .flat_map(|id| {
            let mut fields = patch([("flow", json!({ "absolute": on }))]);
            if let Some(local) = shown.local(id).filter(|_| on) {
                fields.insert("x".into(), json!(local.x));
                fields.insert("y".into(), json!(local.y));
            }
            s.set(id, fields)
        })
        .collect();
    let label = if on {
        "Position freely"
    } else {
        "Position in layout"
    };
    s.apply(label, commands);
}

fn set_include_stroke(s: &mut Ink, on: bool) {
    let fields = || patch([("flow", json!({ "include_stroke": on }))]);
    let commands = s
        .selection
        .iter()
        .flat_map(|id| {
            // An instance takes this from its component, so changing it there is an override.
            let master = s
                .shown()
                .document
                .nodes
                .get(id)
                .and_then(|node| node.master.clone());
            match master {
                Some(target) => vec![Command::Override {
                    id: id.clone(),
                    target,
                    patch: fields(),
                }],
                None => s.set(id, fields()),
            }
        })
        .collect();
    s.apply("Change layout", commands);
}

// Inspector

macro_rules! glyphs {
    ($($name:ident $d:literal)*) => {$(
        static $name: Icon = Icon {
            name: concat!("ink-canvas-", stringify!($name)),
            view: 24.0,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#
            ),
        };
    )*};
}

glyphs! {
    SCALE "M4 13V20H11ZM13 4H20V11M20 4L11 13"

}

/// The same value for the whole selection, if it has one.
fn shared<T: PartialEq>(s: &Ink, read: impl Fn(&Node) -> T) -> Option<T> {
    let shown = s.shown();
    let mut values = s.selection.iter().filter_map(|id| shown.node(id)).map(read);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

pub fn place_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    use crate::design::{item, menu, small};
    let label = t("More placement options");
    let scaling = s.ext.canvas_tools.scaling;
    let open = scaling || s.ext.canvas_tools.scale_open;
    let limits = shows_limits(s);
    menu(
        s,
        layer,
        "place-menu".into(),
        label,
        small(&crate::icons::MORE, label),
        |menu| {
            menu.item(
                item(t("Size limits"), move |s, _| {
                    s.ext.canvas_tools.limits = Some((s.selection.clone(), !limits));
                })
                .checked(limits),
            )
            .item(
                item(t("Scale"), move |s, _| {
                    if scaling {
                        toggle_scale(s);
                    }
                    s.ext.canvas_tools.scale_open = !open;
                })
                .checked(open),
            )
            .separator()
            .item(item(t("Rotate 90° left"), |s, _| turn_left(s)))
            .item(item(t("Rotate 90° right"), |s, _| turn_right(s)))
            .item(item(t("Flip horizontally"), |s, _| flip_horizontal(s)))
            .item(item(t("Flip vertically"), |s, _| flip_vertical(s)))
        },
    )
}

pub fn scale(s: &Ink) -> Option<El> {
    let scaling = s.ext.canvas_tools.scaling;
    if !scaling && !s.ext.canvas_tools.scale_open {
        return None;
    }
    let handles = choices(
        "scale-handles",
        &[(&SCALE, "Scale with the handles")],
        scaling.then_some(0),
        |s, _| {
            // Turning this off here leaves the controls it is one of open.
            s.ext.canvas_tools.scale_open = true;
            toggle_scale(s);
        },
    );
    let controls = row()
        .key("scale-controls")
        .gap(8.)
        .items_center()
        .child(pivots(s))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(8.)
                .child(amount(s, Amount::Scale, "%", t("Scale by a percentage")))
                .child(handles),
        );
    Some(controls)
}

/// Nine points of the selection, one of which stays put when it is scaled by an amount.
fn pivots(s: &Ink) -> El {
    let k = &*kit();
    let mut grid = col()
        .key("pivot")
        .size(76., 76.)
        .padding(4.)
        .radius(k.radius.sm)
        .fill(ink().field)
        .role("radiogroup")
        .label(t("Scale from"));
    for y in [0., 0.5, 1.] {
        let mut line = row().grow(1.);
        for x in [0., 0.5, 1.] {
            let on = s.ext.canvas_tools.pivot == [x, y];
            let (size, color) = if on {
                (
                    8.,
                    if ink().wet.is_some() {
                        ink().on_row
                    } else {
                        ink().selection
                    },
                )
            } else {
                (4., k.c.icon_muted)
            };
            let button = k
                .interactive(
                    row()
                        .key(format!("pivot/{x}/{y}"))
                        .grow(1.)
                        .h_full()
                        .center()
                        .radius(k.radius.xs)
                        .role("radio")
                        .checked(on)
                        .label(t(pivot_name([x, y]))),
                )
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink| s.ext.canvas_tools.pivot = [x, y])
                .child(crate::widgets::dot(color, size));
            let button = if ink().wet.is_some() {
                let base = if on { ink().row } else { ink().field };
                crate::wet::wet(
                    format!("pivot/{x}/{y}"),
                    crate::wet::From::Foot,
                    base,
                    color,
                    button.fill(base),
                )
            } else {
                button
            };
            line = line.child(button);
        }
        grid = grid.child(line);
    }
    grid
}

fn pivot_name([x, y]: [f32; 2]) -> &'static str {
    const NAMES: [&str; 9] = [
        "Top left",
        "Top",
        "Top right",
        "Left",
        "Center",
        "Right",
        "Bottom left",
        "Bottom",
        "Bottom right",
    ];
    NAMES[(y * 2.) as usize * 3 + (x * 2.) as usize]
}

/// Whether the inspector shows the size limits. They are there as soon as a layer has one, and
/// hiding them lasts until something else is selected.
fn shows_limits(s: &Ink) -> bool {
    match &s.ext.canvas_tools.limits {
        Some((ids, open)) if *open || *ids == s.selection => *open,
        _ => {
            let shown = s.shown();
            let mut nodes = s.selection.iter().filter_map(|id| shown.node(id));
            nodes.any(|node| node.flow.is_limited(0) || node.flow.is_limited(1))
        }
    }
}

/// The smallest and largest size of the selection, while they show.
pub fn limits(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    if !shows_limits(s) {
        return vec![];
    }
    let mut field = |amount, label, help| linked_amount(s, layer, amount, label, help);
    vec![
        word_pair(
            field(Amount::MinWidth, "Min W", "Smallest width"),
            field(Amount::MaxWidth, "Max W", "Largest width"),
        ),
        word_pair(
            field(Amount::MinHeight, "Min H", "Smallest height"),
            field(Amount::MaxHeight, "Max H", "Largest height"),
        ),
    ]
}

/// The space between wrapped lines or grid rows.
pub fn line_gap(s: &Ink, layer: &mut Vec<El>, label: &'static str) -> El {
    let help = "Space between lines. Leave it empty to use the gap.";
    linked_amount(s, layer, Amount::LineGap, label, help)
}

/// How many columns a grid has.
pub fn columns(s: &Ink, layer: &mut Vec<El>, auto: bool) -> El {
    if !auto {
        return amount(s, Amount::Columns, t("Count"), t("Number of equal columns"));
    }
    let count = amount(s, Amount::Columns, t("Max"), t("Maximum number of columns"));
    let least = linked_amount(
        s,
        layer,
        Amount::MinColumn,
        "At least",
        "Smallest column width. The grid uses as many columns as fit.",
    );
    word_pair(count, least)
}

/// Position in a parent and fallback sizes when fitting or filling.
pub fn placement(s: &Ink) -> Vec<El> {
    let shown = s.shown();
    let mut body = vec![];
    if !s.selection.is_empty() && s.selection.iter().all(|id| in_flow(shown, id)) {
        let on = shared(s, |n| n.flow.absolute).unwrap_or(false);
        body.push(toggle(t("Position freely"), on, toggle_absolute));
    }
    if !s.selection.is_empty() && s.selection.iter().all(|id| edit::is_in_grid(shown, id)) {
        body.push(
            text(t("Cells covered"))
                .font(kit().ty.small)
                .color(kit().c.text_muted),
        );
        body.push(word_pair(
            amount(
                s,
                Amount::ColumnSpan,
                t("Columns"),
                t("Columns this layer covers"),
            ),
            amount(s, Amount::RowSpan, t("Rows"), t("Rows this layer covers")),
        ));
    }
    let adapts =
        |read: fn(&Node) -> Sizing| shared(s, read).is_some_and(|mode| mode != Sizing::Fixed);
    let wide = adapts(|n| n.width_mode).then(|| {
        amount(
            s,
            Amount::Width,
            "W",
            t("Width when there is nothing to fit or fill"),
        )
    });
    let tall = adapts(|n| n.height_mode).then(|| {
        amount(
            s,
            Amount::Height,
            "H",
            t("Height when there is nothing to fit or fill"),
        )
    });
    if wide.is_some() || tall.is_some() {
        body.push(
            text(t("Size when empty"))
                .font(kit().ty.small)
                .color(kit().c.text_muted),
        );
        body.push(pair(wide.unwrap_or_else(el), tall.unwrap_or_else(el)));
    }
    body
}

pub fn flow(s: &Ink) -> (Vec<El>, Vec<El>) {
    let shown = s.shown();
    let mut body = vec![];
    let lays_out = shared(s, |n| {
        matches!(n.kind, Kind::Frame | Kind::Group) && n.layout.direction != Direction::Free
    });
    if lays_out == Some(true) {
        let on = shared(s, |n| n.flow.include_stroke).unwrap_or(false);
        body.push(toggle(t("Make room for strokes"), on, move |s| {
            set_include_stroke(s, !on)
        }));
    }
    let single = s
        .single()
        .filter(|id| !is_virtual(id) && !shown.is_instance(id))
        .and_then(|id| shown.node(id))
        .is_some_and(|n| matches!(n.kind, Kind::Frame | Kind::Group));
    let trailing = if single {
        vec![mini(
            "auto-layout".into(),
            &crate::icons::LAYOUT_ROW,
            "Add or remove auto layout",
            |s, _| toggle_auto_layout(s),
        )]
    } else {
        vec![]
    };
    (trailing, body)
}

pub fn toggle(label: &str, on: bool, press: impl Fn(&mut Ink) + 'static) -> El {
    let toggle = rune_kit::Checkbox::new(on)
        .label(label)
        .on_toggle(move |s: &mut Ink| press(s))
        .build(&kit());
    row().h(24.).items_center().child(toggle)
}

// Amounts typed in the inspector

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Amount {
    Scale,
    Width,
    Height,
    MinWidth,
    MaxWidth,
    MinHeight,
    MaxHeight,
    LineGap,
    Columns,
    MinColumn,
    ColumnSpan,
    RowSpan,
}

/// An amount being typed, with the layers and revision it was started for.
struct Typing {
    amount: Amount,
    edit: TextEdit,
    /// What the field showed before.
    was: String,
    ids: Vec<String>,
    base: u64,
}

impl Amount {
    fn key(self) -> &'static str {
        match self {
            Self::Scale => "amount/scale",
            Self::Width => "amount/width",
            Self::Height => "amount/height",
            _ => self.path(),
        }
    }

    /// The property it edits. Scaling edits many.
    fn path(self) -> &'static str {
        match self {
            Self::Scale => "",
            Self::Width => "flow.width_fallback",
            Self::Height => "flow.height_fallback",
            Self::MinWidth => "flow.min_width",
            Self::MaxWidth => "flow.max_width",
            Self::MinHeight => "flow.min_height",
            Self::MaxHeight => "flow.max_height",
            Self::LineGap => "layout.line_gap",
            Self::Columns => "layout.columns",
            Self::MinColumn => "layout.min_column",
            Self::ColumnSpan => "flow.column_span",
            Self::RowSpan => "flow.row_span",
        }
    }

    fn read(self, node: &Node) -> Option<f32> {
        let Node { flow, layout, .. } = node;
        match self {
            Self::Scale => None,
            Self::Width => flow.width_fallback,
            Self::Height => flow.height_fallback,
            Self::MinWidth => flow.min_width,
            Self::MaxWidth => flow.max_width,
            Self::MinHeight => flow.min_height,
            Self::MaxHeight => flow.max_height,
            Self::LineGap => layout.line_gap,
            Self::Columns => layout
                .columns
                .or_else(|| layout.min_column.is_none().then_some(1))
                .map(f32::from),
            Self::MinColumn => layout.min_column,
            Self::ColumnSpan => Some(flow.column_span.into()),
            Self::RowSpan => Some(flow.row_span.into()),
        }
    }

    /// A typed value as the property can hold it.
    fn tidy(self, value: Option<f32>) -> Option<f32> {
        let count = |value: f32| value.round().clamp(1., MAX_TRACKS.into());
        match self {
            Self::Columns => value.map(count),
            Self::ColumnSpan | Self::RowSpan => Some(count(value.unwrap_or(1.))),
            _ => value,
        }
    }

    fn write(self, node: &Node, value: Option<f32>) -> Patch {
        let mut layout = node.layout.clone();
        match self {
            Self::LineGap => layout.line_gap = value,
            Self::Columns => layout.columns = value.map(|value| value as u16),
            Self::MinColumn => layout.min_column = value,
            Self::ColumnSpan | Self::RowSpan => {
                let span = value.map_or(1, |value| value as u16);
                let field = self.path().trim_start_matches("flow.");
                return patch([("flow", json!({ (field): span }))]);
            }
            _ => {
                let field = self.path().trim_start_matches("flow.");
                return patch([("flow", json!({ (field): value }))]);
            }
        }
        patch([("layout", json!(layout))])
    }

    /// The name of the edit in the history.
    fn title(self) -> &'static str {
        match self {
            Self::Width | Self::Height => "Change size when empty",
            Self::MinWidth | Self::MaxWidth | Self::MinHeight | Self::MaxHeight => {
                "Change size limits"
            }
            Self::ColumnSpan | Self::RowSpan => "Change cells covered",
            _ => "Change layout",
        }
    }

    /// What an empty field stands for.
    fn placeholder(self, s: &Ink) -> &'static str {
        match self {
            _ if shared(s, |n| self.read(n)).is_none() => "Mixed",
            Self::LineGap => "Same",
            Self::Columns => "Auto",
            _ => "None",
        }
    }

    fn text(self, s: &Ink) -> String {
        match self {
            Self::Scale => "100".into(),
            _ => shared(s, |n| self.read(n))
                .flatten()
                .map(crate::overlay::number)
                .unwrap_or_default(),
        }
    }
}

fn start_typing(s: &mut Ink, amount: Amount) {
    let was = amount.text(s);
    s.ext.canvas_tools.typing = Some(Typing {
        amount,
        edit: TextEdit::new(was.clone()),
        was,
        ids: s.selection.clone(),
        base: s.revision(),
    });
}

/// Applies what was typed, unless it is unchanged or makes no sense.
fn finish_typing(s: &mut Ink) {
    let Some(Typing {
        amount,
        edit,
        was,
        ids,
        base,
    }) = s.ext.canvas_tools.typing.take()
    else {
        return;
    };
    let text = edit.text.trim();
    let value = settings::number(text);
    if amount == Amount::Scale {
        if let Some(percent) = value {
            scale_by(s, base, &ids, percent);
        }
        return;
    }
    let value = value.filter(|value| *value >= 0.);
    if value.is_none() && !text.is_empty() {
        return;
    }
    // An empty field of layers that differ was left as it was.
    if text.is_empty() && was.is_empty() {
        return;
    }
    let value = amount.tidy(value);
    let commands = ids
        .iter()
        .filter(|id| {
            let node = s.shown().node(id);
            node.is_some_and(|node| amount.read(node) != value)
        })
        .filter_map(|id| Some(s.set(id, amount.write(s.shown().node(id)?, value))))
        .flatten()
        .collect::<Vec<_>>();
    if !commands.is_empty() {
        s.apply_from(base, amount.title(), commands);
    }
}

/// `amount` for a property that can follow a variable.
fn linked_amount(
    s: &Ink,
    layer: &mut Vec<El>,
    value: Amount,
    label: &'static str,
    help: &str,
) -> El {
    let subject = Subject::Property(value.path());
    tokens::control(s, layer, subject, label, |_, link| {
        amount(s, value, t(label), t(help)).child(link)
    })
}

fn amount(s: &Ink, amount: Amount, label: &str, help: &str) -> El {
    let k = &*kit();
    let typing = s
        .ext
        .canvas_tools
        .typing
        .as_ref()
        .filter(|typing| typing.amount == amount);
    let resting = TextEdit::new(amount.text(s));
    let edit = typing.map_or(&resting, |typing| &typing.edit);
    let key = amount.key();
    let narrow = is_tight();
    let font = if narrow {
        k.ty.ui
    } else {
        k.ty.text_small_medium
    };
    let input = text_input(edit, font)
        .key(key)
        .single_line()
        .grow(1.)
        .min_w(0.)
        .pr(6.)
        .color(k.c.text_base)
        .placeholder(t(amount.placeholder(s)), k.c.text_faint)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(help)
        .on_edit(move |s: &mut Ink| {
            let current = &s.ext.canvas_tools.typing;
            if current
                .as_ref()
                .is_none_or(|typing| typing.amount != amount)
            {
                start_typing(s, amount);
            }
            let typing = s.ext.canvas_tools.typing.as_mut();
            &mut typing.expect("typing has just started").edit
        })
        .on_submit(move |s: &mut Ink, tx| {
            finish_typing(s);
            tx.blur();
        })
        .on_focus_change(move |s: &mut Ink, focused, _| {
            if focused {
                start_typing(s, amount);
            } else {
                finish_typing(s);
            }
        })
        .on_input_key(move |s: &mut Ink, e, tx| {
            let cancel = e.key == rune::Key::Escape;
            if cancel {
                s.ext.canvas_tools.typing = None;
                tx.blur();
            }
            cancel
        });
    row()
        .h(CONTROL)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .focus_within_ring(1., 0., k.c.border_focus)
        .help(help)
        .child(
            row()
                .h_full()
                .pl(control_inset())
                .pr(6.)
                .min_w(if narrow { 26. } else { 40. })
                .items_center()
                .child(text(label).font(k.ty.ui).color(k.c.text_muted)),
        )
        .child(input)
}

/// Whether a region holds every corner of a layer's bounds.
pub fn holds(area: Rect, bounds: Rect) -> bool {
    let [a, _, c, _] = corners(bounds);
    contains(area, a) && contains(area, c)
}
