//! Corners that ease into their sides.
//!
//! A quarter circle goes from straight to fully curved at once where it meets a side. Here the
//! curvature rises steadily from nothing at the side to its most in the middle. The corner still
//! passes through the middle of the quarter circle, so its radius looks the same, and takes more
//! of each side for it.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2};

use ink_model::{Anchor, Contour, PathData, Point, Rect};
use kurbo::Vec2;

use crate::convert::{corner, k, p};

/// Smoothing below this looks the same as none.
const LEAST: f64 = 1e-3;

/// Half of a corner with radius 1, up to where its middle arc starts.
struct Half {
    /// A curve from the side. `x` is the distance from the corner along that side, `y` the
    /// distance from the side.
    points: [Vec2; 4],
    /// How far the curve turns.
    turn: f64,
    /// Radius of the middle arc.
    radius: f64,
}

fn half(smoothing: f64) -> Half {
    let turn = FRAC_PI_4 * smoothing;
    // Easing in moves the arc away from the side by about `turn² · radius / 6`. This radius makes
    // up for it, so that the arc still passes through the middle of the quarter circle.
    let depth = SQRT_2 - 1.;
    let radius = 1. / (1. + turn * turn * SQRT_2 / (6. * depth));
    let center = (depth + radius) / SQRT_2;
    let (sin, cos) = turn.sin_cos();
    let end = Vec2::new(center - radius * sin, center - radius * cos);
    // Where the arc's tangent meets the side.
    let meet = end.x + end.y * cos / sin;
    // The handle that gives the curve the arc's curvature where they join.
    let handle = 1.5 * end.y * end.y / (radius * sin.powi(3));
    let along = |x| Vec2::new(x, 0.);
    Half {
        points: [
            along(meet + handle * 2.),
            along(meet + handle),
            along(meet),
            end,
        ],
        turn,
        radius,
    }
}

/// How much of a side a corner with radius 1 takes.
fn reach(smoothing: f64) -> f64 {
    if smoothing < LEAST {
        1.
    } else {
        half(smoothing).points[0].x
    }
}

