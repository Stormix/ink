//! Handles on the canvas for gradients, meshes and cropped images.

use ink_model::{GradientShape, Mesh, MeshPoint, Point, Rect, Source};
use rune::{Color, Drag, Mods, Phase, PointerButton, Shape, Tx};

use super::{
    action, crop,
    field::turn,
    gradients, model,
    paints::{add_stop, move_stop},
    send,
    shaders::Target,
    stack::{Spot, edit_paint, size},
};
use crate::{
    geometry::{Transform, contains, corners, distance, point, sub},
    inspector,
    state::{self, Ink},
    theme::ink,
};

const REACH: f32 = 8.;
/// How far past a handle a press turns the gradient instead of stretching it.
const TURN_REACH: f32 = 20.;
/// How far beside the line a gradient's stops sit, clear of the handles at its ends.
const STOP_SHIFT: f32 = 15.;
const SLOP: f32 = 3.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Gradient,
    Mesh,
    Crop,
    /// Turning a 3D model.
    Model,
    Uniform(usize),
}

impl Mode {
    pub fn of(source: &Source) -> Option<Self> {
        match source {
            Source::Gradient { .. } => Some(Self::Gradient),
            Source::Mesh { .. } => Some(Self::Mesh),
            Source::Image { .. } => Some(Self::Crop),
            Source::Model { .. } => Some(Self::Model),
            Source::Solid { .. } | Source::Shader { .. } => None,
        }
    }
}

/// Which paint of which layer has handles on the canvas.
#[derive(Clone, Debug)]
pub struct Tool {
    id: String,
    pub target: Target,
    pub mode: Mode,
    /// The selected mesh vertex or free point.
    vertex: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Left,
    Right,
    Up,
    Down,
}

const WAYS: [Way; 4] = [Way::Left, Way::Right, Way::Up, Way::Down];

#[derive(Clone, Copy, Debug)]
enum Part {
    From,
    To,
    Side,
    Turn,
    Stop(usize),
    /// Between stops, at this offset.
    Line(f32),
    Vertex(usize),
    /// A free point of a gradient.
    Spot(usize),
    Handle(usize, Way),
    Uniform,
    Picture,
    Corner(usize),
    /// The camera of a model, which Shift slides. The press decides, since letting go of Shift
    /// a moment before the button would otherwise turn the model instead.
    Camera {
        slides: bool,
    },
}

/// A handle being dragged.
pub struct Held {
    tool: Tool,
    part: Part,
    /// The paint when the drag began, and where it was pressed, in the layer's own space.
    source: Source,
    start: Point,
    /// The press itself changed something, so letting go commits even without a drag.
    changed: bool,
}

pub fn start(s: &mut Ink, spot: Spot, mode: Mode) {
    s.finish_drafts();
    // Handles belong to one layer.
    s.ext.appearance.tool = s.single().map(|id| Tool {
        id: id.into(),
        target: Target::Paint(spot),
        mode,
        vertex: None,
    });
}

/// The tool in use, while its layer is still selected and painted that way.
pub fn current(s: &Ink) -> Option<&Tool> {
    let tool = s.ext.appearance.tool.as_ref()?;
    let usable = s.single() == Some(tool.id.as_str())
        && s.tool == state::Tool::Select
        && s.editing.is_none()
        && s.writing.is_none()
        && !s.shown().is_locked(&tool.id);
    if !usable {
        return None;
    }
    let source = tool.target.source(s.shown(), &tool.id)?;
    if matches!(tool.mode, Mode::Uniform(_)) {
        uniform_point(&source, tool.mode)?;
        return Some(tool);
    }
    (Mode::of(&source) == Some(tool.mode)).then_some(tool)
}

pub fn vertex(s: &Ink, spot: Spot) -> Option<usize> {
    current(s)
        .filter(|tool| tool.target == Target::Paint(spot))?
        .vertex
}

pub fn select_vertex(s: &mut Ink, vertex: Option<usize>) {
    if let Some(tool) = &mut s.ext.appearance.tool {
        tool.vertex = vertex;
    }
}

// Geometry in the layer's own space

