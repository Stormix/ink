//! Handles on the selected shape: corner radii, polygon rounding and arcs.

use ink_model::{ArcShape, Command, Kind, Node, Point, Rect};
use rune::{Mods, Shape};
use serde_json::json;

use super::{set_radius, shape_patch, simplest, text_path, turned};
use crate::{
    path, settings,
    state::{Ink, Tool, patch},
    theme::ink,
};

const REACH: f32 = 7.;
/// Distance of a radius handle from a square corner, on screen.
const INSET: f32 = 14.;
/// Shapes smaller than this on screen have no room for handles.
const ROOM: f32 = 56.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// A corner of a box, clockwise from the top left.
    Corner(usize),
    /// The rounding of a polygon, from its top corner.
    Polygon,
    ArcStart,
    /// The far end of an arc, with the sweep it had last, so it can go past half a turn.
    ArcEnd(f32),
    ArcInner,
    /// Where text sits along its path.
    TextSlide,
}

/// The layer whose handles are shown.
fn target(s: &Ink) -> Option<(&Node, Rect)> {
    if s.tool != Tool::Select
        || s.editing.is_some()
        || s.writing.is_some()
        || crate::appearance::active(s)
    {
        return None;
    }
    let shown = s.shown();
    let id = s.single().filter(|id| !shown.is_locked(id))?;
    let node = shown.node(id)?;
    let size = shown.local(id)?;
    let zoom = s.view.camera.zoom;
    // A curve can be flat and still have room along it.
    let room = if node.text_path().is_some() {
        size.width.max(size.height)
    } else {
        size.width.min(size.height)
    };
    let fits = room * zoom >= ROOM;
    (fits && shown.item(id)?.visible).then_some((node, size))
}

/// Where each handle is in the layer's own space.
fn places(node: &Node, size: Rect, zoom: f32) -> Vec<(Grip, Point)> {
    let (w, h) = (size.width, size.height);
    let inset = INSET / zoom;
    match node.kind {
        Kind::Rectangle if node.shape.polygon.is_some() => {
            let y = node.radius.clamp(inset.min(h / 2.), (h / 2.).max(inset));
            vec![(Grip::Polygon, Point { x: w / 2., y })]
        }
        Kind::Rectangle | Kind::Frame => {
            let radii = ink_paths::radii(node, w, h);
            let limit = w.min(h) / 2.;
            [
                (0., 0., 1., 1.),
                (w, 0., -1., 1.),
                (w, h, -1., -1.),
                (0., h, 1., -1.),
            ]
            .into_iter()
            .zip(radii)
            .enumerate()
            .map(|(index, ((x, y, right, down), radius))| {
                let away = radius.max(inset).min(limit);
                let at = Point {
                    x: x + right * away,
                    y: y + down * away,
                };
                (Grip::Corner(index), at)
            })
            .collect()
        }
        Kind::Ellipse => {
            let arc = node.shape.arc.unwrap_or_default();
            let at = |degrees: f32, scale: f32| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                Point {
                    x: w / 2. * (1. + cos * scale),
                    y: h / 2. * (1. + sin * scale),
                }
            };
            // The ends sit halfway across the band, clear of the resize handles on the rim.
            let band = (1. + arc.inner.min(0.99)) / 2.;
            let band = if arc.inner > 0. { band } else { 0.8 };
            let mut out = vec![(Grip::ArcEnd(arc.sweep), at(arc.start + arc.sweep, band))];
            if arc.sweep.abs() < 360. {
                out.push((Grip::ArcStart, at(arc.start, band)));
            }
            if node.shape.arc.is_some() {
                out.push((Grip::ArcInner, at(arc.start + arc.sweep / 2., arc.inner)));
            }
            out
        }
        Kind::Text => text_path::handle(node, size, zoom)
            .map(|at| (Grip::TextSlide, at))
            .into_iter()
            .collect(),
        _ => vec![],
    }
}

fn on_screen(s: &Ink) -> Vec<(Grip, [f32; 2])> {
    let Some((node, size)) = target(s) else {
        return vec![];
    };
    let world = s.shown().world(&node.id);
    places(node, size, s.view.camera.zoom)
        .into_iter()
        .map(|(grip, at)| (grip, s.view.to_screen(world.apply(at))))
        .collect()
}

pub fn hit(s: &Ink, at: [f32; 2]) -> Option<Grip> {
    on_screen(s)
        .into_iter()
        .map(|(grip, [x, y])| (grip, (x - at[0]).hypot(y - at[1])))
        .filter(|(_, away)| *away <= REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(grip, _)| grip)
}

