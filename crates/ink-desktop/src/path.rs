//! Drawing paths and editing their anchors, handles and segments.

use std::{borrow::Cow, collections::BTreeSet};

use ink_model::{Anchor, Command, Contour, Kind, Node, PathEdit, Point};
use ink_paths::{Nearest, Operation, Outcome, PointRef};
use rune::{Cursor, Drag, Key, KeyEvent, Mods, Phase, PointerButton, Tx};
use serde_json::json;

use crate::{
    edit,
    geometry::{contains, from_corners, sub},
    settings, shapes,
    state::{Ink, Shown, Tool, patch},
};

mod overlay;
mod panel;
mod pen;
mod pencil;
mod thickness;

pub use overlay::{dot, overlay, trace};
pub use panel::section;
pub use pen::{Pen, finish};
pub use pencil::{Drying, Pencil};

/// How close to a point or curve the pointer has to be, on screen.
const REACH: f32 = 8.;
/// Pointer travel before a press becomes a drag.
const SLOP: f32 = 3.;

/// A path whose anchors are shown for editing.
pub struct Editing {
    pub id: String,
    points: BTreeSet<PointRef>,
    /// Selected on top of its two anchors, so Delete knows what to remove.
    focus: Focus,
    /// Presses cut the path instead of selecting.
    cutting: bool,
    hover: Option<Nearest>,
    entered: Option<f64>,
    reveal: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Focus {
    #[default]
    Points,
    /// A contour and the anchor its segment leaves.
    Segment(usize, usize),
    Handle(PointRef, Side),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Incoming,
    Outgoing,
}

impl Editing {
    pub fn new(id: String) -> Self {
        Self {
            id,
            points: BTreeSet::new(),
            focus: Focus::Points,
            cutting: false,
            hover: None,
            entered: None,
            reveal: 0.,
        }
    }

    fn choose(&mut self, points: impl IntoIterator<Item = PointRef>) {
        self.points = points.into_iter().collect();
        self.focus = Focus::Points;
    }
}

/// What a held press does. It belongs to this module from the press to the release.
#[derive(Default)]
pub enum Hold {
    #[default]
    Idle,
    /// The press already did its work.
    Spent,
    /// Bending the anchor the pen just placed.
    Pen,
    Pencil(Pencil),
    Width(PointRef),
    Points {
        grabbed: PointRef,
        points: Vec<PointRef>,
        /// A release without a drag narrows the selection to the grabbed anchor, or drops it.
        release: Release,
    },
    Handle(PointRef, Side),
    /// Drawing handles out of a corner.
    Pull(PointRef),
    Bend(Nearest),
    /// Selecting anchors with a box, on top of the ones kept.
    Marquee {
        keep: BTreeSet<PointRef>,
        to: Point,
    },
    Knife {
        to: Point,
    },
    Shape(shapes::Grip),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Release {
    Keep,
    Only,
    Drop,
}

/// The press being held and where the document stood when it began.
#[derive(Default)]
pub struct Grip {
    pub hold: Hold,
    base: u64,
    start: Point,
    dragged: bool,
    /// Anchors the previewed edit leaves selected, by their numbers in the preview.
    live: Option<Vec<PointRef>>,
}

enum Part {
    Anchor(PointRef),
    Handle(PointRef, Side),
    Width(PointRef),
    Segment(Nearest),
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    if s.ext.shapes.drying.is_none()
        && !matches!(s.ext.shapes.grip.hold, Hold::Pencil(_))
        && s.editing.as_ref().is_none_or(|edit| edit.reveal >= 1.)
    {
        return false;
    }
    let active = crate::theme::ink().wet.is_some() && !settings::reduced_motion();
    let mut changed = pencil::poll(s, now, tx, active);
    if let Some(edit) = &mut s.editing
        && edit.reveal < 1.
    {
        let start = *edit.entered.get_or_insert(now);
        edit.reveal = if active {
            ((now - start) / 0.2).clamp(0., 1.) as f32
        } else {
            1.
        };
        if edit.reveal < 1. {
            tx.wake_at(now);
        }
        changed = true;
    }
    changed
}

pub fn can_preview(node: &Node) -> bool {
    matches!(node.kind, Kind::Rectangle | Kind::Ellipse)
        && crate::theme::ink().wet.is_some()
        && node.children.is_empty()
        && !node.locked
        && !node.component
        && !crate::state::is_virtual(&node.id)
        && node.width_mode == ink_model::Sizing::Fixed
        && node.height_mode == ink_model::Sizing::Fixed
        && node.appearance.stroke.sides.is_none()
        && node.script.is_none()
        && node.design.bindings.keys().all(|field| {
            !matches!(
                field.split('.').next(),
                Some("shape" | "radius" | "width" | "height")
            )
        })
}

fn primitive(shown: &Shown, node: &Node) -> bool {
    can_preview(node) && !shown.is_instance(&node.id) && !shown.is_locked(&node.id)
}

pub fn begin(s: &mut Ink, id: &str) {
    if s.shown()
        .node(id)
        .is_some_and(|node| node.draws_path() || primitive(s.shown(), node))
    {
        if s.tool == Tool::Pencil {
            s.tool = Tool::Select;
        }
        s.select(vec![id.into()]);
        s.editing = Some(Editing::new(id.into()));
        crate::inspector::refresh(s);
    }
}

// Coordinates

/// Where a path coordinate of a layer is in the document.
pub fn to_world(shown: &Shown, node: &Node, at: Point) -> Point {
    let size = shown.local(&node.id).unwrap_or_default();
    let local = ink_paths::from_view(node, size.width, size.height, at);
    shown.world(&node.id).apply(local)
}

/// The path coordinate of a layer at a place in the document.
pub fn to_path(shown: &Shown, node: &Node, at: Point) -> Point {
    let size = shown.local(&node.id).unwrap_or_default();
    let local = shown.world(&node.id).inverse().apply(at);
    ink_paths::to_view(node, size.width, size.height, local)
}

fn edited<'a>(s: &Ink, shown: &'a Shown) -> Option<Cow<'a, Node>> {
    let node = shown.node(&s.editing.as_ref()?.id)?;
    if node.draws_path() {
        Some(Cow::Borrowed(node))
    } else if primitive(shown, node) {
        ink_paths::outlined(node).map(Cow::Owned)
    } else {
        None
    }
}