fn add(a: Point, b: Point) -> Point {
    point(a.x + b.x, a.y + b.y)
}

fn times(a: Point, by: f32) -> Point {
    point(a.x * by, a.y * by)
}

fn dot(a: Point, b: Point) -> f32 {
    a.x * b.x + a.y * b.y
}

fn length(a: Point) -> f32 {
    a.x.hypot(a.y)
}

/// A quarter turn clockwise.
fn beside(a: Point) -> Point {
    point(-a.y, a.x)
}

fn spread(p: Point, [width, height]: [f32; 2]) -> Point {
    point(p.x * width, p.y * height)
}

fn shrink(p: Point, [width, height]: [f32; 2]) -> Point {
    point(p.x / width.max(1e-3), p.y / height.max(1e-3))
}

/// A gradient's points in the layer's own space.
struct Line {
    shape: GradientShape,
    from: Point,
    to: Point,
    side: Point,
}

impl Line {
    fn of(source: &Source, size: [f32; 2]) -> Option<Self> {
        let Source::Gradient {
            shape,
            from,
            to,
            side,
            ..
        } = source
        else {
            return None;
        };
        Some(Self {
            shape: *shape,
            from: spread(*from, size),
            to: spread(*to, size),
            side: spread(*side, size),
        })
    }

    fn store(&self, source: &mut Source, size: [f32; 2]) {
        if let Source::Gradient { from, to, side, .. } = source {
            *from = shrink(self.from, size);
            *to = shrink(self.to, size);
            *side = shrink(self.side, size);
        }
    }

    fn at(&self, offset: f32) -> Point {
        let along = sub(self.to, self.from);
        if self.shape != GradientShape::Angular {
            return add(self.from, times(along, offset));
        }
        let (sin, cos) = (offset * std::f32::consts::TAU).sin_cos();
        let side = sub(self.side, self.from);
        add(self.from, add(times(along, cos), times(side, sin)))
    }

    fn offset(&self, at: Point) -> f32 {
        let along = sub(self.to, self.from);
        let away = sub(at, self.from);
        if self.shape != GradientShape::Angular {
            return (dot(away, along) / dot(along, along).max(1e-6)).clamp(0., 1.);
        }
        let side = sub(self.side, self.from);
        let area = along.x * side.y - along.y * side.x;
        if area.abs() < 1e-6 {
            return 0.;
        }
        let a = (away.x * side.y - away.y * side.x) / area;
        let b = (along.x * away.y - along.y * away.x) / area;
        (b.atan2(a) / std::f32::consts::TAU).rem_euclid(1.)
    }

    /// Width against length. Negative when the side lies counterclockwise.
    fn ratio(&self) -> f32 {
        let along = sub(self.to, self.from);
        let side = sub(self.side, self.from);
        dot(side, beside(along)) / dot(along, along).max(1e-6)
    }

    fn square(&mut self, ratio: f32) {
        let ratio = if ratio.abs() < 0.01 { 0.01 } else { ratio };
        let along = sub(self.to, self.from);
        self.side = add(self.from, times(beside(along), ratio));
    }

    /// The curve stops lie on.
    fn track(&self) -> Vec<Point> {
        let steps = if self.shape == GradientShape::Angular {
            64
        } else {
            1
        };
        (0..=steps)
            .map(|i| self.at(i as f32 / steps as f32))
            .collect()
    }
}

fn neighbour(mesh: &Mesh, vertex: usize, way: Way) -> Option<usize> {
    let across = mesh.columns as usize + 1;
    let (column, row) = (vertex % across, vertex / across);
    match way {
        Way::Left => column.checked_sub(1).map(|_| vertex - 1),
        Way::Right => (column + 1 < across).then(|| vertex + 1),
        Way::Up => row.checked_sub(1).map(|_| vertex - across),
        Way::Down => (row < mesh.rows as usize).then(|| vertex + across),
    }
}

fn slot(vertex: &mut MeshPoint, way: Way) -> &mut Option<Point> {
    match way {
        Way::Left => &mut vertex.left,
        Way::Right => &mut vertex.right,
        Way::Up => &mut vertex.up,
        Way::Down => &mut vertex.down,
    }
}

