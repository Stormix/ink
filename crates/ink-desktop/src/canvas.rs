//! What the pointer does on the canvas.

pub mod feedback;
pub mod measure;
mod selection;

use selection::{Grip, Handles};

use ink_model::{Camera, Command, Direction, Kind, Node, Point, Rect, Sizing};
use rune::{Cursor, Drag, Phase, PointerButton, PointerEvent, Tx};
use serde_json::json;

use crate::{
    appearance,
    canvas_tools::{self, Lens, PolygonTool},
    edit::{self, frame_at, is_flowed, outermost},
    geometry::{
        Transform, center, contains, corners, from_corners, intersect, overlaps, point, sub,
        tidy_degrees,
    },
    inspector::tidy,
    path, requests,
    settings::{self, navigate},
    shapes, snap,
    state::{HUMAN, Ink, Open, Shown, Tool, Writing, is_virtual, new_id, patch},
};

/// Pointer travel before a press becomes a drag.
const SLOP: f32 = 3.;
pub const LABEL_HEIGHT: f32 = 21.;
/// The least width on screen at which a frame shows its name.
pub const NAMED: f32 = 24.;

#[derive(Default)]
pub enum Gesture {
    #[default]
    Idle,
    Comment,
    Gap {
        handle: tidy::Handle,
        grab: crate::state::Grab,
    },
    Pan(Camera),
    /// Down, but not yet a drag.
    Press {
        hit: Option<String>,
        shift: bool,
        /// Reaches through groups and frames to the layers in them.
        deep: bool,
        base: u64,
    },
    Move {
        ids: Vec<String>,
        copies: Vec<String>,
        area: Rect,
        base: u64,
    },
    Marquee {
        from: Point,
        to: Point,
        keep: Vec<String>,
        deep: bool,
    },
    /// A region to fill the canvas with.
    Zoom {
        from: Point,
        to: Point,
    },
    Resize {
        handle: [f32; 2],
        parts: Vec<Origin>,
        area: Rect,
        base: u64,
    },
    /// Scales layers with everything in them. `grip` is the handle, and `pivot` stays put.
    Scale {
        grip: Point,
        pivot: Point,
        middle: Point,
        ids: Vec<String>,
        area: Rect,
        base: u64,
    },
    Rotate {
        middle: Point,
        from: f32,
        parts: Vec<Origin>,
        base: u64,
    },
    Draw {
        from: Point,
        area: Rect,
    },
}

/// A layer as it was when a transform began.
pub struct Origin {
    id: String,
    local: Rect,
    rotation: f32,
    flips: [bool; 2],
    parent: Transform,
    middle: Point,
}

impl Origin {
    /// Maps directions in the layer's own space to its parent's.
    fn turn(&self) -> Transform {
        let origin = Rect::default();
        Transform::mirror(origin, self.flips).then(Transform::place(origin, self.rotation))
    }
}

#[derive(Default, PartialEq)]
pub struct Hover {
    pub id: Option<String>,
    pub cursor: Cursor,
    pub measuring: bool,
}

pub fn parts(shown: &Shown, ids: &[String]) -> Vec<Origin> {
    outermost(shown, ids)
        .into_iter()
        .filter(|id| !shown.is_locked(id))
        .filter_map(|id| {
            let local = shown.local(&id)?;
            let middle = shown
                .world(&id)
                .apply(point(local.width / 2., local.height / 2.));
            let node = shown.node(&id)?;
            let (rotation, flips) = (node.rotation, [node.flip_x, node.flip_y]);
            Some(Origin {
                flips,
                parent: shown.parent_world(&id),
                local,
                middle,
                rotation,
                id,
            })
        })
        .collect()
}

/// The selection outline in document space, turned with a single layer.
pub fn outline(s: &Ink) -> Option<[Point; 4]> {
    match s.selection.as_slice() {
        [] => None,
        [id] => {
            let local = s.shown().local(id)?;
            let world = s.shown().world(id);
            Some(
                corners(Rect {
                    x: 0.,
                    y: 0.,
                    ..local
                })
                .map(|p| world.apply(p)),
            )
        }
        ids => s.bounds(ids).map(corners),
    }
}

pub fn handles(s: &Ink) -> Option<Handles> {
    if s.tool != Tool::Select
        || s.editing.is_some()
        || s.writing.is_some()
        || appearance::active(s)
        || s.selection.iter().all(|id| s.shown().is_locked(id))
    {
        return None;
    }
    bounds_handles(s)
}

pub(super) fn bounds_handles(s: &Ink) -> Option<Handles> {
    let (axes, area) = if let Some(id) = s.single() {
        let local = s.shown().local(id)?;
        (
            s.shown().world(id),
            Rect {
                x: 0.,
                y: 0.,
                ..local
            },
        )
    } else {
        (Transform::IDENTITY, s.bounds(&s.selection)?)
    };
    Some(Handles::new(s.view, axes, area))
}

fn grip(s: &Ink, at: [f32; 2]) -> Option<Grip> {
    let handles = handles(s)?;
    if crate::theme::ink().wet.is_some() {
        handles.wet_hit(at)
    } else {
        handles.hit(at)
    }
}

fn gap(s: &Ink, at: [f32; 2], mods: rune::Mods) -> Option<(tidy::Handle, Transform)> {
    if mods.shift || mods.cmd {
        return None;
    }
    if s.single().is_some() && grip(s, at).is_some() {
        return None;
    }
    tidy::hit(s, at)
}

/// The layer drawn at a point, whatever contains it.
pub(crate) fn under(s: &Ink, at: [f32; 2]) -> Option<String> {
    let world = s.view.to_world(at);
    let reach = if requests::commenting(s) { 8. } else { 3. };
    let shown = s.shown();
    // Frame titles sit above the artwork they name.
    let titled = shown.document.roots.iter().rev().find(|id| {
        shown
            .node(id)
            .is_some_and(|n| edit::is_open_frame(n) && n.visible)
            && shown.item(id).is_some_and(|item| {
                let [x, y, width, _] = s.view.rect(item.bounds);
                at[0] >= x && at[0] <= x + width && at[1] < y && at[1] > y - LABEL_HEIGHT
            })
    });
    titled
        .cloned()
        .or_else(|| {
            let mut open = shapes::open_booleans(s);
            open.extend(crate::appearance::open_masks(s));
            shown
                .scene
                .hit_open(world, reach / s.view.camera.zoom, &open)
                .map(|item| item.node.id.clone())
        })
        .filter(|id| !shown.is_locked(id))
}