pub fn overlay(s: &Ink, mut shape: Shape) -> Shape {
    shape = text_path::overlay(s, shape);
    let holding = match &s.ext.shapes.grip.hold {
        path::Hold::Shape(grip) => Some(*grip),
        // Any other gesture is about the whole layer.
        _ if !matches!(s.gesture, crate::canvas::Gesture::Idle) => return shape,
        _ => None,
    };
    let ink = ink();
    for (grip, at) in on_screen(s) {
        let held = holding.is_some_and(|held| {
            if ink.wet.is_some() && matches!(grip, Grip::Corner(_)) {
                held == grip
            } else {
                std::mem::discriminant(&held) == std::mem::discriminant(&grip)
            }
        });
        if let Some(wet) = ink.wet {
            let colors = if held {
                [wet.blue, ink.handle]
            } else {
                [ink.handle, wet.blue]
            };
            shape =
                crate::overlay::handle(shape, at, if held { 8. } else { 6. }, true, 1.5, colors);
            continue;
        }
        let fill = if held { ink.selection } else { ink.handle };
        shape = path::dot(shape, at, 6., fill, ink.selection);
    }
    shape
}

pub fn drag(s: &mut Ink, grip: &mut Grip, start: Point, to: Point, mods: Mods) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    let shown = s.committed();
    let (Some(node), Some(size)) = (shown.node(&id), shown.local(&id)) else {
        return;
    };
    let into = shown.world(&id).inverse();
    let (from, at) = (into.apply(start), into.apply(to));
    let whole = settings::prefs().snap_pixels && !mods.cmd;
    let tidy = |value: f32| if whole { value.round() } else { value };
    let (w, h) = (size.width, size.height);
    let fields = match grip {
        Grip::Corner(index) => {
            let radii = ink_paths::radii(node, w, h);
            let right = if matches!(index, 0 | 3) { 1. } else { -1. };
            let down = if matches!(index, 0 | 1) { 1. } else { -1. };
            let inwards = ((at.x - from.x) * right + (at.y - from.y) * down) / 2.;
            let radius = tidy((radii[*index] + inwards).clamp(0., w.min(h) / 2.));
            if mods.alt {
                let mut shape = node.shape.clone();
                let mut corners = radii;
                corners[*index] = radius;
                shape.corners = Some(corners);
                shape_patch(node, &shape)
            } else {
                set_radius(node, radius)
            }
        }
        Grip::Polygon => {
            let radius = node.radius + at.y - from.y;
            patch([("radius", json!(tidy(radius.clamp(0., w.min(h)))))])
        }
        Grip::TextSlide => {
            let Some(fields) = text_path::slide(node, size, [from, at], mods.shift) else {
                return;
            };
            fields
        }
        Grip::ArcStart | Grip::ArcEnd(_) | Grip::ArcInner => {
            let mut shape = node.shape.clone();
            let arc = shape.arc.unwrap_or_default();
            let x = (at.x - w / 2.) / (w / 2.).max(0.01);
            let y = (at.y - h / 2.) / (h / 2.).max(0.01);
            let step = if mods.shift { 15. } else { 1. };
            let angle = (y.atan2(x).to_degrees() / step).round() * step;
            shape.arc = simplest(match grip {
                Grip::ArcInner => {
                    let inner = (x.hypot(y) * 100.).round() / 100.;
                    ArcShape {
                        // Close to the middle means no hole at all.
                        inner: if inner < 0.04 { 0. } else { inner.min(0.99) },
                        ..arc
                    }
                }
                Grip::ArcEnd(last) => {
                    // The nearest way round to the last sweep, so passing the start keeps going.
                    let sweep = *last + turned(angle - arc.start - *last);
                    *last = sweep.clamp(-360., 360.);
                    ArcShape {
                        sweep: *last,
                        ..arc
                    }
                }
                _ => {
                    let sweep = (arc.sweep - turned(angle - arc.start)).clamp(-360., 360.);
                    ArcShape {
                        start: turned(angle),
                        sweep,
                        ..arc
                    }
                }
            });
            shape_patch(node, &shape)
        }
    };
    let commands = s.set(&id, fields);
    s.preview(commands);
}

pub fn release(s: &mut Ink, grip: &Grip, base: u64, commands: Vec<Command>) {
    let label = match grip {
        Grip::Corner(_) | Grip::Polygon => "Round corners",
        Grip::ArcStart | Grip::ArcEnd(_) | Grip::ArcInner => "Change arc",
        Grip::TextSlide => "Slide text",
    };
    s.apply_from(base, label, commands);
}