fn opposite(way: Way) -> Way {
    match way {
        Way::Left => Way::Right,
        Way::Right => Way::Left,
        Way::Up => Way::Down,
        Way::Down => Way::Up,
    }
}

/// Where a vertex's handle is, or would be on a straight edge. `None` at the border.
fn handle(mesh: &Mesh, vertex: usize, way: Way) -> Option<Point> {
    let own = mesh.points.get(vertex)?;
    let other = mesh.points.get(neighbour(mesh, vertex, way)?)?;
    let set = match way {
        Way::Left => own.left,
        Way::Right => own.right,
        Way::Up => own.up,
        Way::Down => own.down,
    };
    let towards = sub(other.position, own.position);
    Some(set.unwrap_or(add(own.position, times(towards, 1. / 3.))))
}

/// The curve from a vertex to its neighbour, in fractions of the box.
fn edge(mesh: &Mesh, from: usize, way: Way) -> Option<[Point; 4]> {
    let to = neighbour(mesh, from, way)?;
    Some([
        mesh.points.get(from)?.position,
        handle(mesh, from, way)?,
        handle(mesh, to, opposite(way))?,
        mesh.points.get(to)?.position,
    ])
}

/// Straightens a vertex with curves, or gives a straight one smooth curves both ways.
fn toggle_smooth(mesh: &mut Mesh, vertex: usize) {
    let Some(own) = mesh.points.get(vertex) else {
        return;
    };
    let curved = [own.left, own.right, own.up, own.down]
        .iter()
        .any(Option::is_some);
    let position = own.position;
    let mut set = [None; 4];
    if !curved {
        for (index, way) in WAYS.into_iter().enumerate() {
            let near = |way| {
                neighbour(mesh, vertex, way).map_or(position, |other| mesh.points[other].position)
            };
            if neighbour(mesh, vertex, way).is_some() {
                let through = sub(near(way), near(opposite(way)));
                let ends = neighbour(mesh, vertex, opposite(way)).is_none();
                set[index] = Some(add(
                    position,
                    times(through, if ends { 1. / 3. } else { 1. / 6. }),
                ));
            }
        }
    }
    for (way, handle) in WAYS.into_iter().zip(set) {
        *slot(&mut mesh.points[vertex], way) = handle;
    }
}

// Pressing

/// Maps the layer's own space to the canvas.
struct Place<'a> {
    s: &'a Ink,
    world: Transform,
}

impl<'a> Place<'a> {
    fn new(s: &'a Ink, id: &str) -> Self {
        Self {
            s,
            world: s.shown().world(id),
        }
    }

    fn screen(&self, p: Point) -> [f32; 2] {
        self.s.view.to_screen(self.world.apply(p))
    }