/// Whether a click on something inside a layer selects the layer first.
fn is_unit(shown: &Shown, id: &str) -> bool {
    shown.is_instance(id)
        || shown
            .node(id)
            .is_some_and(|n| n.kind == Kind::Group || shapes::is_note(n))
}

/// What a click on `hit` selects: the group or instance around it, unless the selection is already
/// inside that one.
pub(crate) fn target(s: &Ink, hit: &str) -> String {
    let shown = s.shown();
    let entered: Vec<&str> = s
        .selection
        .iter()
        .flat_map(|id| shown.ancestry(id).skip(1))
        .collect();
    let mut chain: Vec<&str> = shown.ancestry(hit).collect();
    chain.reverse();
    chain
        .iter()
        .find(|id| is_unit(shown, id) && !entered.contains(id))
        .copied()
        .unwrap_or(hit)
        .to_owned()
}

/// Goes one level into the selection, or starts editing its content.
fn enter(s: &mut Ink, hit: &str, tx: &mut Tx) {
    let shown = s.shown();
    if let Some(selected) = s.single().map(str::to_owned)
        && selected != hit
        && shown.ancestry(hit).any(|id| id == selected)
    {
        // A note is there to be written in, so it needs no step in between.
        if shown.node(&selected).is_some_and(shapes::is_note) {
            shapes::write_note(s, tx);
            return;
        }
        let mut chain: Vec<&str> = shown
            .ancestry(hit)
            .take_while(|id| *id != selected)
            .collect();
        chain.reverse();
        let next = chain
            .iter()
            .find(|id| is_unit(shown, id))
            .copied()
            .unwrap_or(hit)
            .to_owned();
        s.select(vec![next]);
        return;
    }
    edit_content(s, hit, tx);
}

pub fn edit_content(s: &mut Ink, id: &str, tx: &mut Tx) {
    let node = s.shown().node(id);
    if node.is_some_and(shapes::is_note) {
        s.select(vec![id.into()]);
        shapes::write_note(s, tx);
        return;
    }
    match node.map(|n| n.kind) {
        Some(Kind::Text) => write(s, id, tx),
        Some(Kind::Path) => path::begin(s, id),
        _ if node.is_some_and(path::can_preview) => {
            if s.single() != Some(id) || !appearance::turn_selected_model(s) {
                path::begin(s, id);
            }
        }
        _ if s.single() == Some(id) => {
            appearance::turn_selected_model(s);
        }
        _ => {}
    }
}

/// Opens a text layer for typing on the canvas.
pub fn write(s: &mut Ink, id: &str, tx: &mut Tx) {
    s.finish_drafts();
    s.select(vec![id.into()]);
    let Some(node) = s.committed().node(id).cloned() else {
        return;
    };
    let mut edit = rune::TextEdit::new(node.text.clone());
    edit.set_return_inserts_newline(true);
    s.writing = Some(Writing {
        id: id.into(),
        edit,
        base: s.revision(),
        node,
    });
    crate::typography::load(s, tx);
    tx.focus("writing", false);
}

/// Preview the draft in the same scene that paints committed text.
pub fn preview_writing(s: &mut Ink) {
    feedback::typed(s);
    if let Some(Writing { id, edit, .. }) = &s.writing {
        let commands = s.set(id, patch([("text", json!(edit.text))]));
        s.preview(commands);
    }
}

/// Commits what was typed. False when it lost to a newer edit.
pub fn finish_writing(s: &mut Ink) -> bool {
    if s.writing.is_some() {
        crate::typography::remember(s);
    }
    let Some(Writing {
        id,
        edit,
        base,
        node: before,
    }) = s.writing.take()
    else {
        return true;
    };
    s.cancel_preview();
    let Some(node) = s.committed().node(&id) else {
        return true;
    };
    // What it says in one state is neither its name nor a reason to delete it.
    let made = is_new_text(s, &id, &before);
    let posed = !made && crate::prototype::posing::covers(s, &id);
    if edit.text.trim().is_empty() && !is_virtual(&id) && !posed {
        // A layer left empty goes away, unless someone else has started using it.
        let untouched = before.text.trim().is_empty() && *node != before;
        return untouched || s.apply_from(base, "Delete empty text", vec![Command::Delete { id }]);
    }
    if edit.text == before.text {
        return true;
    }
    let mut fields = patch([("text", json!(edit.text))]);
    // An unnamed text layer is called what it says, until someone names it.
    let unnamed = before.name == "Text" || before.name == title(&before.text);
    if !is_virtual(&id) && !posed && unnamed && node.name == before.name {
        fields.insert("name".into(), json!(title(&edit.text)));
    }
    let commands = s.set(&id, fields);
    if made {
        return s.commit(base, "Edit text", commands);
    }
    s.apply_from(base, "Edit text", commands)
}

/// Whether a layer was made with the text tool and says nothing yet. Its first text is the same in
/// every state.
fn is_new_text(s: &Ink, id: &str, before: &Node) -> bool {
    let rest = s.resting_node(id);
    let is_blank = rest.is_some_and(|rest| rest.text.is_empty());
    is_blank && before.text.is_empty() && before.name == "Text" && !is_virtual(id)
}

fn title(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    line.chars().take(40).collect()
}

pub fn set_tool(s: &mut Ink, tool: Tool) {
    requests::dismiss_pin(s);
    path::finish(s);
    finish_writing(s);
    if !matches!(tool, Tool::Select | Tool::Pen | Tool::Hand) {
        s.editing = None;
    }
    s.ext.canvas_tools.scaling = false;
    if tool == Tool::Polygon {
        s.ext.canvas_tools.polygon = PolygonTool::Regular;
    }
    s.canvas_ink.wash = None;
    s.tool = tool;
    s.hover = Hover::default();
}

