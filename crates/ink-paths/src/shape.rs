//! Outlines of rectangles, polygons, ellipses, arcs and paths in a layer's own space.

use std::borrow::Cow;
use std::f64::consts::{FRAC_PI_2, TAU};

use ink_model::{Anchor, ArcShape, Contour, Kind, Node, PathData, Point, Rect};
use kurbo::{Affine, Vec2};

use crate::convert::{corner, k, p};
use crate::geometry::transform;
use crate::smooth::smooth_box;

/// A whole turn is stored as ±360 degrees, which may arrive slightly rounded.
const WHOLE: f32 = 359.99;

/// The layer's shape as an editable path in its local coordinates, or `None` for kinds without
/// one. Fill it with `Node::even_odd` for paths and the non-zero rule for everything else.
pub fn outline(node: &Node) -> Option<PathData> {
    sized(node, node.width, node.height)
}

/// The same leaf with editable anchors, retaining its identity, paint and placement.
pub fn outlined(node: &Node) -> Option<Node> {
    if !matches!(node.kind, Kind::Rectangle | Kind::Ellipse) || !node.children.is_empty() {
        return None;
    }
    let mut path = node.clone();
    path.path = outline(node)?;
    path.appearance.stroke.align = Some(node.stroke_align());
    path.kind = Kind::Path;
    path.shape = ink_model::ShapeStyle {
        icon: path.shape.icon.take(),
        ..Default::default()
    };
    path.even_odd = false;
    path.view_box = None;
    path.radius = 0.;
    Some(path)
}

/// `outline` at the size after layout.
pub fn sized(node: &Node, width: f32, height: f32) -> Option<PathData> {
    if let Some(curves) = curves(node, width, height) {
        return Some(curves.into_owned());
    }
    match node.kind {
        Kind::Ellipse => Some(arc(width, height, ArcShape::default())),
        Kind::Rectangle | Kind::Frame => {
            let radii = radii(node, width, height);
            let area = Rect {
                x: 0.,
                y: 0.,
                width,
                height,
            };
            let smooth = smooth_box(area, radii.map(|r| [r; 2]), node.shape.smoothing);
            Some(smooth.unwrap_or_else(|| rectangle(width, height, radii)))
        }
        Kind::Path | Kind::Group | Kind::Text | Kind::Instance => None,
    }
}

/// The outline of layers that need curves to draw: paths, polygons and partial ellipses. `width`
/// and `height` are the size after layout. Plain boxes and ellipses return `None`.
pub fn curves(node: &Node, width: f32, height: f32) -> Option<Cow<'_, PathData>> {
    match node.kind {
        Kind::Path => Some(match node.view_box {
            None => Cow::Borrowed(&node.path),
            Some(view) => {
                let mut path = node.path.clone();
                transform(&mut path, view_map(view, width, height));
                Cow::Owned(path)
            }
        }),
        Kind::Rectangle => {
            let sides = node.shape.polygon?.sides;
            Some(Cow::Owned(polygon(width, height, sides, node.radius)))
        }
        Kind::Ellipse => {
            let shape = node.shape.arc.filter(|arc| !is_whole(*arc))?;
            Some(Cow::Owned(arc(width, height, shape)))
        }
        Kind::Frame | Kind::Group | Kind::Text | Kind::Instance => None,
    }
}

fn is_whole(arc: ArcShape) -> bool {
    arc.sweep.abs() >= WHOLE && arc.inner <= 0.
}

/// Corner radii of a rectangle or frame, clockwise from the top left. Radii that meet on a side
/// shrink together, as in CSS.
pub fn radii(node: &Node, width: f32, height: f32) -> [f32; 4] {
    fit_radii(
        node.shape.corners.unwrap_or([node.radius; 4]),
        width,
        height,
    )
}

pub fn fit_radii(radii: [f32; 4], width: f32, height: f32) -> [f32; 4] {
    let [a, b, c, d] = radii.map(|radius| radius.max(0.));
    let share = [
        (width, a + b),
        (height, b + c),
        (width, c + d),
        (height, d + a),
    ]
    .into_iter()
    .filter(|(_, sum)| *sum > 0.)
    .map(|(side, sum)| side.max(0.) / sum)
    .fold(1., f32::min);
    [a, b, c, d].map(|radius| radius * share)
}