/// Entering point mode leaves the primitive intact. Only an edit converts it, in the same undo step.
pub(crate) fn editing_commands(s: &Ink, id: &str, mut commands: Vec<Command>) -> Vec<Command> {
    if !commands.is_empty()
        && s.committed()
            .node(id)
            .is_some_and(|node| primitive(s.committed(), node))
    {
        commands.insert(0, Command::Flatten { id: id.into() });
    }
    commands
}

fn every_point(node: &Node) -> impl Iterator<Item = (PointRef, &Contour, &Anchor)> {
    node.path
        .contours
        .iter()
        .enumerate()
        .flat_map(|(contour, data)| {
            data.anchors
                .iter()
                .enumerate()
                .map(move |(index, anchor)| (PointRef { contour, index }, data, anchor))
        })
}

/// The selected anchors as they are on screen, which a previewed edit can renumber.
fn chosen(s: &Ink) -> BTreeSet<PointRef> {
    let live = s.ext.shapes.grip.live.as_ref();
    match (live, &s.editing) {
        (Some(live), _) if s.is_previewing() => live.iter().copied().collect(),
        (_, Some(editing)) => editing.points.clone(),
        _ => BTreeSet::new(),
    }
}

/// Handles are on screen for selected anchors and the ones next to them.
fn shows_handles(contour: &Contour, at: PointRef, chosen: &BTreeSet<PointRef>) -> bool {
    let count = contour.anchors.len();
    [0, 1, count - 1].into_iter().any(|step| {
        chosen.contains(&PointRef {
            index: (at.index + step) % count,
            ..at
        })
    })
}

fn hit(s: &Ink, at: [f32; 2]) -> Option<Part> {
    let shown = s.shown();
    let node = &*edited(s, shown)?;
    let chosen = chosen(s);
    if crate::theme::ink().wet.is_some() {
        let mut closest = None;
        let mut best = 10.;
        let mut test = |part, [x, y]: [f32; 2]| {
            let d = (x - at[0]).hypot(y - at[1]);
            if d < best {
                best = d;
                closest = Some(part);
            }
        };
        let screen = |p| s.view.to_screen(to_world(shown, node, p));
        for (pt, _, a) in every_point(node).filter(|(pt, ..)| chosen.contains(pt)) {
            for (side, p) in [(Side::Incoming, a.incoming), (Side::Outgoing, a.outgoing)] {
                if let Some(p) = p.filter(|p| *p != a.position) {
                    test(Part::Handle(pt, side), screen(p));
                }
            }
        }
        for drop in thickness::drops(s, shown, node, &chosen) {
            test(Part::Width(drop.at), drop.tip);
        }
        for (pt, _, a) in every_point(node) {
            test(Part::Anchor(pt), screen(a.position));
        }
        return closest.or_else(|| nearest(s, at).map(Part::Segment));
    }
    let near = |p: Point| {
        let [x, y] = s.view.to_screen(to_world(shown, node, p));
        (x - at[0]).hypot(y - at[1]) <= REACH
    };
    let handle = every_point(node)
        .filter(|(at, contour, _)| shows_handles(contour, *at, &chosen))
        .find_map(|(at, _, anchor)| {
            let side = if anchor.outgoing.is_some_and(near) {
                Side::Outgoing
            } else if anchor.incoming.is_some_and(near) {
                Side::Incoming
            } else {
                return None;
            };
            Some(Part::Handle(at, side))
        });
    if handle.is_some() {
        return handle;
    }
    if let Some((at, ..)) = every_point(node).find(|(.., anchor)| near(anchor.position)) {
        return Some(Part::Anchor(at));
    }
    nearest(s, at).map(Part::Segment)
}

