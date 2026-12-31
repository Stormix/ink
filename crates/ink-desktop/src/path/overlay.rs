//! What path editing draws over the artwork.

use std::collections::BTreeSet;

use ink_model::{Anchor, Contour, PathData, Point};
use ink_paths::PointRef;
use rune::{Color, LineCap, Path, Shape, StrokeStyle};

use super::{
    Editing, Focus, Hold, Side, chosen, edited, is_cutting, shows_handles, thickness, to_world,
};
use crate::{
    geometry::{corners, from_corners, point},
    overlay::{curve, handle, line, outline, square},
    shapes,
    state::Ink,
    theme::ink,
};

const HAIR: f32 = 1.;
const CURVE: f32 = 1.5;

/// Draws the path being edited or drawn, and the handles of the selected shape.
pub fn overlay(s: &Ink, mut shape: Shape) -> Shape {
    shape = super::pencil::overlay(s, shape);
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
    let Some(ref node) = edited(s, shown) else {
        return shape;
    };
    let ink = ink();
    let screen = |p: Point| s.view.to_screen(to_world(shown, node, p));
    let mapped = map(&node.path, |p| {
        let [x, y] = screen(p);
        point(x, y)
    });
    shape = if ink.wet.is_some() {
        shape.stroke_path(
            &Path::from_svg(&ink_paths::to_svg(&mapped)),
            1.3,
            LineCap::Butt,
            Color::WHITE.alpha(0.85),
        )
    } else {
        curves(shape, &mapped, CURVE, ink.selection)
    };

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
    let selected = chosen(s);
    shape = thickness::draw(shape, thickness::drops(s, shown, node, &selected));
    shape = anchors(
        shape,
        &mapped,
        &selected,
        handle,
        Some(editing.reveal),
        false,
    );

    if is_cutting(s)
        && let Some(place) = editing.hover
    {
        shape = dot(shape, screen(place.point), 7., ink.guide, ink.handle);
    }
    let grip = &s.ext.shapes.grip;
    match &grip.hold {
        Hold::Marquee { to, .. } if grip.dragged => {
            let area = from_corners(grip.start, *to);
            let points = corners(area).map(|p| s.view.to_screen(p));
            let shape = shape.rect(s.view.rect(area), ink.selection_fill);
            outline(shape, points, HAIR, ink.selection)
        }
        Hold::Knife { to } if grip.dragged => line(
            shape,
            s.view.to_screen(grip.start),
            s.view.to_screen(*to),
            CURVE,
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
        let closes = super::pen::closes(&contour.anchors, hover, s.view.camera.zoom);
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
    let closes = ahead.contours[0].closed;
    let ahead = map(&ahead, screen);
    let shape = if let Some(wet) = ink().wet {
        let path = Path::from_svg(&ink_paths::to_svg(&ahead));
        let shape = if closes {
            shape.fill_path(&path, wet.blue.alpha(1. / 3.))
        } else {
            shape
        };
        shape.stroke_path(&path, 2., LineCap::Butt, wet.line)
    } else {
        curves(shape, &ahead, CURVE, ink().selection)
    };
    let last = pen
        .contour
        .anchors
        .len()
        .checked_sub(1)
        .map(|index| PointRef { contour: 0, index });
    anchors(
        shape,
        &map(&placed, screen),
        &last.into_iter().collect(),
        None,
        None,
        closes,
    )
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
    curve(shape, path, width, &StrokeStyle::new(), color)
}

fn anchors(
    mut shape: Shape,
    path: &PathData,
    chosen: &BTreeSet<PointRef>,
    focus: Option<(PointRef, Side)>,
    reveal: Option<f32>,
    closes: bool,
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
        let show = |point: PointRef| {
            if ink.wet.is_some() {
                chosen.contains(&point)
            } else {
                shows_handles(data, point, chosen)
            }
        };
        for (point, anchor) in points().filter(|(point, _)| show(*point)) {
            for (side, handle) in [
                (Side::Incoming, anchor.incoming),
                (Side::Outgoing, anchor.outgoing),
            ] {
                let Some(handle) = handle else { continue };
                if let Some(wet) = ink.wet {
                    if handle != anchor.position {
                        let fill = if focus == Some((point, side)) {
                            wet.blue
                        } else {
                            ink.canvas
                        };
                        shape = shape.line(
                            at(anchor.position),
                            at(handle),
                            HAIR,
                            LineCap::Butt,
                            wet.line,
                        );
                        shape = mark(shape, at(handle), 6., false, fill, wet.line);
                    }
                    continue;
                }
                let fill = if focus == Some((point, side)) {
                    ink.selection
                } else {
                    ink.handle
                };
                shape = line(shape, at(anchor.position), at(handle), HAIR, ink.selection);
                shape = dot(shape, at(handle), 5., fill, ink.selection);
            }
        }
        for (point, anchor) in points() {
            if let Some(wet) = ink.wet {
                let selected = chosen.contains(&point);
                let (size, fill, edge) = if let Some(progress) = reveal {
                    let size =
                        if anchor.smooth { 10.2 } else { 9. } + if selected { 2. } else { 0. };
                    let (fill, edge) = if selected {
                        (wet.blue, Color::WHITE)
                    } else {
                        (Color::WHITE, wet.blue)
                    };
                    (size * progress, fill, edge)
                } else if closes && point.index == 0 {
                    (12., wet.line, wet.line)
                } else {
                    (8., Color::WHITE, wet.blue)
                };
                if size > 0. {
                    shape = mark(shape, at(anchor.position), size, anchor.smooth, fill, edge);
                }
                continue;
            }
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

pub(super) fn mark(
    shape: Shape,
    [x, y]: [f32; 2],
    size: f32,
    round: bool,
    fill: Color,
    edge: Color,
) -> Shape {
    let layer = |shape: Shape, size: f32, color| {
        let half = size / 2.;
        shape.rounded_rect(
            [x - half, y - half, size, size],
            if round { half } else { 0. },
            color,
        )
    };
    layer(layer(shape, size + 1.5, edge), (size - 1.5).max(0.), fill)
}

pub fn dot(shape: Shape, at: [f32; 2], size: f32, fill: Color, edge: Color) -> Shape {
    handle(shape, at, size, true, 1., [fill, edge])
}