pub fn drag(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    let at = [d.x, d.y];
    let from = [d.start_x, d.start_y];
    let pressed = d.phase == Phase::Down;
    if pressed {
        s.browser.leave();
        navigate::stop(s);
        crate::chat::canvas_pressed(s);
        crate::motion::autokey::hold(s);
    }
    // Moving the view wins over whatever is under the pointer, for as long as the press lasts.
    let ours = !matches!(s.gesture, Gesture::Idle)
        || (pressed && (moves_view(s, tx) || matches!(grip(s, at), Some(Grip::Bracket(_)))));
    if !ours
        && !requests::commenting(s)
        && (crate::prototype::pointer(s, d, tx)
            || appearance::pointer(s, d, tx)
            || (matches!(s.tool, Tool::Select | Tool::Pen | Tool::Pencil)
                && path::pointer(s, d, tx)))
    {
        return;
    }
    match d.phase {
        Phase::Down => {
            tx.blur();
            s.finish_drafts();
            crate::typography::forget(s);
            down(s, at, d.clicks, tx);
        }
        Phase::Move => {
            let before = navigate::Before::of(s);
            moved(s, from, at, tx);
            if matches!(s.gesture, Gesture::Pan(_)) {
                before.moved(s, tx);
            }
        }
        Phase::Up if d.cancelled() => cancel(s),
        Phase::Up => {
            let panned = matches!(s.gesture, Gesture::Pan(_));
            up(s, from, at, tx);
            if panned {
                navigate::fling(s, d.velocity(), tx);
            }
        }
    }
}

fn moves_view(s: &Ink, tx: &Tx) -> bool {
    tx.button() == PointerButton::Middle
        || s.panning
        || s.tool == Tool::Hand
        || !matches!(s.ext.canvas_tools.lens, Lens::Off)
}

/// Puts everything back as it was before the gesture.
pub fn cancel(s: &mut Ink) {
    if let Gesture::Pan(camera) = std::mem::take(&mut s.gesture) {
        s.view.camera = camera;
    }
    crate::prototype::cancel_drag(s);
    path::cancel(s);
    s.canvas_ink.clear_gesture();
    s.guides.clear();
    s.cancel_preview();
}

fn down(s: &mut Ink, at: [f32; 2], clicks: u32, tx: &mut Tx) {
    let world = s.view.to_world(at);
    let base = s.revision();
    if tx.button() == PointerButton::Middle || s.panning || s.tool == Tool::Hand {
        s.gesture = Gesture::Pan(s.view.camera);
        return;
    }
    match s.ext.canvas_tools.lens {
        Lens::Off => {}
        Lens::Zoom => {
            s.gesture = Gesture::Zoom {
                from: world,
                to: world,
            };
            return;
        }
        Lens::Overview(_) => return canvas_tools::land(s, world),
    }
    if tx.button() != PointerButton::Primary {
        return;
    }
    if requests::commenting(s) {
        s.gesture = Gesture::Comment;
        return;
    }
    requests::dismiss_pin(s);
    s.gesture = match s.tool {
        Tool::Pen | Tool::Pencil => Gesture::Idle,
        Tool::Select | Tool::Hand => {
            s.editing = None;
            press(s, at, clicks, tx, base)
        }
        _ => {
            let from = if drawing_line(s) {
                world
            } else {
                snapped(s, world, tx.mods().cmd)
            };
            Gesture::Draw {
                from,
                area: from_corners(from, from),
            }
        }
    };
}

/// Selects what a click at a point would.
pub fn select_at(s: &mut Ink, at: [f32; 2]) {
    if let Some(hit) = under(s, at) {
        let hit = target(s, &hit);
        s.select(vec![hit]);
    }
}

fn press(s: &mut Ink, at: [f32; 2], clicks: u32, tx: &mut Tx, base: u64) -> Gesture {
    let hit_grip = grip(s, at);
    if clicks == 1
        && !matches!(hit_grip, Some(Grip::Bracket(_)))
        && let Some((handle, _)) = gap(s, at, tx.mods())
    {
        return Gesture::Gap {
            handle,
            grab: crate::state::Grab {
                base,
                ids: s.selection.clone(),
                spacing: true,
            },
        };
    }
    match hit_grip.filter(|g| clicks < 2 || matches!(g, Grip::Bracket(_))) {
        Some(Grip::Bracket(handle) | Grip::Resize(handle)) => {
            if let Some(area) = s.bounds(&s.selection) {
                if s.ext.canvas_tools.scaling
                    && let Some([a, b, c, d]) = outline(s)
                {
                    // The outline is a box in some orientation, so its sides span it.
                    let along = |[x, y]: [f32; 2]| {
                        let (x, y) = ((x + 1.) / 2., (y + 1.) / 2.);
                        point(
                            a.x + (b.x - a.x) * x + (d.x - a.x) * y,
                            a.y + (b.y - a.y) * x + (d.y - a.y) * y,
                        )
                    };
                    return Gesture::Scale {
                        grip: along(handle),
                        pivot: along(handle.map(|side| -side)),
                        middle: point((a.x + c.x) / 2., (a.y + c.y) / 2.),
                        ids: canvas_tools::movable(s),
                        area,
                        base,
                    };
                }
                return Gesture::Resize {
                    handle,
                    parts: parts(s.shown(), &s.selection),
                    area,
                    base,
                };
            }
        }
        Some(Grip::Rotate) => {
            if let Some([a, _, c, _]) = outline(s) {
                let middle = point((a.x + c.x) / 2., (a.y + c.y) / 2.);
                let from = angle(middle, s.view.to_world(at));
                if crate::theme::ink().wet.is_some() {
                    let origin = s
                        .single()
                        .and_then(|id| s.shown().node(id))
                        .map_or(0., |node| node.rotation);
                    s.canvas_ink.dial = None;
                    s.canvas_ink.turn(middle, origin, 0.);
                }
                return Gesture::Rotate {
                    middle,
                    from,
                    parts: parts(s.shown(), &s.selection),
                    base,
                };
            }
        }
        None => {}
    }
    let hit = under(s, at);
    let mods = tx.mods();
    if clicks == 2
        && let Some(hit) = &hit
    {
        enter(s, hit, tx);
        return Gesture::Idle;
    }
    let hit = hit.map(|hit| if mods.cmd { hit } else { target(s, &hit) });
    // A press inside the selection keeps it, so all of it can be dragged.
    if let Some(hit) = &hit
        && !mods.shift
        && !mods.cmd
        && !s.selection.contains(hit)
        && !is_backdrop(s, hit, s.view.to_world(at))
    {
        s.select(vec![hit.clone()]);
    }
    Gesture::Press {
        hit,
        shift: mods.shift,
        deep: mods.cmd,
        base,
    }
}