/// The place on the edited path under the pointer.
fn nearest(s: &Ink, at: [f32; 2]) -> Option<Nearest> {
    let shown = s.shown();
    let node = &*edited(s, shown)?;
    let found = ink_paths::nearest(&node.path, to_path(shown, node, s.view.to_world(at)))?;
    let [x, y] = s.view.to_screen(to_world(shown, node, found.point));
    ((x - at[0]).hypot(y - at[1]) <= REACH).then_some(found)
}

// Committing

/// Commands that apply an operation to the edited path in the committed document.
fn plan(s: &Ink, operation: &Operation) -> Result<(Vec<Command>, Outcome), String> {
    let node = edited(s, s.committed()).ok_or("There is no path to edit")?;
    let outcome = ink_paths::operate(&node.path, operation)?;
    let commands = if node.path == outcome.path {
        vec![]
    } else {
        editing_commands(
            s,
            &node.id,
            s.set(&node.id, patch([("path", json!(outcome.path))])),
        )
    };
    Ok((commands, outcome))
}

/// Applies an operation as one undo step and selects what it leaves selected.
fn operate(s: &mut Ink, label: &str, operation: &Operation) -> bool {
    match plan(s, operation) {
        Ok((commands, outcome)) => commit_outcome(s, s.revision(), label, commands, outcome),
        Err(reason) => {
            s.say(label, reason);
            false
        }
    }
}

fn commit_outcome(
    s: &mut Ink,
    base: u64,
    label: &str,
    commands: Vec<Command>,
    outcome: Outcome,
) -> bool {
    if outcome.path.contours.is_empty() {
        // What is left would not draw anything.
        s.cancel_preview();
        let id = s.editing.take().map(|editing| editing.id);
        // Text without a curve is still text.
        let text = id.filter(|id| {
            let node = s.committed().node(id);
            node.is_some_and(|node| node.kind == Kind::Text)
        });
        if let Some(id) = text {
            return shapes::remove_curve(s, base, &id);
        }
        edit::delete(s);
        return true;
    }
    let kept = s.apply_from(base, label, commands);
    if kept && let Some(editing) = &mut s.editing {
        editing.choose(outcome.points);
    }
    crate::inspector::refresh(s);
    kept
}

fn preview(s: &mut Ink, operation: &Operation) {
    if let Ok((commands, outcome)) = plan(s, operation) {
        s.ext.shapes.grip.live = Some(outcome.points);
        if outcome.path.contours.is_empty() {
            return;
        }
        s.preview(commands);
    }
}

pub fn commit(s: &mut Ink, label: &str, edits: Vec<PathEdit>) -> bool {
    let Some(id) = s.editing.as_ref().map(|e| e.id.clone()) else {
        return false;
    };
    let commands = edits
        .into_iter()
        .map(|edit| Command::EditPath {
            id: id.clone(),
            edit,
        })
        .collect();
    s.apply(label, editing_commands(s, &id, commands))
}

/// Adds an anchor without changing the drawing.
fn split(s: &mut Ink, at: Nearest) {
    let Some(node) = edited(s, s.committed()) else {
        return;
    };
    let Ok(edits) = ink_paths::insert_edits(&node.path, at.contour, at.segment, at.t) else {
        return;
    };
    if commit(s, "Add anchor", edits)
        && let Some(editing) = &mut s.editing
    {
        editing.choose([PointRef {
            contour: at.contour,
            index: at.segment + 1,
        }]);
        crate::inspector::refresh(s);
    }
}

// Used by the inspector

/// The selected anchor, when there is exactly one: its contour, its index, itself, and whether its
/// contour is closed.
pub fn anchor(s: &Ink) -> Option<(usize, usize, Anchor, bool)> {
    anchor_in(s, s.shown())
}

/// The same in one state of the document.
pub fn anchor_in(s: &Ink, shown: &Shown) -> Option<(usize, usize, Anchor, bool)> {
    let mut points = s.editing.as_ref()?.points.iter();
    let (Some(at), None) = (points.next(), points.next()) else {
        return None;
    };
    let node = edited(s, shown)?;
    let contour = node.path.contours.get(at.contour)?;
    let anchor = *contour.anchors.get(at.index)?;
    Some((at.contour, at.index, anchor, contour.closed))
}