    fn local(&self, at: [f32; 2]) -> Point {
        self.world.inverse().apply(self.s.view.to_world(at))
    }
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Where a stop's swatch is on screen: beside the line, or outside the ring.
fn stop_place(place: &Place, line: &Line, offset: f32) -> [f32; 2] {
    let at = place.screen(line.at(offset));
    let from = place.screen(line.from);
    let away = if line.shape == GradientShape::Angular {
        [at[0] - from[0], at[1] - from[1]]
    } else {
        let to = place.screen(line.to);
        [to[1] - from[1], from[0] - to[0]]
    };
    let far = away[0].hypot(away[1]).max(1e-3);
    [
        at[0] + away[0] / far * STOP_SHIFT,
        at[1] + away[1] / far * STOP_SHIFT,
    ]
}

pub fn point_toggle(s: &Ink, target: Target, index: usize, key: String) -> rune::El {
    let mode = Mode::Uniform(index);
    let active = current(s).is_some_and(|t| t.target == target && t.mode == mode);
    let button = crate::widgets::mini(
        key,
        &super::glyphs::HANDLES,
        "Edit on the canvas",
        move |s, _| {
            s.finish_drafts();
            s.ext.appearance.tool = if active {
                None
            } else {
                s.single().map(|id| Tool {
                    id: id.into(),
                    target,
                    mode,
                    vertex: None,
                })
            };
        },
    )
    .size(42., crate::widgets::CONTROL);
    button.fill(if active {
        ink().row
    } else {
        crate::theme::kit().c.bg_button_neutral
    })
}

fn uniform_point(source: &Source, mode: Mode) -> Option<(String, Point)> {
    let (Source::Shader { shader }, Mode::Uniform(index)) = (source, mode) else {
        return None;
    };
    let control = shader.controls().into_iter().nth(index)?;
    let ink_model::ShaderValue::Point([x, y]) = control.value else {
        return None;
    };
    Some((control.name, point(x, 1. - y)))
}

fn hit(s: &Ink, tool: &Tool, source: &Source, at: [f32; 2]) -> Option<Part> {
    let place = Place::new(s, &tool.id);
    let size = size(s.shown(), &tool.id);
    let near = |p: Point| apart(place.screen(p), at) <= REACH;
    match source {
        Source::Gradient { stops, .. } => {
            if let Some(points) = gradients::points(source) {
                let found = points.iter().rposition(|point| near(spread(*point, size)));
                return found.map(Part::Spot);
            }
            let line = Line::of(source, size)?;
            let on_stop = stops
                .iter()
                .rposition(|stop| apart(stop_place(&place, &line, stop.offset), at) <= REACH);
            if let Some(index) = on_stop {
                return Some(Part::Stop(index));
            }
            if near(line.to) {
                return Some(Part::To);
            }
            if near(line.from) {
                return Some(Part::From);
            }
            if line.shape != GradientShape::Linear && near(line.side) {
                return Some(Part::Side);
            }
            let local = place.local(at);
            let offset = line.offset(local);
            if apart(place.screen(line.at(offset)), at) <= REACH * 0.75 {
                return Some(Part::Line(offset));
            }
            let beyond = distance(line.from, local) > distance(line.from, line.to);
            let ring = apart(place.screen(line.to), at) <= TURN_REACH;
            (ring && beyond).then_some(Part::Turn)
        }
        Source::Mesh { mesh } => {
            if let Some(vertex) = tool.vertex {
                let on_handle = WAYS
                    .into_iter()
                    .find(|way| handle(mesh, vertex, *way).is_some_and(|p| near(spread(p, size))));
                if let Some(way) = on_handle {
                    return Some(Part::Handle(vertex, way));
                }
            }
            mesh.points
                .iter()
                .position(|vertex| near(spread(vertex.position, size)))
                .map(Part::Vertex)
        }
        Source::Model { .. } => is_over(s, at).then_some(Part::Camera { slides: false }),
        Source::Image { .. } => {
            let picture = crop::picture(s.shown(), source, size)?;
            if let Some(index) = corners(picture).into_iter().position(near) {
                return Some(Part::Corner(index));
            }
            let whole = Rect {
                x: 0.,
                y: 0.,
                width: size[0],
                height: size[1],
            };
            let local = place.local(at);
            (contains(picture, local) || contains(whole, local)).then_some(Part::Picture)
        }
        Source::Shader { .. } => {
            near(spread(uniform_point(source, tool.mode)?.1, size)).then_some(Part::Uniform)
        }
        Source::Solid { .. } => None,
    }
}

/// Whether a point on the canvas is in the box of the layer that has handles.
pub fn is_over(s: &Ink, at: [f32; 2]) -> bool {
    current(s).is_some_and(|tool| {
        let [width, height] = size(s.shown(), &tool.id);
        let at = Place::new(s, &tool.id).local(at);
        (0.0..=width).contains(&at.x) && (0.0..=height).contains(&at.y)
    })
}

/// Takes presses on the handles. True while the drag is ours.
pub fn pointer(s: &mut Ink, d: &mut Drag, tx: &mut Tx) -> bool {
    let at = [d.x, d.y];
    match d.phase {
        Phase::Down => {
            s.ext.appearance.drag = None;
            if tx.button() != PointerButton::Primary || current(s).is_none() {
                return false;
            }
            tx.blur();
            s.finish_drafts();
            s.cancel_preview();
            press(s, at, d.clicks, tx.mods())
        }
        phase => {
            let Some(held) = s.ext.appearance.drag.take() else {
                return false;
            };
            if phase == Phase::Up && d.cancelled() {
                s.cancel_preview();
                return true;
            }
            let still = d.dx.hypot(d.dy) < SLOP && !held.changed && !s.is_previewing();
            if !still {
                pull(s, &held, at, tx.mods(), phase == Phase::Up);
            } else if phase == Phase::Up {
                s.cancel_preview();
            }
            if phase != Phase::Up {
                s.ext.appearance.drag = Some(held);
            }
            true
        }
    }
}

fn press(s: &mut Ink, at: [f32; 2], clicks: u32, mods: Mods) -> bool {
    let Some(mut tool) = current(s).cloned() else {
        return false;
    };
    let Some(mut source) = tool.target.source(s.shown(), &tool.id) else {
        return false;
    };
    let Some(mut part) = hit(s, &tool, &source, at) else {
        // Anywhere else ends the edit and selects as usual.
        s.ext.appearance.tool = None;
        return false;
    };
    let mut changed = false;
    match part {
        Part::Camera { ref mut slides } => *slides = mods.shift,
        Part::Line(offset) => {
            if let Some(stops) = source.stops_mut() {
                part = Part::Stop(add_stop(stops, offset));
                changed = true;
            }
        }
        Part::Spot(point) => {
            tool.vertex = Some(point);
            s.ext.appearance.tool = Some(tool.clone());
        }
        Part::Vertex(vertex) => {
            tool.vertex = Some(vertex);
            s.ext.appearance.tool = Some(tool.clone());
            if clicks == 2
                && let Source::Mesh { mesh } = &mut source
            {
                toggle_smooth(mesh, vertex);
                changed = true;
            }
        }
        _ => {}
    }
    inspector::grab(s);
    let start = Place::new(s, &tool.id).local(at);
    s.ext.appearance.drag = Some(Held {
        tool,
        part,
        source,
        start,
        changed,
    });
    true
}

fn pull(s: &mut Ink, held: &Held, at: [f32; 2], mods: Mods, done: bool) {
    let tool = &held.tool;
    let size = size(s.committed(), &tool.id);
    let now = Place {
        s,
        world: s.committed().world(&tool.id),
    }
    .local(at);
    let mut source = held.source.clone();
    let by = sub(now, held.start);
    if let Some(picture) = crop::picture(s.committed(), &source, size) {
        let next = reframe(picture, held.part, size, now, by, mods.alt);
        crop::set(&mut source, next, size);
    }
    if let Part::Camera { slides } = held.part {
        model::drag(s.committed(), &mut source, [by.x, by.y], size, slides);
    }
    // A press that added something and never travelled keeps it where it was put.
    if length(by) * s.view.camera.zoom >= SLOP || !held.changed {
        change(&mut source, held, size, now, by, mods);
    }
    let ids = [tool.id.clone()];
    if let Some((name, initial)) = uniform_point(&held.source, tool.mode) {
        let p = add(initial, shrink(by, size));
        let commands = tool.target.edit(s, &ids, |shader| {
            shader.set_uniform(&name, serde_json::json!([p.x, 1. - p.y]))
        });
        send(s, "Move shader point", commands, done);
        return;
    }
    let Target::Paint(spot) = tool.target else {
        return;
    };
    let commands = edit_paint(s, &ids, spot, |paint, _| {
        // Someone else may have replaced the paint meanwhile.
        let same = Mode::of(&paint.source) == Some(tool.mode);
        if same {
            paint.source.clone_from(&source);
        }
        same
    });
    let label = match tool.mode {
        Mode::Crop => "Crop image",
        _ => action(spot.stack),
    };
    send(s, label, commands, done);
}

/// Snaps a direction to steps of 15 degrees.
fn snapped(away: Point) -> Point {
    let step = 15f32.to_radians();
    let angle = (away.y.atan2(away.x) / step).round() * step;
    let far = length(away);
    point(angle.cos() * far, angle.sin() * far)
}

fn change(source: &mut Source, held: &Held, size: [f32; 2], now: Point, by: Point, mods: Mods) {
    match held.part {
        Part::From | Part::To | Part::Side | Part::Turn => {
            let Some(mut line) = Line::of(source, size) else {
                return;
            };
            let ratio = line.ratio();
            match held.part {
                Part::From if line.shape == GradientShape::Linear => {
                    let mut away = sub(now, line.to);
                    if mods.shift {
                        away = snapped(away);
                    }
                    line.from = add(line.to, away);
                }
                Part::From => {
                    line.from = add(line.from, by);
                    line.to = add(line.to, by);
                    line.side = add(line.side, by);
                    return line.store(source, size);
                }
                Part::To => {
                    let mut away = sub(now, line.from);
                    if mods.shift {
                        away = snapped(away);
                    }
                    line.to = add(line.from, away);
                }
                Part::Side => {
                    let along = sub(line.to, line.from);
                    let reach =
                        dot(sub(now, line.from), beside(along)) / dot(along, along).max(1e-6);
                    line.square(reach);
                    return line.store(source, size);
                }
                _ => {
                    let pivot = if line.shape == GradientShape::Linear {
                        line.at(0.5)
                    } else {
                        line.from
                    };
                    let angle = |p: Point| {
                        let away = sub(p, pivot);
                        away.y.atan2(away.x).to_degrees()
                    };
                    let mut degrees = angle(now) - angle(held.start);
                    if mods.shift {
                        degrees = (degrees / 15.).round() * 15.;
                    }
                    return turn(source, size, degrees);
                }
            }
            // A line without length has no direction to draw along.
            if distance(line.from, line.to) >= 0.5 {
                line.square(ratio);
                line.store(source, size);
            }
        }
        Part::Stop(index) => {
            let offset = Line::of(source, size).map_or(0., |line| line.offset(now));
            if let Some(stops) = source.stops_mut() {
                move_stop(stops, index, offset);
            }
        }
        Part::Spot(index) => {
            let point = gradients::points_mut(source).and_then(|points| points.get_mut(index));
            if let Some(point) = point {
                *point = add(*point, shrink(by, size));
            }
        }
        Part::Vertex(vertex) => {
            let Source::Mesh { mesh } = source else {
                return;
            };
            let Some(own) = mesh.points.get_mut(vertex) else {
                return;
            };
            let by = shrink(by, size);
            own.position = add(own.position, by);
            for way in WAYS {
                let handle = slot(own, way);
                *handle = handle.map(|handle| add(handle, by));
            }
        }
        Part::Handle(vertex, way) => {
            let Source::Mesh { mesh } = source else {
                return;
            };
            let other = handle(mesh, vertex, opposite(way));
            let Some(own) = mesh.points.get_mut(vertex) else {
                return;
            };
            *slot(own, way) = Some(shrink(now, size));
            if let Some(other) = other.filter(|_| !mods.alt) {
                // The far side keeps its length and lines up, so the curve stays smooth.
                let middle = spread(own.position, size);
                let away = sub(middle, now);
                let far = distance(middle, spread(other, size));
                if length(away) > 1e-3 {
                    let place = add(middle, times(away, far / length(away)));
                    *slot(own, opposite(way)) = Some(shrink(place, size));
                }
            }
        }
        Part::Uniform | Part::Picture | Part::Corner(_) | Part::Line(_) | Part::Camera { .. } => {}
    }
}

/// Moves or scales a cropped picture from where it was when the drag began.
fn reframe(picture: Rect, part: Part, size: [f32; 2], now: Point, by: Point, free: bool) -> Rect {
    let [width, height] = size;
    match part {
        Part::Corner(index) => {
            let all = corners(picture);
            let (own, fixed) = (all[index], all[(index + 2) % 4]);
            let across = sub(own, fixed);
            let share = dot(sub(now, fixed), across) / dot(across, across).max(1e-6);
            let share = share.max(4. / picture.width.max(4.));
            Rect {
                x: fixed.x + (picture.x - fixed.x) * share,
                y: fixed.y + (picture.y - fixed.y) * share,
                width: picture.width * share,
                height: picture.height * share,
            }
        }
        _ => {
            // A picture that fills the box keeps filling it, unless Alt is held.
            let slide = |start: f32, by: f32, length: f32, side: f32| {
                let next = start + by;
                let covered = start <= 0.01 && start + length >= side - 0.01;
                if free || !covered {
                    next
                } else {
                    next.clamp((side - length).min(0.), 0.)
                }
            };
            Rect {
                x: slide(picture.x, by.x, picture.width, width),
                y: slide(picture.y, by.y, picture.height, height),
                ..picture
            }
        }
    }
}

// Drawing

pub fn knob(shape: Shape, at: [f32; 2], size: f32, round: bool, fill: Color, edge: Color) -> Shape {
    crate::overlay::handle(shape, at, size, round, 1.5, [fill, edge])
}

/// A line that shows on any artwork.
fn trace(shape: Shape, points: Vec<[f32; 2]>, width: f32) -> Shape {
    crate::overlay::stroke(shape, points, width, ink().selection)
}

fn paint_color(code: &str) -> Color {
    rune::color::hex(code).unwrap_or(ink().handle)
}

pub fn overlay(s: &Ink, shape: Shape) -> Shape {
    let Some(tool) = current(s) else {
        return shape;
    };
    let Some(source) = tool.target.source(s.shown(), &tool.id) else {
        return shape;
    };
    let place = Place::new(s, &tool.id);
    let size = size(s.shown(), &tool.id);
    match &source {
        Source::Gradient { stops, .. } => {
            if let Some(points) = gradients::points(&source) {
                let places = points.iter().map(|point| place.screen(spread(*point, size)));
                return points_overlay(shape, places.zip(stops), tool.vertex);
            }
            let Some(line) = Line::of(&source, size) else {
                return shape;
            };
            let shape = if gradients::kind(&source) == Some("diamond") {
                diamond_overlay(shape, &place, &line)
            } else {
                shape
            };
            gradient_overlay(shape, &place, &line, stops)
        }
        Source::Mesh { mesh } => mesh_overlay(shape, &place, mesh, size, tool.vertex),
        Source::Model { .. } => {
            let frame = Rect {
                width: size[0],
                height: size[1],
                ..Rect::default()
            };
            let [a, b, c, d] = corners(frame).map(|p| place.screen(p));
            shape.stroke(vec![a, b, c, d, a, b], 2., ink().selection)
        }
        Source::Image { .. } => match crop::picture(s.shown(), &source, size) {
            Some(picture) => crop_overlay(shape, &place, picture, size),
            None => shape,
        },
        Source::Shader { .. } => {
            if let Some((_, p)) = uniform_point(&source, tool.mode) {
                knob(
                    shape,
                    place.screen(spread(p, size)),
                    10.,
                    true,
                    ink().handle,
                    ink().selection,
                )
            } else {
                shape
            }
        }
        Source::Solid { .. } => shape,
    }
}

fn diamond_overlay(shape: Shape, place: &Place, line: &Line) -> Shape {
    let across = |corner: Point| sub(times(line.from, 2.), corner);
    let ring = [line.to, line.side, across(line.to), across(line.side), line.to];
    let ring = ring.into_iter().map(|p| place.screen(p)).collect();
    trace(shape, ring, 1.)
}

fn points_overlay<'a>(
    mut shape: Shape,
    points: impl Iterator<Item = ([f32; 2], &'a ink_model::Stop)>,
    selected: Option<usize>,
) -> Shape {
    let ink = ink();
    for (index, (at, stop)) in points.enumerate() {
        let (size, edge) = if selected == Some(index) {
            (11., ink.selection)
        } else {
            (9., ink.handle)
        };
        shape = knob(shape, at, size, true, paint_color(&stop.color), edge);
    }
    shape
}

fn gradient_overlay(
    mut shape: Shape,
    place: &Place,
    line: &Line,
    stops: &[ink_model::Stop],
) -> Shape {
    let ink = ink();
    let track = line.track().into_iter().map(|p| place.screen(p)).collect();
    shape = trace(shape, track, 1.5);
    let (from, to) = (place.screen(line.from), place.screen(line.to));
    if line.shape != GradientShape::Linear {
        let side = place.screen(line.side);
        shape = trace(shape, vec![from, side], 1.);
        if line.shape == GradientShape::Angular {
            shape = trace(shape, vec![from, to], 1.);
        }
        shape = knob(shape, side, 7., true, ink.handle, ink.selection);
    }
    shape = knob(shape, from, 8., true, ink.handle, ink.selection);
    shape = knob(shape, to, 8., false, ink.handle, ink.selection);
    for stop in stops {
        let at = stop_place(place, line, stop.offset);
        let on = place.screen(line.at(stop.offset));
        shape = crate::overlay::line(shape, on, at, 1., ink.selection);
        shape = knob(
            shape,
            at,
            10.,
            false,
            paint_color(&stop.color),
            ink.selection,
        );
        shape = shape.stroke(
            corners(Rect {
                x: at[0] - 5.,
                y: at[1] - 5.,
                width: 10.,
                height: 10.,
            })
            .into_iter()
            .chain([point(at[0] - 5., at[1] - 5.)])
            .map(|p| [p.x, p.y])
            .collect::<Vec<_>>(),
            1.,
            ink.handle,
        );
    }
    shape
}

fn mesh_overlay(
    mut shape: Shape,
    place: &Place,
    mesh: &Mesh,
    size: [f32; 2],
    selected: Option<usize>,
) -> Shape {
    let ink = ink();
    let screen = |p: Point| place.screen(spread(p, size));
    for vertex in 0..mesh.points.len() {
        for way in [Way::Right, Way::Down] {
            let Some(curve) = edge(mesh, vertex, way) else {
                continue;
            };
            let points = (0..=16)
                .map(|step| {
                    let t = step as f32 / 16.;
                    let u = 1. - t;
                    let weights = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
                    let parts = curve.iter().zip(weights);
                    screen(parts.fold(Point::default(), |sum, (p, w)| add(sum, times(*p, w))))
                })
                .collect();
            shape = trace(shape, points, 1.);
        }
    }
    if let Some(vertex) = selected {
        for way in WAYS {
            if let (Some(own), Some(handle)) = (mesh.points.get(vertex), handle(mesh, vertex, way))
            {
                let (own, handle) = (screen(own.position), screen(handle));
                shape = crate::overlay::line(shape, own, handle, 1., ink.selection);
                shape = knob(shape, handle, 5., true, ink.handle, ink.selection);
            }
        }
    }
    for (index, vertex) in mesh.points.iter().enumerate() {
        let at = screen(vertex.position);
        let edge = if selected == Some(index) {
            ink.selection
        } else {
            ink.handle
        };
        let size = if selected == Some(index) { 11. } else { 9. };
        shape = knob(shape, at, size, true, paint_color(&vertex.color), edge);
    }
    shape
}

fn crop_overlay(mut shape: Shape, place: &Place, picture: Rect, size: [f32; 2]) -> Shape {
    let ink = ink();
    let ring = |rect: Rect| corners(rect).map(|p| place.screen(p));
    let frame = Rect {
        x: 0.,
        y: 0.,
        width: size[0],
        height: size[1],
    };
    shape = crate::overlay::outline(shape, ring(picture), 1., ink.selection);
    shape = crate::overlay::outline(shape, ring(frame), 2., ink.selection);
    for third in [1. / 3., 2. / 3.] {
        let (x, y) = (size[0] * third, size[1] * third);
        for (a, b) in [
            (point(x, 0.), point(x, size[1])),
            (point(0., y), point(size[0], y)),
        ] {
            let faint = ink.handle.alpha(0.5);
            shape = crate::overlay::line(shape, place.screen(a), place.screen(b), 1., faint);
        }
    }
    for corner in corners(picture) {
        shape = knob(
            shape,
            place.screen(corner),
            8.,
            false,
            ink.handle,
            ink.selection,
        );
    }
    shape
}