/// Whether a point is inside a frame on the canvas with layers in it. A drag from there selects
/// layers. The frame moves by its title, or once it is selected.
fn is_backdrop(s: &Ink, id: &str, at: Point) -> bool {
    let shown = s.shown();
    shown.parent(id).is_none()
        && !shown.is_instance(id)
        && shown
            .node(id)
            .is_some_and(|n| edit::is_open_frame(n) && !n.children.is_empty())
        && shown.item(id).is_some_and(|item| contains(item.bounds, at))
}

fn angle(middle: Point, at: Point) -> f32 {
    (at.y - middle.y).atan2(at.x - middle.x).to_degrees()
}

fn moved(s: &mut Ink, from: [f32; 2], at: [f32; 2], tx: &mut Tx) {
    let (start, world) = (s.view.to_world(from), s.view.to_world(at));
    let travel = (at[0] - from[0]).hypot(at[1] - from[1]);
    let mods = tx.mods();
    if let Gesture::Press {
        hit,
        shift,
        deep,
        base,
    } = &s.gesture
    {
        let threshold = if crate::theme::ink().wet.is_some() {
            4.
        } else {
            SLOP
        };
        if travel < threshold {
            return;
        }
        let dragged = hit.as_ref().filter(|hit| s.selection.contains(hit));
        s.gesture = match (dragged, s.bounds(&s.selection)) {
            (Some(_), Some(area)) => {
                let ids = outermost(s.shown(), &s.selection);
                let copies = ids.iter().map(|_| new_id("copy")).collect();
                Gesture::Move {
                    ids,
                    copies,
                    area,
                    base: *base,
                }
            }
            _ => {
                let keep = if *shift { s.selection.clone() } else { vec![] };
                Gesture::Marquee {
                    from: start,
                    to: world,
                    keep,
                    deep: *deep,
                }
            }
        };
    }
    // A press on a handle that never travels is not an edit.
    let edits = matches!(
        s.gesture,
        Gesture::Resize { .. }
            | Gesture::Scale { .. }
            | Gesture::Rotate { .. }
            | Gesture::Gap { .. }
    );
    if edits && travel < SLOP && !s.is_previewing() {
        return;
    }
    let mut gesture = std::mem::take(&mut s.gesture);
    match &mut gesture {
        Gesture::Gap { handle, grab } => tidy::drag(s, grab, *handle, sub(world, start)),
        Gesture::Pan(camera) => {
            let zoom = camera.zoom;
            s.set_camera(Camera {
                x: camera.x - (at[0] - from[0]) / zoom,
                y: camera.y - (at[1] - from[1]) / zoom,
                zoom,
            });
        }
        Gesture::Zoom { to, .. } => *to = world,
        Gesture::Marquee {
            from,
            to,
            keep,
            deep,
        } => {
            *to = world;
            let area = from_corners(*from, world);
            let picked = if *deep {
                nested(s.shown(), area)
            } else {
                enclosed(s.shown(), area, *from)
            };
            let mut ids = keep.clone();
            ids.extend(picked.into_iter().filter(|id| !keep.contains(id)));
            s.select(ids);
        }
        Gesture::Draw { from, area } => {
            *area = if drawing_line(s) {
                let mut by = sub(world, *from);
                if mods.shift {
                    let length = by.x.hypot(by.y);
                    let step = std::f32::consts::FRAC_PI_4;
                    let (sin, cos) = ((by.y.atan2(by.x) / step).round() * step).sin_cos();
                    let clean = |v: f32| if v.abs() < 1e-6 { 0. } else { v * length };
                    by = point(clean(cos), clean(sin));
                }
                s.ext.canvas_tools.line_descends = by.x * by.y >= 0.;
                from_corners(*from, point(from.x + by.x, from.y + by.y))
            } else {
                drawn_box(*from, snapped(s, world, mods.cmd), mods)
            };
        }
        Gesture::Move {
            ids, copies, area, ..
        } => {
            let commands = move_by(s, ids, copies, *area, start, world, mods);
            s.preview(commands);
        }
        Gesture::Resize {
            handle,
            parts,
            area,
            ..
        } => {
            let commands = resize(s, *handle, parts, *area, start, world, mods);
            s.preview(commands);
        }
        Gesture::Scale {
            grip,
            pivot,
            middle,
            ids,
            area,
            ..
        } => {
            let pivot = if mods.alt { *middle } else { *pivot };
            let (arm, by) = (sub(*grip, pivot), sub(world, start));
            let length = (arm.x * arm.x + arm.y * arm.y).max(1e-6);
            let mut factor = 1. + (by.x * arm.x + by.y * arm.y) / length;
            // Land the longer side on a whole number of units.
            let side = area.width.max(area.height).max(1e-3);
            if settings::prefs().snap_pixels && !mods.cmd {
                factor = (side * factor).round().max(1.) / side;
            }
            let factor = factor.max(1. / side.max(100.));
            let commands = canvas_tools::scaled(s, ids, factor, pivot);
            s.preview(commands);
        }
        Gesture::Rotate {
            middle,
            from,
            parts,
            ..
        } => {
            let mut turn = angle(*middle, world) - *from;
            if crate::theme::ink().wet.is_some() {
                let origin = match parts.as_slice() {
                    [part] => part.rotation,
                    _ => 0.,
                };
                let angle = origin + turn;
                let step = if mods.shift { 15. } else { 45. };
                let snapped = (angle / step).round() * step;
                if mods.shift
                    || (!mods.cmd && settings::prefs().snap_layers && (snapped - angle).abs() < 3.)
                {
                    turn = snapped - origin;
                }
                s.canvas_ink.turn(*middle, origin, turn);
            } else if mods.shift {
                turn = (turn / 15.).round() * 15.;
            }
            s.preview(rotate(s, *middle, turn, parts));
        }
        Gesture::Idle | Gesture::Press { .. } | Gesture::Comment => {}
    }
    s.gesture = gesture;
}