fn points(s: &Ink) -> Vec<PointRef> {
    s.editing
        .iter()
        .flat_map(|editing| editing.points.iter().copied())
        .collect()
}

pub fn set_smooth(s: &mut Ink, smooth: bool) {
    let points = points(s);
    if !points.is_empty() {
        let label = if smooth {
            "Smooth anchors"
        } else {
            "Sharpen anchors"
        };
        operate(s, label, &Operation::Smooth { points, smooth });
    }
}

/// Opens or closes the contours with a selected anchor, or the whole path without one.
pub fn set_closed(s: &mut Ink, closed: bool) {
    let Some(node) = edited(s, s.committed()) else {
        return;
    };
    let touched: BTreeSet<usize> = points(s).iter().map(|point| point.contour).collect();
    let edits = node
        .path
        .contours
        .iter()
        .enumerate()
        .filter(|(at, contour)| {
            contour.closed != closed && (touched.is_empty() || touched.contains(at))
        })
        .map(|(contour, _)| PathEdit::Close { contour, closed })
        .collect();
    let label = if closed { "Close path" } else { "Open path" };
    commit(s, label, edits);
    // Closing merges ends that touch, which renumbers what was selected.
    prune(s);
}

fn prune(s: &mut Ink) {
    let Some(node) = edited(s, s.committed()) else {
        return;
    };
    let real: BTreeSet<_> = every_point(&node).map(|(at, ..)| at).collect();
    if let Some(editing) = &mut s.editing {
        editing.points.retain(|point| real.contains(point));
        editing.focus = Focus::Points;
        editing.hover = None;
    }
}

/// Deletes the selected handle, segment or anchors. False when nothing on the path is selected.
pub fn delete_anchor(s: &mut Ink) -> bool {
    let Some(editing) = &s.editing else {
        return false;
    };
    let (label, operation) = match editing.focus {
        Focus::Handle(at, side) => (
            "Delete handle",
            Operation::DeleteHandle {
                contour: at.contour,
                index: at.index,
                incoming: side == Side::Incoming,
            },
        ),
        Focus::Segment(contour, segment) => (
            "Delete segment",
            Operation::DeleteSegment { contour, segment },
        ),
        Focus::Points if editing.points.is_empty() => return false,
        Focus::Points => ("Delete anchors", Operation::Delete { points: points(s) }),
    };
    if operate(s, label, &operation)
        && let Some(editing) = &mut s.editing
    {
        editing.choose([]);
    }
    crate::inspector::refresh(s);
    true
}

pub fn join(s: &mut Ink) {
    let points = points(s);
    operate(s, "Join endpoints", &Operation::Join { points });
}

pub fn duplicate_points(s: &mut Ink) {
    let Some(node) = edited(s, s.committed()) else {
        return;
    };
    // A fixed step on screen, whatever the zoom, turn and viewBox.
    let shown = s.committed();
    let step = 16. / s.view.camera.zoom;
    let origin = to_path(shown, &node, Point::default());
    let by = sub(to_path(shown, &node, Point { x: step, y: step }), origin);
    let points = points(s);
    operate(s, "Duplicate anchors", &Operation::Duplicate { points, by });
}

pub fn straighten(s: &mut Ink) {
    if let Some(Focus::Segment(contour, segment)) = s.editing.as_ref().map(|e| e.focus) {
        operate(
            s,
            "Straighten segment",
            &Operation::Straighten { contour, segment },
        );
    }
}

pub fn select_all(s: &mut Ink) {
    let Some(node) = edited(s, s.shown()) else {
        return;
    };
    let all: Vec<_> = every_point(&node).map(|(at, ..)| at).collect();
    if let Some(editing) = &mut s.editing {
        editing.choose(all);
    }
    crate::inspector::refresh(s);
}

pub fn is_cutting(s: &Ink) -> bool {
    s.editing.as_ref().is_some_and(|editing| editing.cutting)
}

pub fn set_cutting(s: &mut Ink, on: bool) {
    if let Some(editing) = &mut s.editing {
        editing.cutting = on;
        editing.hover = None;
        s.tool = Tool::Select;
    }
}

/// Whether two or more ends of open contours are selected.
pub fn can_join(s: &Ink) -> bool {
    let Some(node) = edited(s, s.shown()) else {
        return false;
    };
    let ends = points(s).into_iter().filter(|at| {
        node.path.contours.get(at.contour).is_some_and(|contour| {
            !contour.closed && (at.index == 0 || at.index + 1 == contour.anchors.len())
        })
    });
    ends.count() > 1
}

// Pointer

