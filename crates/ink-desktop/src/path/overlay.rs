//! What path editing draws over the artwork.

use std::collections::BTreeSet;

use ink_model::{Anchor, Contour, PathData, Point};
use ink_paths::PointRef;
use rune::{Color, LineCap, Shape, StrokeStyle};

use super::{Editing, Focus, Hold, REACH, Side, chosen, edited, is_cutting, shows_handles, to_world};
use crate::{
    geometry::{corners, distance, from_corners, point},
    shapes,
    state::Ink,
    theme::ink,
};

const HAIR: f32 = 1.;
const CURVE: f32 = 1.5;

/// Draws the path being edited or drawn, and the handles of the selected shape.
pub fn overlay(s: &Ink, mut shape: Shape) -> Shape {
    if let Some(editing) = &s.editing {
        shape = path(s, editing, shape);
    }
    if let Some(pen) = &s.pen {
        shape = drawing(s, pen, shape);
    }
    shapes::overlay(s, shape)
}

fn path(s: &Ink, editing: &Editing, mut shape: Shape) -> Shape {
    let shown = s.shown();
    let Some(node) = edited(s, shown) else {
        return shape;
    };
    let ink = ink();
    let screen = |p: Point| s.view.to_screen(to_world(shown, node, p));
    let mapped = map(&node.path, |p| {
        let [x, y] = screen(p);
        point(x, y)
    });
    shape = curves(shape, &mapped, CURVE, ink.selection);

    let lit = match (editing.focus, editing.hover) {
        (Focus::Segment(contour, segment), _) => Some((contour, segment, CURVE * 2.)),
        (_, Some(place)) if !is_cutting(s) => Some((place.contour, place.segment, CURVE * 1.6)),
        _ => None,
    };
    if let Some((contour, index, width)) = lit
        && let Some(segment) = segment(&mapped, contour, index)
    {
        shape = curves(shape, &segment, width, ink.selection);
    }

    let handle = match editing.focus {
        Focus::Handle(at, side) => Some((at, side)),
        _ => None,
    };
    shape = anchors(shape, &mapped, &chosen(s), handle);

    if is_cutting(s)
        && let Some(place) = editing.hover
    {
        shape = dot(shape, screen(place.point), 7., ink.guide, ink.handle);
    }
    let grip = &s.ext.shapes.grip;
    match &grip.hold {
        Hold::Marquee { to, .. } if grip.dragged => {
            let area = from_corners(grip.start, *to);
            let mut outline = corners(area).map(|p| s.view.to_screen(p)).to_vec();
            outline.extend_from_within(..2);
            shape
                .rect(s.view.rect(area), ink.selection_fill)
                .stroke(outline, HAIR, ink.selection)
        }
        Hold::Knife { to } if grip.dragged => shape.line(
            s.view.to_screen(grip.start),
            s.view.to_screen(*to),
            CURVE,
            LineCap::Round,
            ink.guide,
        ),
        _ => shape,
    }
}

/// The contour being drawn, with the next segment following the pointer.
fn drawing(s: &Ink, pen: &super::Pen, shape: Shape) -> Shape {
    let placed = PathData {
        contours: vec![pen.contour.clone()],
    };
    let mut contour = pen.contour.clone();
    if let (Some(hover), false) = (pen.hover, matches!(s.ext.shapes.grip.hold, Hold::Pen)) {
        let closes = contour.anchors.len() > 1
            && distance(contour.anchors[0].position, hover) * s.view.camera.zoom <= REACH;
        if closes {
            contour.closed = true;
        } else {
            contour.anchors.push(Anchor {
                position: hover,
                ..Anchor::default()
            });
        }
    }
    let screen = |p: Point| {
        let [x, y] = s.view.to_screen(p);
        point(x, y)
    };
    let ahead = PathData {
        contours: vec![contour],
    };
    let shape = curves(shape, &map(&ahead, screen), CURVE, ink().selection);
    let last = pen
        .contour
        .anchors
        .len()
        .checked_sub(1)
        .map(|index| PointRef { contour: 0, index });
    anchors(shape, &map(&placed, screen), &last.into_iter().collect(), None)
}