/// Maps path coordinates into a layer of the given size. SVG calls this space the viewBox.
pub(crate) fn view_map(view: Rect, width: f32, height: f32) -> Affine {
    let scale = |size: f32, view: f32| {
        if view > 0. {
            f64::from(size) / f64::from(view)
        } else {
            1.
        }
    };
    Affine::scale_non_uniform(scale(width, view.width), scale(height, view.height))
        * Affine::translate((-f64::from(view.x), -f64::from(view.y)))
}

/// Converts a path coordinate of a layer into the layer's local space at its laid-out size.
pub fn from_view(node: &Node, width: f32, height: f32, point: Point) -> Point {
    match node.view_box.filter(|_| node.draws_path()) {
        Some(view) => p(view_map(view, width, height) * k(point)),
        None => point,
    }
}

/// The inverse of `from_view`. A side without length keeps its coordinate at the view's edge.
pub fn to_view(node: &Node, width: f32, height: f32, point: Point) -> Point {
    let Some(view) = node.view_box.filter(|_| node.draws_path()) else {
        return point;
    };
    let back = |at: f32, size: f32, start: f32, length: f32| {
        start + if size > 0. { at / size * length } else { 0. }
    };
    Point {
        x: back(point.x, width, view.x, view.width),
        y: back(point.y, height, view.y, view.height),
    }
}

pub(crate) fn rectangle(width: f32, height: f32, radii: [f32; 4]) -> PathData {
    let at = |x, y| Point { x, y };
    let corners = [at(0., 0.), at(width, 0.), at(width, height), at(0., height)];
    PathData {
        contours: vec![fillet(&corners, &radii)],
    }
}

/// A regular polygon with a corner at the top, stretched to touch every side of its box.
pub fn polygon(width: f32, height: f32, sides: u32, radius: f32) -> PathData {
    let sides = sides.clamp(ink_model::Polygon::MIN, ink_model::Polygon::MAX);
    let points: Vec<_> = (0..sides)
        .map(|index| {
            let (sin, cos) = (TAU * f64::from(index) / f64::from(sides)).sin_cos();
            Vec2::new(sin, -cos)
        })
        .collect();
    let low = points.iter().fold(Vec2::new(1., 1.), |a, b| {
        Vec2::new(a.x.min(b.x), a.y.min(b.y))
    });
    let high = points.iter().fold(Vec2::new(-1., -1.), |a, b| {
        Vec2::new(a.x.max(b.x), a.y.max(b.y))
    });
    let corners: Vec<_> = points
        .iter()
        .map(|point| Point {
            x: ((point.x - low.x) / (high.x - low.x)) as f32 * width,
            y: ((point.y - low.y) / (high.y - low.y)) as f32 * height,
        })
        .collect();
    PathData {
        contours: vec![fillet(&corners, &vec![radius; corners.len()])],
    }
}