/// Handles a press, drag or release on the canvas. True while the press belongs to a path or a
/// shape handle.
pub fn pointer(s: &mut Ink, d: &mut Drag, tx: &mut Tx) -> bool {
    let at = [d.x, d.y];
    match d.phase {
        Phase::Down => {
            if tx.button() != PointerButton::Primary || !takes(s, at) {
                return false;
            }
            tx.blur();
            s.finish_drafts();
            let hold = press(s, at, d.clicks, tx.mods(), tx.clock());
            s.ext.shapes.grip = Grip {
                base: s.revision(),
                start: s.view.to_world(at),
                hold,
                ..Grip::default()
            };
            true
        }
        _ if !is_dragging(s) => false,
        Phase::Up if d.cancelled() => {
            cancel(s);
            true
        }
        phase => {
            let travel = (d.x - d.start_x).hypot(d.y - d.start_y);
            let threshold = if matches!(s.ext.shapes.grip.hold, Hold::Pencil(_))
                && crate::theme::ink().wet.is_some()
            {
                2.4
            } else {
                SLOP
            };
            if travel >= threshold || s.ext.shapes.grip.dragged {
                s.ext.shapes.grip.dragged = true;
                let pressure = d
                    .metrics()
                    .filter(|_| d.pointer_kind() == rune::PointerKind::Pen)
                    .and_then(|m| m.pressure);
                moved(s, at, tx.mods(), tx.clock(), pressure);
            }
            if phase == Phase::Up {
                release(s, at, tx.mods(), tx.clock());
            }
            true
        }
    }
}

pub fn is_dragging(s: &Ink) -> bool {
    !matches!(s.ext.shapes.grip.hold, Hold::Idle)
}

/// Puts everything back as it was before the press.
pub fn cancel(s: &mut Ink) {
    if is_dragging(s) {
        s.ext.shapes.grip = Grip::default();
        s.cancel_preview();
    }
}

/// Whether a press here is about the path being edited or a handle on the selection.
fn takes(s: &mut Ink, at: [f32; 2]) -> bool {
    if matches!(s.tool, Tool::Pen | Tool::Pencil) {
        return true;
    }
    if s.editing.is_none() {
        return s.writing.is_none() && shapes::hit(s, at).is_some();
    }
    if is_cutting(s) || hit(s, at).is_some() {
        return true;
    }
    // Pressing another layer leaves the path. Its own frame counts as empty canvas.
    let id = s.editing.as_ref().map_or("", |editing| editing.id.as_str());
    let shown = s.shown();
    let other = shown
        .scene
        .hit(s.view.to_world(at))
        .is_some_and(|item| !shown.ancestry(id).any(|above| above == item.node.id));
    if other {
        s.editing = None;
    }
    !other
}

fn press(s: &mut Ink, at: [f32; 2], clicks: u32, mods: Mods, now: f64) -> Hold {
    let world = s.view.to_world(at);
    if s.tool == Tool::Pencil {
        return Hold::Pencil(Pencil::new(world, s.view.camera.zoom, now));
    }
    if s.tool == Tool::Pen {
        if s.pen.is_none()
            && let Some(Part::Segment(place)) = hit(s, at)
        {
            split(s, place);
            return Hold::Spent;
        }
        if s.pen.is_none() && s.editing.is_none() && !mods.alt && crate::theme::ink().wet.is_some()
        {
            return Hold::Pencil(Pencil::new(world, s.view.camera.zoom, now));
        }
        return if pen::down(s, world) {
            Hold::Pen
        } else {
            Hold::Spent
        };
    }
    if s.editing.is_none() {
        return match shapes::hit(s, at) {
            Some(grip) => Hold::Shape(grip),
            None => Hold::Spent,
        };
    }
    if is_cutting(s) {
        return Hold::Knife { to: world };
    }
    let part = hit(s, at);
    let Some(editing) = &mut s.editing else {
        return Hold::Spent;
    };
    let hold = match part {
        Some(Part::Width(point)) => Hold::Width(point),
        Some(Part::Handle(point, side)) => {
            editing.choose([point]);
            editing.focus = Focus::Handle(point, side);
            Hold::Handle(point, side)
        }
        Some(Part::Anchor(point)) => {
            let had = editing.points.contains(&point);
            if clicks == 2 {
                editing.choose([point]);
                let smooth = anchor(s).is_some_and(|(.., anchor, _)| anchor.smooth);
                set_smooth(s, !smooth);
                return Hold::Spent;
            }
            if mods.cmd {
                editing.choose([point]);
                crate::inspector::refresh(s);
                return Hold::Pull(point);
            }
            if !had && !mods.shift {
                editing.choose([]);
            }
            editing.points.insert(point);
            editing.focus = Focus::Points;
            Hold::Points {
                grabbed: point,
                points: editing.points.iter().copied().collect(),
                release: match (had, mods.shift) {
                    (true, true) => Release::Drop,
                    (true, false) => Release::Only,
                    (false, _) => Release::Keep,
                },
            }
        }
        Some(Part::Segment(place)) => {
            if mods.alt {
                split(s, place);
                return Hold::Spent;
            }
            let (contour, segment) = (place.contour, place.segment);
            if clicks == 2 {
                editing.focus = Focus::Segment(contour, segment);
                straighten(s);
                return Hold::Spent;
            }
            let ends = segment_ends(s, contour, segment);
            let Some(editing) = &mut s.editing else {
                return Hold::Spent;
            };
            if mods.shift {
                editing.points.extend(ends);
                editing.focus = Focus::Points;
                crate::inspector::refresh(s);
                return Hold::Spent;
            }
            editing.choose(ends);
            editing.focus = Focus::Segment(contour, segment);
            Hold::Bend(place)
        }
        None => Hold::Marquee {
            keep: if mods.shift {
                editing.points.clone()
            } else {
                BTreeSet::new()
            },
            to: world,
        },
    };
    crate::inspector::refresh(s);
    hold
}