fn up(s: &mut Ink, from: [f32; 2], at: [f32; 2], tx: &mut Tx) {
    // The release can be further on than the last move that was drawn.
    if !matches!(s.gesture, Gesture::Press { .. }) {
        moved(s, from, at, tx);
    }
    s.guides.clear();
    s.canvas_ink.gaps.clear();
    s.canvas_ink.distances.clear();
    let commands = s.take_preview();
    match std::mem::take(&mut s.gesture) {
        Gesture::Gap { grab, handle } => {
            tidy::finish(s, grab, handle, commands);
        }
        Gesture::Comment => requests::place(s, at, under(s, at), tx),
        Gesture::Press { hit, shift, .. } => match hit {
            Some(hit) if shift => {
                let mut ids = s.selection.clone();
                match ids.iter().position(|id| *id == hit) {
                    Some(at) => {
                        ids.remove(at);
                    }
                    None => ids.push(hit),
                }
                s.select(ids);
            }
            Some(hit) => s.select(vec![hit]),
            None if !shift => s.select(vec![]),
            None => {}
        },
        Gesture::Move { copies, base, .. } => {
            let copied = commands
                .iter()
                .any(|c| matches!(c, Command::Duplicate { .. }));
            if s.apply_from(base, if copied { "Duplicate" } else { "Move" }, commands) && copied {
                s.select(copies);
            }
        }
        Gesture::Resize { base, .. } => {
            s.apply_from(base, "Resize", commands);
        }
        Gesture::Scale { base, .. } => {
            s.apply_from(base, "Scale", commands);
        }
        Gesture::Rotate { base, .. } => {
            s.apply_from(base, "Rotate", commands);
        }
        Gesture::Zoom { from, .. } => {
            canvas_tools::zoom_into(s, from_corners(from, s.view.to_world(at)), at, tx.mods());
        }
        Gesture::Draw { area, from } => {
            let revision = s.revision();
            let tool = s.tool;
            draw(s, area, from, tx);
            if s.revision() != revision {
                feedback::land(s, tool);
            }
        }
        Gesture::Idle | Gesture::Pan(_) | Gesture::Marquee { .. } => {}
    }
}

/// Layers a selection box picks: anything it touches, but a frame only when it is all inside.
fn enclosed(shown: &Shown, area: Rect, from: Point) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for item in &shown.scene.items {
        let id = &item.node.id;
        if !item.visible || is_virtual(id) || shown.is_locked(id) || !overlaps(area, item.corners())
        {
            continue;
        }
        let in_frames = shown
            .ancestry(id)
            .skip(1)
            .all(|id| !shown.is_instance(id) && shown.node(id).is_some_and(edit::is_open_frame));
        if !in_frames
            || shown
                .ancestry(id)
                .skip(1)
                .any(|above| out.iter().any(|id| id == above))
        {
            continue;
        }
        if item.node.kind == Kind::Frame && !shown.is_instance(id) {
            if contains(item.bounds, from) || !canvas_tools::holds(area, item.bounds) {
                continue;
            }
        }
        out.push(id.clone());
    }
    out
}

/// The layers a selection box touches wherever they are nested. Groups and frames only count when
/// there is nothing in them to pick, and an instance counts as one layer unless the box is drawn
/// inside it.
fn nested(shown: &Shown, area: Rect) -> Vec<String> {
    let around = |id: &str| {
        shown
            .item(id)
            .is_some_and(|item| canvas_tools::holds(item.bounds, area))
    };
    let picks = |item: &&ink_scene::Item| {
        let id = item.node.id.as_str();
        if !item.visible || item.locked {
            return false;
        }
        let whole = shown.is_instance(id) && !around(id);
        let mut inside = shown.node(id).into_iter().flat_map(|node| &node.children);
        if !whole && inside.any(|child| shown.item(child).is_some_and(|child| child.visible)) {
            return false;
        }
        let mut seen = area;
        for above in shown.ancestry(id).skip(1) {
            if shown.is_instance(above) && !around(above) {
                return false;
            }
            let Some(above) = shown.item(above).filter(|item| item.node.clip) else {
                continue;
            };
            let Some(rest) = intersect(seen, above.bounds) else {
                return false;
            };
            seen = rest;
        }
        overlaps(seen, item.corners())
            && (whole || item.node.kind != Kind::Frame || canvas_tools::holds(area, item.bounds))
    };
    let picked = shown.scene.items.iter().filter(picks);
    picked.map(|item| item.node.id.clone()).collect()
}

fn move_by(
    s: &mut Ink,
    ids: &[String],
    copies: &[String],
    area: Rect,
    start: Point,
    at: Point,
    mods: rune::Mods,
) -> Vec<Command> {
    let mut by = sub(at, start);
    if mods.shift {
        if by.x.abs() > by.y.abs() {
            by.y = 0.
        } else {
            by.x = 0.
        }
    }
    let placed = |by: Point| Rect {
        x: area.x + by.x,
        y: area.y + by.y,
        ..area
    };
    let flowed = ids.iter().any(|id| is_flowed(s.committed(), id));
    s.guides.clear();
    s.canvas_ink.gaps.clear();
    s.canvas_ink.distances.clear();
    let prefs = settings::prefs();
    if prefs.snap_layers && !mods.cmd && !flowed {
        let targets = snap::targets(s.committed(), ids);
        let mut shift = snap::shift(placed(by), &targets, s.view.camera.zoom);
        if crate::theme::ink().wet.is_some() {
            let allowed = [!mods.shift || by.x != 0., !mods.shift || by.y != 0.];
            s.canvas_ink.gaps = snap::spacing(
                placed(by),
                &targets,
                s.view.camera.zoom,
                &mut shift,
                allowed,
            );
            if !allowed[0] {
                shift.x = 0.;
            }
            if !allowed[1] {
                shift.y = 0.;
            }
        }
        by = point(by.x + shift.x, by.y + shift.y);
        s.guides = snap::guides(placed(by), &targets);
        if crate::theme::ink().wet.is_some() {
            s.guides
                .retain(|(a, b)| !mods.shift || if a.x == b.x { by.x != 0. } else { by.y != 0. });
            s.canvas_ink.distances.extend(
                s.guides
                    .iter()
                    .map(|&line| snap::clearance(placed(by), &targets, line)),
            );
        }
    }
    // Land on whole units when nothing else decides.
    if prefs.snap_pixels && s.guides.is_empty() && s.canvas_ink.gaps.is_empty() && !flowed {
        by = point(
            (area.x + by.x).round() - area.x,
            (area.y + by.y).round() - area.y,
        );
    }

    let shown = s.committed();
    if mods.alt && ids.iter().all(|id| !is_virtual(id)) {
        return ids
            .iter()
            .zip(copies)
            .map(|(id, copy)| Command::Duplicate {
                id: id.clone(),
                new_id: copy.clone(),
                offset: shown.parent_world(id).inverse().turn(by),
            })
            .collect();
    }

    let home = frame_at(shown, at, ids);
    let mut commands = vec![];
    for id in ids {
        let parent = shown.parent(id);
        // Layers in a group stay in it. Layers in a frame move to the frame they are dropped on.
        let free = !is_virtual(id)
            && !mods.cmd
            && parent.is_none_or(|parent| shown.node(parent).is_some_and(edit::is_open_frame));
        let stays = home.as_deref() == parent;
        let floats = shown.node(id).is_some_and(|n| n.flow.absolute);
        let flow = home
            .as_deref()
            .filter(|_| !(stays && floats))
            .and_then(|home| flow_index(shown, home, at, id));
        if free && !stays {
            commands.extend(edit::translate_into(s, id, by, home.as_deref(), flow));
        } else if let (true, Some(index)) = (free, flow) {
            commands.push(Command::Reorder {
                id: id.clone(),
                index,
            });
        } else {
            commands.extend(edit::translate(s, std::slice::from_ref(id), by));
        }
    }
    commands
}