fn map(path: &PathData, to: impl Fn(Point) -> Point) -> PathData {
    let anchor = |a: &Anchor| Anchor {
        position: to(a.position),
        incoming: a.incoming.map(&to),
        outgoing: a.outgoing.map(&to),
        smooth: a.smooth,
    };
    PathData {
        contours: path
            .contours
            .iter()
            .map(|contour| Contour {
                anchors: contour.anchors.iter().map(anchor).collect(),
                closed: contour.closed,
            })
            .collect(),
    }
}

/// One segment as a path of its own.
fn segment(path: &PathData, contour: usize, index: usize) -> Option<PathData> {
    let contour = path.contours.get(contour)?;
    let from = *contour.anchors.get(index)?;
    let to = contour.anchors[(index + 1) % contour.anchors.len()];
    Some(PathData {
        contours: vec![Contour {
            anchors: vec![from, to],
            closed: false,
        }],
    })
}

/// Draws a path of a layer as a thin line, whatever the layer paints.
pub fn trace(
    s: &Ink,
    shape: Shape,
    item: &ink_scene::Item,
    path: &PathData,
    color: Color,
) -> Shape {
    let screen = |p: Point| {
        let [x, y] = s.view.to_screen(item.to_world(p));
        point(x, y)
    };
    curves(shape, &map(path, screen), HAIR, color)
}

fn curves(shape: Shape, path: &PathData, width: f32, color: Color) -> Shape {
    shape.stroke_svg_styled(&ink_paths::to_svg(path), width, &StrokeStyle::new(), color)
}

fn anchors(
    mut shape: Shape,
    path: &PathData,
    chosen: &BTreeSet<PointRef>,
    focus: Option<(PointRef, Side)>,
) -> Shape {
    let ink = ink();
    let at = |p: Point| [p.x, p.y];
    for (contour, data) in path.contours.iter().enumerate() {
        let points = || {
            data.anchors
                .iter()
                .enumerate()
                .map(|(index, anchor)| (PointRef { contour, index }, anchor))
        };
        for (point, anchor) in points().filter(|(point, _)| shows_handles(data, *point, chosen)) {
            for (side, handle) in [
                (Side::Incoming, anchor.incoming),
                (Side::Outgoing, anchor.outgoing),
            ] {
                let Some(handle) = handle else { continue };
                let fill = if focus == Some((point, side)) {
                    ink.selection
                } else {
                    ink.handle
                };
                shape = shape.line(
                    at(anchor.position),
                    at(handle),
                    HAIR,
                    LineCap::Butt,
                    ink.selection,
                );
                shape = dot(shape, at(handle), 5., fill, ink.selection);
            }
        }
        for (point, anchor) in points() {
            let fill = if chosen.contains(&point) {
                ink.selection
            } else {
                ink.handle
            };
            let draw = if anchor.smooth { dot } else { square };
            shape = draw(shape, at(anchor.position), 6., fill, ink.selection);
        }
    }
    shape
}

fn marker(shape: Shape, [x, y]: [f32; 2], size: f32, radii: [f32; 2], colors: [Color; 2]) -> Shape {
    let half = size / 2.;
    let outer = [x - half - 1., y - half - 1., size + 2., size + 2.];
    shape
        .rounded_rect(outer, radii[0], colors[1])
        .rounded_rect([x - half, y - half, size, size], radii[1], colors[0])
}

fn square(shape: Shape, at: [f32; 2], size: f32, fill: Color, edge: Color) -> Shape {
    marker(shape, at, size, [2., 1.], [fill, edge])
}

pub fn dot(shape: Shape, at: [f32; 2], size: f32, fill: Color, edge: Color) -> Shape {
    marker(shape, at, size, [size / 2. + 1., size / 2.], [fill, edge])
}