fn segment_ends(s: &Ink, contour: usize, segment: usize) -> Vec<PointRef> {
    let count = edited(s, s.shown())
        .as_deref()
        .and_then(|node| node.path.contours.get(contour))
        .map_or(0, |contour| contour.anchors.len());
    [segment, segment + 1]
        .into_iter()
        .filter(|_| count > 0)
        .map(|index| PointRef {
            contour,
            index: index % count,
        })
        .collect()
}

fn snap(at: Point, targets: impl Iterator<Item = Point>, zoom: f32) -> Point {
    let mut hit = at;
    let mut reach = [6. / zoom; 2];
    for candidate in targets {
        let dx = (candidate.x - at.x).abs();
        let dy = (candidate.y - at.y).abs();
        if dx < reach[0] {
            hit.x = candidate.x;
            reach[0] = dx;
        }
        if dy < reach[1] {
            hit.y = candidate.y;
            reach[1] = dy;
        }
    }
    hit
}

fn moved(s: &mut Ink, at: [f32; 2], mods: Mods, now: f64, pressure: Option<f32>) {
    let world = s.view.to_world(at);
    let start = s.ext.shapes.grip.start;
    let mut hold = std::mem::take(&mut s.ext.shapes.grip.hold);
    // Path coordinates are read from the committed layer, since a preview can move its box.
    let local = |s: &Ink, at: Point| {
        edited(s, s.committed()).map_or(at, |node| to_path(s.committed(), &node, at))
    };
    let mut by = sub(local(s, world), local(s, start));
    match &mut hold {
        Hold::Idle | Hold::Spent => {}
        Hold::Pen => pen::pull(s, world),
        Hold::Pencil(stroke) => stroke.push(world, now, pressure),
        Hold::Width(point) => thickness::drag(s, *point, at),
        Hold::Points {
            grabbed, points, ..
        } => {
            if mods.shift {
                // Straight across or down the canvas, however the path is turned.
                let mut along = sub(world, start);
                if along.x.abs() > along.y.abs() {
                    along.y = 0.;
                } else {
                    along.x = 0.;
                }
                let end = Point {
                    x: start.x + along.x,
                    y: start.y + along.y,
                };
                by = sub(local(s, end), local(s, start));
            }
            // A drag moves the anchor it started on, even one that Shift added a moment ago.
            if !points.contains(grabbed) {
                points.push(*grabbed);
            }
            if !mods.cmd
                && crate::theme::ink().wet.is_some()
                && settings::prefs().snap_layers
                && let Some(ref node) = edited(s, s.committed())
                && node.rotation == 0.
                && let Some(anchor) = node
                    .path
                    .contours
                    .get(grabbed.contour)
                    .and_then(|c| c.anchors.get(grabbed.index))
            {
                let selected = chosen(s);
                let shown = s.committed();
                let targets = every_point(node)
                    .filter(|(pt, ..)| !selected.contains(pt))
                    .map(|(_, _, a)| to_world(shown, node, a.position));
                let from = to_world(shown, node, anchor.position);
                let mut end = to_world(
                    shown,
                    node,
                    Point {
                        x: anchor.position.x + by.x,
                        y: anchor.position.y + by.y,
                    },
                );
                let hit = snap(end, targets, s.view.camera.zoom);
                let across = (end.x - from.x).abs() > (end.y - from.y).abs();
                if !mods.shift || across {
                    end.x = hit.x;
                }
                if !mods.shift || !across {
                    end.y = hit.y;
                }
                by = sub(local(s, end), anchor.position);
            }
            let points = points.clone();
            let operation = if mods.alt {
                Operation::Duplicate { points, by }
            } else {
                Operation::Move { points, by }
            };
            preview(s, &operation);
        }
        Hold::Handle(point, side) => drag_handle(s, *point, *side, local(s, world), mods.alt),
        Hold::Pull(point) => {
            let operation = Operation::Pull {
                contour: point.contour,
                index: point.index,
                to: local(s, world),
            };
            preview(s, &operation);
        }
        Hold::Bend(place) => {
            let operation = Operation::Bend {
                contour: place.contour,
                segment: place.segment,
                t: place.t,
                by,
                keep_neighbors: mods.cmd,
            };
            preview(s, &operation);
        }
        Hold::Marquee { keep, to } => {
            *to = world;
            let area = from_corners(start, world);
            let shown = s.shown();
            let inside: Vec<_> = edited(s, shown)
                .into_iter()
                .flat_map(|node| {
                    every_point(&node)
                        .filter(|(.., anchor)| {
                            contains(area, to_world(shown, &node, anchor.position))
                        })
                        .map(|(at, ..)| at)
                        .collect::<Vec<_>>()
                })
                .chain(keep.iter().copied())
                .collect();
            if let Some(editing) = &mut s.editing {
                editing.choose(inside);
            }
            crate::inspector::refresh(s);
        }
        Hold::Knife { to } => *to = world,
        Hold::Shape(grip) => shapes::drag(s, grip, start, world, mods),
    }
    s.ext.shapes.grip.hold = hold;
}