/// Where a layer dropped at a point goes among the children of a row, column or grid.
pub(crate) fn flow_index(shown: &Shown, frame: &str, at: Point, id: &str) -> Option<usize> {
    let node = shown.node(frame)?;
    let at = shown.world(frame).inverse().apply(at);
    let before = |child: &String| {
        shown
            .local(child)
            .map(center)
            .is_some_and(|middle| match node.layout.direction {
                Direction::Row => middle.x < at.x,
                _ => middle.y < at.y,
            })
    };
    if node.layout.direction == Direction::Free {
        return None;
    }
    let others = || node.children.iter().filter(|child| *child != id);
    let flowed = |child: &String| {
        shown
            .node(child)
            .is_some_and(|n| n.visible && !n.flow.absolute)
    };
    if node.layout.wrap || node.layout.direction == Direction::Grid {
        let boxes = others()
            .enumerate()
            .filter(|(_, child)| flowed(child))
            .filter_map(|(index, child)| Some((index, shown.local(child)?)))
            .collect::<Vec<_>>();
        let column = node.layout.direction == Direction::Column;
        return Some(line_index(&boxes, column, at).unwrap_or_else(|| others().count()));
    }
    Some(
        others()
            .position(|child| flowed(child) && !before(child))
            .unwrap_or_else(|| others().count()),
    )
}

/// The place of a point among boxes that go on in lines. `column` lines run down.
fn line_index(boxes: &[(usize, Rect)], column: bool, at: Point) -> Option<usize> {
    let turned = |x: f32, y: f32| if column { [y, x] } else { [x, y] };
    let start = |r: &Rect| turned(r.x, r.y);
    let end = |r: &Rect| turned(r.x + r.width, r.y + r.height);
    let at = turned(at.x, at.y);
    // A line ends where the next box goes back to the start.
    let lines: Vec<_> = boxes
        .chunk_by(|(_, a), (_, b)| start(b)[0] > start(a)[0])
        .collect();
    let edge = |line: &[(usize, Rect)]| {
        let ends = line.iter().map(|(_, r)| end(r)[1]);
        ends.fold(f32::MIN, f32::max)
    };
    let line = lines.iter().enumerate().find(|(index, line)| {
        // Between two lines, the closer one takes it.
        lines.get(index + 1).is_none_or(|next| {
            let starts = next.iter().map(|(_, r)| start(r)[1]);
            let below = starts.fold(f32::MAX, f32::min);
            at[1] < (edge(line) + below) / 2.
        })
    });
    let (_, line) = line?;
    let before = |r: &Rect| (start(r)[0] + end(r)[0]) / 2. < at[0];
    let next = line.iter().find(|(_, r)| !before(r));
    next.map(|(index, _)| *index)
        .or_else(|| line.last().map(|(index, _)| index + 1))
}

fn resize(
    s: &mut Ink,
    handle: [f32; 2],
    parts: &[Origin],
    area: Rect,
    start: Point,
    at: Point,
    mods: rune::Mods,
) -> Vec<Command> {
    s.guides.clear();
    // Which way the handle pulls on the canvas, for layers that stand square on it.
    let (upright, aim) = match parts {
        [part] => {
            let world = part.turn().then(part.parent);
            let aim = world.turn(point(handle[0], handle[1]));
            (world.is_square(), [aim.x.round(), aim.y.round()])
        }
        _ => (true, handle),
    };
    let prefs = settings::prefs();
    let mut by = sub(at, start);
    let wet = crate::theme::ink().wet.is_some();
    if upright && prefs.snap_layers && !mods.cmd && !(wet && (mods.shift || mods.alt)) {
        let ids: Vec<String> = parts.iter().map(|part| part.id.clone()).collect();
        let targets = snap::targets(s.committed(), &ids);
        let corner = point(
            area.x + area.width * (aim[0] + 1.) / 2. + by.x,
            area.y + area.height * (aim[1] + 1.) / 2. + by.y,
        );
        let shift = snap::shift_point(corner, &targets, s.view.camera.zoom);
        by = point(by.x + shift.x * aim[0].abs(), by.y + shift.y * aim[1].abs());
        let snapped = point(corner.x + shift.x, corner.y + shift.y);
        s.guides = snap::guides(
            Rect {
                x: snapped.x,
                y: snapped.y,
                width: 0.,
                height: 0.,
            },
            &targets,
        )
        .into_iter()
        .filter(|(a, b)| {
            if a.x == b.x {
                aim[0] != 0.
            } else {
                aim[1] != 0.
            }
        })
        .collect();
    }

    let both = if mods.alt { 2. } else { 1. };
    let size = |old: [f32; 2], by: Point| {
        let grow = |axis: usize, by: f32| {
            let new = (old[axis] + handle[axis] * by * both).max(1.);
            if handle[axis] == 0. {
                old[axis]
            } else if upright && prefs.snap_pixels {
                new.round().max(1.)
            } else {
                new
            }
        };
        let mut new = [grow(0, by.x), grow(1, by.y)];
        if mods.shift && old[0] > 0. && old[1] > 0. {
            let scale = match (handle[0] != 0., handle[1] != 0.) {
                (true, true) => (new[0] / old[0]).max(new[1] / old[1]),
                (true, false) => new[0] / old[0],
                _ => new[1] / old[1],
            };
            new = [old[0] * scale, old[1] * scale];
        }
        new
    };

    if let [part] = parts {
        let turn = part.turn();
        let by = turn.inverse().turn(part.parent.inverse().turn(by));
        let old = [part.local.width, part.local.height];
        let new = size(old, by);
        let push = if mods.alt { 0. } else { 0.5 };
        let shift = turn.turn(point(
            handle[0] * (new[0] - old[0]) * push,
            handle[1] * (new[1] - old[1]) * push,
        ));
        let middle = center(part.local);
        let middle = point(middle.x + shift.x, middle.y + shift.y);
        return resized(s, part, middle, new);
    }

    let old = [area.width, area.height];
    let new = size(old, by);
    let scale = [new[0] / old[0].max(0.01), new[1] / old[1].max(0.01)];
    let hold = |axis: usize| {
        if mods.alt {
            0.5
        } else {
            (1. - handle[axis]) / 2.
        }
    };
    let anchor = point(
        area.x + area.width * hold(0),
        area.y + area.height * hold(1),
    );
    parts
        .iter()
        .flat_map(|part| {
            let middle = point(
                anchor.x + (part.middle.x - anchor.x) * scale[0],
                anchor.y + (part.middle.y - anchor.y) * scale[1],
            );
            let new = [part.local.width * scale[0], part.local.height * scale[1]];
            resized(s, part, part.parent.inverse().apply(middle), new)
        })
        .collect()
}

