//! Lines a dragged box up with its neighbours.

use ink_model::{Point, Rect};

use crate::{
    geometry::{point, union},
    state::Shown,
};

const REACH: f32 = 6.;

/// Boxes worth lining up with: the parent and the other layers in it.
pub fn targets(shown: &Shown, ids: &[String]) -> Vec<Rect> {
    let Some(first) = ids.first() else {
        return vec![];
    };
    shown
        .siblings(first)
        .iter()
        .filter(|id| !ids.contains(id))
        .map(String::as_str)
        .chain(shown.parent(first))
        .filter_map(|id| shown.item(id))
        .map(|item| item.bounds)
        .collect()
}

fn stops(start: f32, length: f32) -> [f32; 3] {
    [start, start + length / 2., start + length]
}

/// The smallest shift that puts one of `lines` on a target line.
fn pull(lines: &[f32], targets: impl Iterator<Item = f32>, reach: f32) -> f32 {
    targets
        .flat_map(|target| lines.iter().map(move |line| target - line))
        .filter(|shift| shift.abs() <= reach)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(0.)
}

/// Shift for a whole box.
pub fn shift(area: Rect, targets: &[Rect], zoom: f32) -> Point {
    let reach = REACH / zoom;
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
    let meets = |a: f32, b: f32| (a - b).abs() < 0.02;
    for (index, line) in stops(area.x, area.width)
        .into_iter()
        .chain(stops(area.y, area.height))
        .enumerate()
    {
        let vertical = index < 3;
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