/// The most smoothing that fits when a corner with radius 1 can take `room` of its sides.
fn fit(smoothing: f64, room: f64) -> f64 {
    if reach(smoothing) <= room {
        return smoothing;
    }
    let (mut low, mut high) = (0., smoothing);
    for _ in 0..20 {
        let middle = (low + high) / 2.;
        if reach(middle) <= room {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// How smooth each corner can be. Those that share a side give up the same share of it. Below
/// `LEAST` a corner is a plain one.
fn fitted(radii: [[f32; 2]; 4], width: f32, height: f32, smoothing: f32) -> [f64; 4] {
    let smoothing = f64::from(smoothing.clamp(0., 1.));
    let [a, b, c, d] = radii.map(|radius| radius.map(f64::from));
    let room = |side: f32, taken: f64| {
        if taken > 0. {
            f64::from(side) / taken
        } else {
            f64::INFINITY
        }
    };
    let top = room(width, a[0] + b[0]);
    let right = room(height, b[1] + c[1]);
    let bottom = room(width, c[0] + d[0]);
    let left = room(height, d[1] + a[1]);
    let sides = [
        (a, left, top),
        (b, top, right),
        (c, right, bottom),
        (d, bottom, left),
    ];
    sides.map(|(radius, before, after)| {
        if radius[0] <= 0. || radius[1] <= 0. {
            return 0.;
        }
        let smoothing = fit(smoothing, before.min(after));
        if smoothing < LEAST { 0. } else { smoothing }
    })
}

/// A corner with radius 1: where it starts, then two handles and an end for each curve. `x` is the
/// distance from the corner along the side before it, `y` along the side after it.
fn unit(smoothing: f64) -> Vec<Vec2> {
    let swap = |point: Vec2| Vec2::new(point.y, point.x);
    let arc = |angle: f64, radius: f64| 4. / 3. * (angle / 4.).tan() * radius;
    if smoothing < LEAST {
        let handle = 1. - arc(FRAC_PI_2, 1.);
        return vec![
            Vec2::new(1., 0.),
            Vec2::new(handle, 0.),
            Vec2::new(0., handle),
            Vec2::new(0., 1.),
        ];
    }
    let Half {
        points,
        turn,
        radius,
    } = half(smoothing);
    let end = points[3];
    let mut out = points.to_vec();
    let left = FRAC_PI_2 - turn * 2.;
    if left > 1e-6 {
        let handle = end + Vec2::new(-turn.cos(), turn.sin()) * arc(left, radius);
        out.extend([handle, swap(handle), swap(end)]);
    }
    out.extend(points[..3].iter().rev().map(|point| swap(*point)));
    out
}

/// Whether smoothing changes a box with these corners. There is no room for it on a pill or a
/// circle.
pub fn eases(radii: [f32; 4], width: f32, height: f32, smoothing: f32) -> bool {
    smoothing > 0.
        && fitted(radii.map(|radius| [radius; 2]), width, height, smoothing)
            .iter()
            .any(|smoothing| *smoothing > 0.)
}

/// A box with smoothed corners, clockwise from the end of the top left one. `radii` are the
/// horizontal and vertical radius of each corner, clockwise from the top left, and have to fit the
/// box. `None` when plain corners look the same.
pub fn smooth_box(rect: Rect, radii: [[f32; 2]; 4], smoothing: f32) -> Option<PathData> {
    if smoothing <= 0. {
        return None;
    }
    let fitted = fitted(radii, rect.width, rect.height, smoothing);
    if fitted.iter().all(|smoothing| *smoothing <= 0.) {
        return None;
    }
    let (left, top) = (rect.x, rect.y);
    let (right, bottom) = (left + rect.width, top + rect.height);
    // Directions from each corner along the side before it and the side after it.
    let (x, y) = (Vec2::new(1., 0.), Vec2::new(0., 1.));
    let corners = [
        (Point { x: left, y: top }, y, x),
        (Point { x: right, y: top }, -x, y),
        (
            Point {
                x: right,
                y: bottom,
            },
            -y,
            -x,
        ),
        (Point { x: left, y: bottom }, x, -y),
    ];
    let mut anchors: Vec<Anchor> = Vec::with_capacity(16);
    for index in [1, 2, 3, 0] {
        let (at, before, after) = corners[index];
        let [across, down] = radii[index].map(f64::from);
        if across <= 0. || down <= 0. {
            anchors.push(corner(at));
            continue;
        }
        let size = Vec2::new(across, down);
        let points: Vec<Point> = unit(fitted[index])
            .into_iter()
            .map(|point| {
                let away = before * point.x + after * point.y;
                p(k(at) + Vec2::new(away.x * size.x, away.y * size.y))
            })
            .collect();
        match anchors.last_mut() {
            // No straight side is left between this corner and the last one.
            Some(last) if last.incoming.is_some() && is_same(last.position, points[0]) => {
                last.outgoing = Some(points[1]);
                last.smooth = true;
            }
            _ => anchors.push(Anchor {
                outgoing: Some(points[1]),
                ..corner(points[0])
            }),
        }
        let curves = points[1..].chunks_exact(3);
        let count = curves.len();
        for (step, curve) in curves.enumerate() {
            let next = points.get(step * 3 + 4).filter(|_| step + 1 < count);
            anchors.push(Anchor {
                position: curve[2],
                incoming: Some(curve[1]),
                outgoing: next.copied(),
                smooth: next.is_some(),
            });
        }
    }
    let last = anchors[anchors.len() - 1];
    if last.incoming.is_some()
        && anchors[0].outgoing.is_some()
        && is_same(last.position, anchors[0].position)
    {
        anchors[0].incoming = last.incoming;
        anchors[0].smooth = true;
        anchors.pop();
    } else {
        anchors.rotate_right(1);
    }
    Some(PathData {
        contours: vec![Contour {
            anchors,
            closed: true,
        }],
    })
}

fn is_same(a: Point, b: Point) -> bool {
    k(a).distance(k(b)) < 1e-3
}