/// Moves one handle. A smooth anchor turns the other one with it unless `apart` breaks them.
fn drag_handle(s: &mut Ink, point: PointRef, side: Side, to: Point, apart: bool) {
    let Some(id) = s.editing.as_ref().map(|e| e.id.clone()) else {
        return;
    };
    let PointRef { contour, index } = point;
    let smooth = apart.then_some(PathEdit::Smooth {
        contour,
        index,
        smooth: false,
    });
    let handle = PathEdit::Handle {
        contour,
        index,
        incoming: side == Side::Incoming,
        position: Some(to),
    };
    let commands = smooth
        .into_iter()
        .chain([handle])
        .map(|edit| Command::EditPath {
            id: id.clone(),
            edit,
        })
        .collect();
    s.preview(editing_commands(s, &id, commands));
}

fn release(s: &mut Ink, at: [f32; 2], mods: Mods, now: f64) {
    let Grip {
        hold,
        base,
        start,
        dragged,
        live,
    } = std::mem::take(&mut s.ext.shapes.grip);
    let commands = s.take_preview();
    let label = match &hold {
        Hold::Points { .. } if mods.alt => "Duplicate anchors",
        Hold::Points { .. } => "Move anchors",
        Hold::Handle(..) => "Bend path",
        Hold::Width(_) => "Change path thickness",
        Hold::Pull(_) => "Pull handles",
        Hold::Bend(_) => "Bend segment",
        _ => "Edit path",
    };
    match hold {
        Hold::Idle | Hold::Spent | Hold::Pen => {}
        Hold::Pencil(stroke) if s.tool == Tool::Pen && stroke.is_tap(now) => {
            pen::down(s, start);
        }
        Hold::Pencil(stroke) => stroke.finish(s, now),
        Hold::Width(_) => {
            if dragged {
                s.apply_from(base, label, commands);
            }
        }
        Hold::Shape(grip) => {
            if dragged {
                shapes::release(s, &grip, base, commands);
            }
        }
        Hold::Knife { .. } => {
            let end = s.view.to_world(at);
            let operation = if dragged {
                edited(s, s.committed()).map(|node| Operation::Slice {
                    from: to_path(s.committed(), &node, start),
                    to: to_path(s.committed(), &node, end),
                })
            } else {
                nearest(s, at).map(|place| Operation::Cut {
                    contour: place.contour,
                    segment: place.segment,
                    t: place.t,
                })
            };
            if let Some(operation) = operation {
                operate(s, "Cut path", &operation);
            }
        }
        Hold::Marquee { keep, .. } if !dragged => {
            let Some(editing) = &mut s.editing else {
                return;
            };
            if keep.is_empty() && editing.points.is_empty() {
                s.editing = None;
            } else {
                editing.choose(keep);
            }
            crate::inspector::refresh(s);
        }
        Hold::Marquee { .. } => {}
        Hold::Points {
            grabbed, release, ..
        } if !dragged => {
            if let Some(editing) = &mut s.editing {
                match release {
                    Release::Keep => {}
                    Release::Only => editing.choose([grabbed]),
                    Release::Drop => {
                        editing.points.remove(&grabbed);
                    }
                }
            }
            crate::inspector::refresh(s);
        }
        Hold::Handle(point, side) if !dragged && mods.alt => {
            if let Some(editing) = &mut s.editing {
                editing.choose([point]);
                editing.focus = Focus::Handle(point, side);
            }
            delete_anchor(s);
        }
        Hold::Pull(point) if !dragged => {
            // A press without a drag takes the handles off.
            let points = vec![point];
            let smooth = false;
            operate(s, "Sharpen anchors", &Operation::Smooth { points, smooth });
        }
        Hold::Handle(..) | Hold::Pull(_) | Hold::Bend(_) | Hold::Points { .. } => {
            let focus = s.editing.as_ref().map(|editing| editing.focus);
            if s.apply_from(base, label, commands)
                && let Some(editing) = &mut s.editing
            {
                if let Some(points) = live {
                    editing.choose(points);
                }
                // Bends and handle moves keep every number, so the same part stays selected.
                if let (Some(focus), true) = (focus, matches!(label, "Bend path" | "Bend segment"))
                {
                    editing.focus = focus;
                }
            }
            crate::inspector::refresh(s);
        }
    }
}