/// Gives a layer a new size around a centre in its parent.
fn resized(s: &Ink, part: &Origin, middle: Point, [width, height]: [f32; 2]) -> Vec<Command> {
    let shown = s.committed();
    let Some(node) = shown.node(&part.id) else {
        return vec![];
    };
    let mut fields = patch([]);
    if !is_flowed(shown, &part.id) {
        fields.insert("x".into(), json!(middle.x - width / 2.));
        fields.insert("y".into(), json!(middle.y - height / 2.));
    }
    let wide = (width - part.local.width).abs() > 0.001;
    let tall = (height - part.local.height).abs() > 0.001;
    if wide {
        fields.insert("width".into(), json!(width));
        if node.width_mode != Sizing::Fixed {
            fields.insert("width_mode".into(), json!(Sizing::Fixed));
        }
    }
    if tall {
        fields.insert("height".into(), json!(height));
        if node.height_mode != Sizing::Fixed {
            fields.insert("height_mode".into(), json!(Sizing::Fixed));
        }
    }
    let mut commands = s.set(&part.id, fields);
    if node.kind == Kind::Group {
        let scale = [
            width / part.local.width.max(0.01),
            height / part.local.height.max(0.01),
        ];
        stretch_children(s, &part.id, scale, &mut commands);
    }
    commands
}

/// A group has no layout of its own, so its layers follow its size.
fn stretch_children(s: &Ink, id: &str, scale: [f32; 2], commands: &mut Vec<Command>) {
    let shown = s.committed();
    let Some(node) = shown
        .node(id)
        .filter(|n| n.layout.direction == Direction::Free)
    else {
        return;
    };
    for child in &node.children {
        let Some(local) = shown.local(child) else {
            continue;
        };
        commands.extend(s.set(
            child,
            patch([
                ("x", json!(local.x * scale[0])),
                ("y", json!(local.y * scale[1])),
                ("width", json!(local.width * scale[0])),
                ("height", json!(local.height * scale[1])),
            ]),
        ));
        if shown.node(child).is_some_and(|n| n.kind == Kind::Group) {
            stretch_children(s, child, scale, commands);
        }
    }
}

pub fn rotate(s: &Ink, middle: Point, turn: f32, parts: &[Origin]) -> Vec<Command> {
    let spin = Transform::place(Rect::default(), turn);
    parts
        .iter()
        .flat_map(|part| {
            let arm = spin.turn(sub(part.middle, middle));
            let at = part
                .parent
                .inverse()
                .apply(point(middle.x + arm.x, middle.y + arm.y));
            // Inside something mirrored, turning one way on the canvas is turning the other way.
            let turn = if part.parent.is_mirrored() {
                -turn
            } else {
                turn
            };
            let rotation = tidy_degrees(((part.rotation + turn) * 10.).round() / 10.);
            let mut fields = patch([("rotation", json!(rotation))]);
            if !is_flowed(s.committed(), &part.id) {
                fields.insert("x".into(), json!(at.x - part.local.width / 2.));
                fields.insert("y".into(), json!(at.y - part.local.height / 2.));
            }
            s.set(&part.id, fields)
        })
        .collect()
}

fn snapped(s: &mut Ink, at: Point, bypass: bool) -> Point {
    let prefs = settings::prefs();
    let wet = crate::theme::ink().wet.is_some();
    let frame = frame_at(s.shown(), at, &[]).filter(|_| prefs.snap_layers && !(wet && bypass));
    let targets: Vec<Rect> = match frame {
        Some(frame) => {
            let children = s
                .shown()
                .node(&frame)
                .map(|n| n.children.clone())
                .unwrap_or_default();
            children
                .iter()
                .chain([&frame])
                .filter_map(|id| s.shown().item(id))
                .filter(|i| !wet || i.visible)
                .map(|i| i.bounds)
                .collect()
        }
        None if wet && prefs.snap_layers && !bypass => s
            .shown()
            .document
            .roots
            .iter()
            .filter_map(|id| {
                s.shown()
                    .item(id)
                    .filter(|item| item.visible)
                    .map(|item| item.bounds)
            })
            .collect(),
        None => vec![],
    };
    let shift = snap::shift_point(at, &targets, s.view.camera.zoom);
    let at = point(at.x + shift.x, at.y + shift.y);
    let at = if prefs.snap_pixels {
        point(at.x.round(), at.y.round())
    } else {
        at
    };
    if wet {
        s.guides = snap::guides(
            Rect {
                x: at.x,
                y: at.y,
                ..Rect::default()
            },
            &targets,
        );
    }
    at
}

pub(crate) fn drawing_line(s: &Ink) -> bool {
    s.tool == Tool::Polygon && s.ext.canvas_tools.polygon == PolygonTool::Line
}

/// The box being drawn, square with Shift. Traditional tools also center on Alt.
fn drawn_box(from: Point, to: Point, mods: rune::Mods) -> Rect {
    let mut by = sub(to, from);
    if mods.shift {
        let side = by.x.abs().max(by.y.abs());
        by = point(side.copysign(by.x), side.copysign(by.y));
    }
    let start = if mods.alt && crate::theme::ink().wet.is_none() {
        point(from.x - by.x, from.y - by.y)
    } else {
        from
    };
    from_corners(start, point(from.x + by.x, from.y + by.y))
}

