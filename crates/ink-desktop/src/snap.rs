//! Lines a dragged box up with its neighbours.

use ink_model::{Point, Rect};

use crate::{
    geometry::{point, union},
    state::Shown,
};

fn reach(zoom: f32) -> f32 {
    let pixels = if crate::theme::ink().wet.is_some() {
        7.
    } else {
        6.
    };
    pixels / zoom
}

/// Boxes worth lining up with: the parent and the other layers in it.
pub fn targets(shown: &Shown, ids: &[String]) -> Vec<Rect> {
    let Some(first) = ids.first() else {
        return vec![];
    };
    let wet = crate::theme::ink().wet.is_some();
    shown
        .siblings(first)
        .iter()
        .filter(|id| !ids.contains(id))
        .map(String::as_str)
        .chain(shown.parent(first))
        .filter_map(|id| shown.item(id))
        .filter(|item| !wet || item.visible)
        .map(|item| item.bounds)
        .collect()
}

fn stops(start: f32, length: f32) -> [f32; 3] {
    [start, start + length / 2., start + length]
}

/// The smallest shift that puts one of `lines` on a target line.
fn pull(lines: &[f32], targets: impl Iterator<Item = f32>, reach: f32) -> f32 {
    let wet = crate::theme::ink().wet.is_some();
    let mut best: Option<f32> = None;
    for target in targets {
        for line in lines {
            let shift = target - line;
            let close = if wet {
                shift.abs() < reach
            } else {
                shift.abs() <= reach
            };
            if close && best.is_none_or(|old| shift.abs() + if wet { 0.01 } else { 0. } < old.abs())
            {
                best = Some(shift);
            }
        }
    }
    best.unwrap_or_default()
}

/// Shift for a whole box.
pub fn shift(area: Rect, targets: &[Rect], zoom: f32) -> Point {
    let reach = reach(zoom);
    point(
        pull(
            &stops(area.x, area.width),
            targets.iter().flat_map(|t| stops(t.x, t.width)),
            reach,
        ),
        pull(
            &stops(area.y, area.height),
            targets.iter().flat_map(|t| stops(t.y, t.height)),
            reach,
        ),
    )
}

/// Match a gap on either side or center the moving box between its neighbours.
/// A gap must win by more than half a unit to displace an edge alignment.
pub fn spacing(
    area: Rect,
    targets: &[Rect],
    zoom: f32,
    shift: &mut Point,
    allowed: [bool; 2],
) -> Vec<(Point, Point)> {
    let mut matched = Vec::new();
    for (axis, correction) in [&mut shift.x, &mut shift.y].into_iter().enumerate() {
        if !allowed[axis] {
            continue;
        }
        let project = |r: Rect| {
            let x = [r.x, r.x + r.width];
            let y = [r.y, r.y + r.height];
            if axis == 0 { (x, y) } else { (y, x) }
        };
        let ([start, end], [lo, hi]) = project(area);
        let middle = (lo + hi) / 2.;
        let mut spans = Vec::new();
        let mut best = reach(zoom);
        for &target in targets {
            let ([a, b], [c, d]) = project(target);
            if *correction == 0.
                && stops(start, end - start)
                    .iter()
                    .any(|&v| stops(a, b - a).iter().any(|&t| (v - t).abs() < 0.02))
            {
                best = 0.;
                break;
            }
            if c < hi && lo < d && (a < start || b > end) && !(a <= start && b >= end) {
                spans.push([a, b]);
            }
        }
        if best == 0. || spans.len() < 2 {
            continue;
        }
        if *correction != 0. {
            best = correction.abs() - 0.6;
        }
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let before = spans
            .iter()
            .map(|p| p[1])
            .filter(|&v| v <= start)
            .max_by(f32::total_cmp);
        let after = spans
            .iter()
            .map(|p| p[0])
            .filter(|&v| v >= end)
            .min_by(f32::total_cmp);
        let mut winner = None;
        let mut consider = |by: f32, gaps: [[f32; 2]; 2]| {
            if by.abs() < best
                && before.is_none_or(|left| start + by >= left)
                && after.is_none_or(|right| end + by <= right)
            {
                best = by.abs();
                winner = Some((by, gaps));
            }
        };
        if let (Some(a), Some(b)) = (before, after) {
            let gap = (b - a - (end - start)) / 2.;
            if gap > 4. {
                consider(a + gap - start, [[a, a + gap], [b - gap, b]]);
            }
        }
        for pair in spans.windows(2) {
            let (a, b) = (pair[0][1], pair[1][0]);
            let gap = b - a;
            if gap <= 4. {
                continue;
            }
            if let Some(left) = before
                && b <= left
            {
                consider(left + gap - start, [[a, b], [left, left + gap]]);
            }
            if let Some(right) = after
                && a >= right
            {
                consider(right - gap - end, [[right - gap, right], [a, b]]);
            }
        }
        if let Some((by, gaps)) = winner {
            *correction = by;
            let at = |v| {
                if axis == 0 {
                    point(v, middle)
                } else {
                    point(middle, v)
                }
            };
            matched.extend(gaps.map(|[a, b]| (at(a), at(b))));
        }
    }
    matched
}

/// Shift for one point, such as a corner being pulled.
pub fn shift_point(at: Point, targets: &[Rect], zoom: f32) -> Point {
    shift(
        Rect {
            x: at.x,
            y: at.y,
            width: 0.,
            height: 0.,
        },
        targets,
        zoom,
    )
}

/// Lines to draw where `area` now touches the targets.
pub fn guides(area: Rect, targets: &[Rect]) -> Vec<(Point, Point)> {
    let mut out: Vec<(Point, Point)> = vec![];
    let wet = crate::theme::ink().wet.is_some();
    let meets = |a: f32, b: f32| (a - b).abs() < 0.02;
    for (index, line) in stops(area.x, area.width)
        .into_iter()
        .chain(stops(area.y, area.height))
        .enumerate()
    {
        let vertical = index < 3;
        if wet && out.iter().any(|(a, b)| (a.x == b.x) == vertical) {
            continue;
        }
        let touching = targets.iter().copied().filter(|t| {
            let stops = if vertical {
                stops(t.x, t.width)
            } else {
                stops(t.y, t.height)
            };
            stops.into_iter().any(|stop| meets(stop, line))
        });
        let Some(reach) = union(touching) else {
            continue;
        };
        let span = union([reach, area]).unwrap_or(reach);
        let guide = if vertical {
            (point(line, span.y), point(line, span.y + span.height))
        } else {
            (point(span.x, line), point(span.x + span.width, line))
        };
        if !out.contains(&guide) {
            out.push(guide);
        }
    }
    out
}

/// Distance to the nearest separate layer along a line that has snapped.
pub fn clearance(area: Rect, targets: &[Rect], (a, b): (Point, Point)) -> Option<(Point, f32)> {
    let vertical = a.x == b.x;
    let project = |r: Rect| {
        if vertical {
            (r.x, r.width, r.y, r.height)
        } else {
            (r.y, r.height, r.x, r.width)
        }
    };
    let across = if vertical { a.x } else { a.y };
    let (_, _, start, size) = project(area);
    targets
        .iter()
        .filter_map(|&t| {
            let (x, width, lo, span) = project(t);
            if !stops(x, width).iter().any(|&v| (v - across).abs() < 0.02) {
                return None;
            }
            let (left, right) = if lo > start {
                (start + size, lo)
            } else {
                (lo + span, start)
            };
            let along = (left + right) / 2.;
            let at = if vertical {
                point(across, along)
            } else {
                point(along, across)
            };
            (right > left).then_some((at, right - left))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}