// Hovering

/// Follows the pointer between presses. True when the overlay has to be drawn again.
pub fn hover(s: &mut Ink, at: [f32; 2]) -> bool {
    if let Some(pen) = &mut s.pen {
        pen.hover = Some(pen::next(pen, s.view.to_world(at), s.view.camera.zoom));
        return true;
    }
    if s.editing.is_none() {
        return false;
    }
    let next = match hit(s, at) {
        Some(Part::Segment(place)) => Some(place),
        _ => None,
    };
    let Some(editing) = &mut s.editing else {
        return false;
    };
    let changed = editing.hover != next;
    editing.hover = next;
    changed
}

/// The pointer over a path being edited or a handle on the selection.
pub fn cursor(s: &Ink, at: [f32; 2]) -> Option<Cursor> {
    if s.tool == Tool::Pen {
        let adds = s.pen.is_none() && matches!(hit(s, at), Some(Part::Segment(_)));
        return Some(if adds {
            Cursor::Copy
        } else {
            Cursor::Crosshair
        });
    }
    if is_cutting(s) {
        return Some(Cursor::Crosshair);
    }
    if s.editing.is_some() {
        return hit(s, at).map(|_| Cursor::Pointer);
    }
    shapes::hit(s, at).map(|_| Cursor::Pointer)
}

// Keys

/// Keys for drawing and editing a path. True when the key was for one of them.
pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if is_dragging(s) {
        if e.key == Key::Escape {
            cancel(s);
        }
        // Nothing else may change the document under a held press.
        return !matches!(&e.key, Key::Text(text) if text == " ");
    }
    if s.pen.is_some() {
        match e.key {
            Key::Escape | Key::Enter => finish(s),
            Key::Delete | Key::Backspace => pen::back(s),
            _ => return false,
        }
        return true;
    }
    if s.editing.is_none() {
        return false;
    }
    if settings::MAC && rune::Chord::new(rune::ChordKey::Char('x')).matches_tx(e, tx) {
        set_cutting(s, true);
        return true;
    }
    if settings::MAC && rune::Chord::new(rune::ChordKey::Char('v')).matches_tx(e, tx) {
        set_cutting(s, false);
        return true;
    }
    if s.tool == Tool::Pen {
        return false;
    }
    let some = s.editing.as_ref().is_some_and(|e| !e.points.is_empty());
    match &e.key {
        Key::Escape if is_cutting(s) => set_cutting(s, false),
        Key::Escape => {
            if let Some(editing) = &mut s.editing {
                if editing.points.is_empty() {
                    s.editing = None;
                } else {
                    editing.choose([]);
                }
            }
            crate::inspector::refresh(s);
        }
        Key::Enter => {
            s.editing = None;
            crate::inspector::refresh(s);
        }
        Key::Delete | Key::Backspace => return delete_anchor(s),
        Key::Left | Key::Right | Key::Up | Key::Down if some && !e.mods.cmd && !e.mods.alt => {
            nudge(s, &e.key, e.mods.shift);
        }
        Key::Command('a') if !e.mods.shift && !e.mods.alt => select_all(s),
        Key::Command('d') if some && !e.mods.shift && !e.mods.alt => duplicate_points(s),
        Key::Command('j') if !e.mods.shift && !e.mods.alt => join(s),
        Key::Text(text) if text.eq_ignore_ascii_case("c") && !e.mods.cmd && !e.mods.alt => {
            let on = !is_cutting(s);
            set_cutting(s, on);
        }
        _ => return false,
    }
    true
}

fn nudge(s: &mut Ink, key: &Key, large: bool) {
    let step = settings::nudge_step(large);
    let (x, y) = match key {
        Key::Left => (-step, 0.),
        Key::Right => (step, 0.),
        Key::Up => (0., -step),
        _ => (0., step),
    };
    let shown = s.committed();
    let Some(node) = edited(s, shown) else {
        return;
    };
    let origin = to_path(shown, &node, Point::default());
    let by = sub(to_path(shown, &node, Point { x, y }), origin);
    let points = points(s);
    operate(s, "Move anchors", &Operation::Move { points, by });
}