fn draw(s: &mut Ink, mut area: Rect, from: Point, tx: &mut Tx) {
    let wet = crate::theme::ink().wet.is_some();
    let line = drawing_line(s);
    let clicked = if (wet && !matches!(s.tool, Tool::Note | Tool::Text)) || line {
        (area.width + area.height) * s.view.camera.zoom < 7.
    } else {
        area.width < 2. && area.height < 2.
    };
    let tool = std::mem::replace(&mut s.tool, Tool::Select);
    if clicked && !matches!(tool, Tool::Note | Tool::Text) {
        if line {
            (area.x, area.y) = (from.x, from.y);
        } else {
            (area.width, area.height) = match tool {
                Tool::Frame if wet => (240., 320.),
                Tool::Frame => (390., 844.),
                _ => (100., 100.),
            };
            if wet {
                area.x = from.x - area.width / 2.;
                area.y = from.y - area.height / 2.;
            }
        }
    }
    if shapes::draw(s, tool, area, clicked, tx) {
        return;
    }
    let base = Node {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
        ..Node::default()
    };
    let node = match tool {
        Tool::Frame => Node {
            id: new_id("frame"),
            name: "Frame".into(),
            kind: Kind::Frame,
            fill: edit::solid("#FFFFFF"),
            clip: true,
            ..base
        },
        Tool::Rectangle => Node {
            id: new_id("rect"),
            name: "Rectangle".into(),
            fill: edit::solid("#D4D4D8"),
            ..base
        },
        Tool::Ellipse => Node {
            id: new_id("ellipse"),
            name: "Ellipse".into(),
            kind: Kind::Ellipse,
            fill: edit::solid("#D4D4D8"),
            ..base
        },
        _ => {
            let text = edit::text_node();
            let mut node = Node {
                x: area.x,
                y: area.y,
                ..text
            };
            if !clicked {
                (node.width, node.width_mode) = (area.width, Sizing::Fixed);
            } else {
                node.y -= node.height / 2.;
            }
            node
        }
    };
    if let Some(id) = edit::create(s, node, vec![])
        && tool == Tool::Text
    {
        write(s, &id, tx);
    }
}

pub fn modifiers(s: &mut Ink, mods: rune::Mods, tx: &mut Tx) {
    crate::voice::modifiers(s, mods, tx);
    if s.hover.measuring != mods.alt {
        s.hover.measuring = mods.alt;
        if s.hover.id.is_some() && !s.selection.is_empty() {
            crate::chrome::refresh_canvas(s);
        }
    }
}

pub fn hover(s: &mut Ink, e: PointerEvent, tx: &mut Tx) {
    if e.pressing {
        return tx.live_only();
    }
    let at = [e.x, e.y];
    let world = s.view.to_world(at);
    s.ext.canvas_tools.pointer = Some(world);
    let mut redraw = path::hover(s, at);
    redraw |= crate::inspector::spacing::hover(s, at);
    redraw |= crate::prototype::hover(s, at);
    let mut next = Hover {
        measuring: tx.mods().alt,
        ..Hover::default()
    };
    let hit_grip = grip(s, at);
    next.cursor = match s.tool {
        _ if s.panning => Cursor::Grab,
        _ if !matches!(s.ext.canvas_tools.lens, Lens::Off) => Cursor::Crosshair,
        _ if requests::commenting(s) => {
            next.id = under(s, at);
            Cursor::Crosshair
        }
        Tool::Hand => Cursor::Grab,
        Tool::Text => Cursor::Text,
        Tool::Select if let Some(Grip::Bracket(handle)) = hit_grip => resize_cursor(s, handle),
        Tool::Select if crate::prototype::is_over_handle(s) => Cursor::Grab,
        Tool::Select | Tool::Pen if let Some(cursor) = path::cursor(s, at) => cursor,
        Tool::Select if s.editing.is_some() => Cursor::Default,
        Tool::Select if let Some((handle, parent)) = gap(s, at, tx.mods()) => {
            let axis = if handle.axis == 0 {
                point(1., 0.)
            } else {
                point(0., 1.)
            };
            pull_cursor(parent.turn(axis))
        }
        Tool::Select => match hit_grip {
            Some(Grip::Bracket(handle) | Grip::Resize(handle)) => resize_cursor(s, handle),
            Some(Grip::Rotate) => Cursor::Grab,
            None => {
                next.id = under(s, at).map(|hit| if tx.mods().cmd { hit } else { target(s, &hit) });
                Cursor::Default
            }
        },
        _ => Cursor::Crosshair,
    };
    if next == s.hover && !redraw {
        tx.live_only();
    } else {
        s.hover = next;
        if !redraw {
            settings::navigate::hovered(s, tx);
        }
    }
}

fn resize_cursor(s: &Ink, handle: [f32; 2]) -> Cursor {
    let world = s
        .single()
        .map_or(Transform::IDENTITY, |id| s.shown().world(id));
    pull_cursor(world.turn(point(handle[0], handle[1])))
}

fn pull_cursor(pull: Point) -> Cursor {
    let angle = pull.y.atan2(pull.x).to_degrees().rem_euclid(180.);
    match angle {
        a if !(22.5..157.5).contains(&a) => Cursor::ResizeEw,
        a if a < 67.5 => Cursor::ResizeNwse,
        a if a < 112.5 => Cursor::ResizeNs,
        _ => Cursor::ResizeNesw,
    }
}

pub fn context_menu(s: &mut Ink, e: PointerEvent, _: &mut Tx) {
    if requests::commenting(s) {
        requests::dismiss_pin(s);
        return;
    }
    s.finish_drafts();
    if let Some(hit) = under(s, [e.x, e.y]) {
        let hit = target(s, &hit);
        if !s.selection.contains(&hit) {
            s.select(vec![hit]);
        }
    } else {
        s.select(vec![]);
    }
    s.open = Some(Open::Context([e.window_x, e.window_y]));
}

/// Other participants, wherever they are working.
pub fn others(s: &Ink) -> impl Iterator<Item = &ink_model::Presence> {
    s.presence.iter().filter(|p| p.session != HUMAN)
}

/// Harnesses working on the page in view, for drawing on the canvas.
pub fn beside(s: &Ink) -> impl Iterator<Item = &ink_model::Presence> {
    others(s).filter(|p| !p.human && p.page_id == s.page_id)
}