/// Closes a polygon and rounds its corners. A radius is limited to half of the shorter side
/// unless the caller already made the radii on every side fit.
fn fillet(corners: &[Point], radii: &[f32]) -> Contour {
    let count = corners.len();
    let mut anchors: Vec<Anchor> = Vec::with_capacity(count * 2);
    // Tangent lengths, so sides know what their other end takes.
    let reach: Vec<f64> = (0..count)
        .map(|index| {
            let (before, after, half) = around(corners, index);
            if radii[index] <= 0. || before.hypot() <= 0. || after.hypot() <= 0. {
                0.
            } else {
                f64::from(radii[index]) / half.tan()
            }
        })
        .collect();
    let share = |index: usize| {
        let next = (index + 1) % count;
        let side = (k(corners[next]) - k(corners[index])).hypot();
        let sum = reach[index] + reach[next];
        if sum > side { side / sum } else { 1. }
    };
    for index in 0..count {
        let (before, after, half) = around(corners, index);
        let reach = reach[index] * share(index).min(share((index + count - 1) % count));
        if reach < 1e-6 {
            anchors.push(corner(corners[index]));
            continue;
        }
        let at = k(corners[index]);
        let (into, out) = (before.normalize(), after.normalize());
        let radius = reach * half.tan();
        let handle = 4. / 3. * ((FRAC_PI_2 - half) / 2.).tan() * radius;
        let start = Anchor {
            outgoing: Some(p(at + into * (reach - handle))),
            ..corner(p(at + into * reach))
        };
        let end = Anchor {
            incoming: Some(p(at + out * (reach - handle))),
            ..corner(p(at + out * reach))
        };
        // Neighbouring corners share an anchor when no straight side separates them.
        match anchors.last_mut() {
            Some(last)
                if last.incoming.is_some()
                    && k(last.position).distance(k(start.position)) < 1e-3 =>
            {
                last.outgoing = start.outgoing;
                last.smooth = true;
            }
            _ => anchors.push(start),
        }
        anchors.push(end);
    }
    let last = anchors[anchors.len() - 1];
    if anchors.len() > 2
        && last.incoming.is_some()
        && anchors[0].outgoing.is_some()
        && k(last.position).distance(k(anchors[0].position)) < 1e-3
    {
        anchors[0].incoming = last.incoming;
        anchors[0].smooth = true;
        anchors.pop();
    }
    Contour {
        anchors,
        closed: true,
    }
}

/// Vectors from a corner to its neighbours, and half the angle between them.
fn around(corners: &[Point], index: usize) -> (Vec2, Vec2, f64) {
    let count = corners.len();
    let at = k(corners[index]);
    let before = k(corners[(index + count - 1) % count]) - at;
    let after = k(corners[(index + 1) % count]) - at;
    let half = before.cross(after).abs().atan2(before.dot(after)) / 2.;
    (before, after, half.max(1e-3))
}

/// An ellipse, or the part of one that `shape` keeps.
pub fn arc(width: f32, height: f32, shape: ArcShape) -> PathData {
    let sweep = shape.sweep.clamp(-360., 360.);
    if sweep == 0. {
        return PathData::default();
    }
    let whole = sweep.abs() >= WHOLE;
    let inner = f64::from(shape.inner.clamp(0., 1.));
    let start = f64::from(shape.start).to_radians();
    let sweep = if whole {
        TAU.copysign(f64::from(sweep))
    } else {
        f64::from(sweep).to_radians()
    };
    let half = Vec2::new(f64::from(width) / 2., f64::from(height) / 2.);
    let place = |scale: f64| {
        Affine::translate(half) * Affine::scale_non_uniform(half.x * scale, half.y * scale)
    };
    let outer = turn(start, sweep, place(1.), whole);
    let back = || turn(start + sweep, -sweep, place(inner), whole);
    let closed = |anchors| Contour {
        anchors,
        closed: true,
    };
    let contours = if whole {
        let mut contours = vec![closed(outer)];
        if inner > 0. {
            contours.push(closed(back()));
        }
        contours
    } else if inner >= 1. {
        vec![Contour {
            anchors: outer,
            closed: false,
        }]
    } else {
        let mut anchors = outer;
        if inner > 0. {
            anchors.extend(back());
        } else {
            anchors.push(corner(p(half.to_point())));
        }
        vec![closed(anchors)]
    };
    PathData { contours }
}

/// Anchors along part of a unit circle after `place`. A whole turn leaves out the last anchor.
fn turn(start: f64, sweep: f64, place: Affine, whole: bool) -> Vec<Anchor> {
    let steps = ((sweep.abs() / FRAC_PI_2) - 1e-6).ceil().max(1.) as usize;
    let step = sweep / steps as f64;
    let handle = 4. / 3. * (step / 4.).tan();
    let count = if whole { steps } else { steps + 1 };
    (0..count)
        .map(|index| {
            let (sin, cos) = (start + step * index as f64).sin_cos();
            let at = kurbo::Point::new(cos, sin);
            let along = Vec2::new(-sin, cos) * handle;
            let incoming = whole || index > 0;
            let outgoing = whole || index < steps;
            Anchor {
                position: p(place * at),
                incoming: incoming.then(|| p(place * (at - along))),
                outgoing: outgoing.then(|| p(place * (at + along))),
                smooth: incoming && outgoing,
            }
        })
        .collect()
}
