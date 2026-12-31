use ink_model::{Point, Rect};

use crate::geometry::point;

/// One major tick per grid cross, with ten subdivisions. Keep labels apart at every zoom.
pub fn interval(zoom: f32) -> f32 {
    let least = 64. / zoom;
    let base = 10_f32.powf(least.log10().floor());
    [base, 2. * base, 5. * base, 10. * base]
        .into_iter()
        .find(|step| *step >= least)
        .unwrap_or(10. * base)
}

/// Screen position, document coordinate and index within the major interval.
pub fn ticks(
    origin: f32,
    zoom: f32,
    start: f32,
    end: f32,
) -> impl Iterator<Item = (f32, f32, i32)> {
    subdivisions(origin, zoom, start, end, interval(zoom), 10)
}

pub fn ruler_ticks(
    origin: f32,
    zoom: f32,
    start: f32,
    end: f32,
) -> impl Iterator<Item = (f32, f32, i32)> {
    let major = [1., 2., 5., 10., 25., 50., 100., 250., 500.]
        .into_iter()
        .find(|major| major * zoom > 58.)
        .unwrap_or(1000.);
    subdivisions(origin, zoom, start, end, major, 5)
}

fn subdivisions(
    origin: f32,
    zoom: f32,
    start: f32,
    end: f32,
    major: f32,
    count: i64,
) -> impl Iterator<Item = (f32, f32, i32)> {
    let step = major / count as f32;
    let pitch = f64::from(step) * f64::from(zoom);
    let origin = f64::from(origin);
    let index = |at: f32| (f64::from(at) - origin) / pitch;
    let first = index(start).ceil() as i64;
    let last = index(end).floor() as i64;
    (first..=last).map(move |i| {
        (
            (origin + i as f64 * pitch) as f32,
            i as f32 * step,
            i.rem_euclid(count) as i32,
        )
    })
}

pub fn gaps(a: Rect, b: Rect) -> Vec<(Point, Point)> {
    let axes = |r: Rect| [[r.x, r.x + r.width], [r.y, r.y + r.height]];
    let (a, b) = (axes(a), axes(b));
    let mut out = Vec::with_capacity(2);
    for i in 0..2 {
        let cross = 1 - i;
        let center = (a[cross][0] + a[cross][1]) / 2.;
        let clamped = center.clamp(b[cross][0], b[cross][1]);
        let at = |v| {
            if i == 0 {
                point(v, clamped)
            } else {
                point(clamped, v)
            }
        };
        let lo = a[i][1].min(b[i][1]);
        let hi = a[i][0].max(b[i][0]);
        if lo <= hi {
            out.push((at(lo), at(hi)));
        }
    }
    out
}

/// The facing edges for separated layers, or the insets when one box is inside the other.
pub fn distances(a: Rect, b: Rect) -> Vec<(Point, Point)> {
    let axis = |r: Rect| [[r.x, r.x + r.width], [r.y, r.y + r.height]];
    let (a, b) = (axis(a), axis(b));
    let overlap = |i: usize| [a[i][0].max(b[i][0]), a[i][1].min(b[i][1])];
    let apart = (0..2).any(|i| overlap(i)[0] > overlap(i)[1]);
    let mut out = Vec::with_capacity(4);
    for i in 0..2 {
        let [lo, hi] = overlap(i);
        let [from, to] = overlap(1 - i);
        let cross = ((from + to) / 2.).clamp(a[1 - i][0], a[1 - i][1]);
        let at = |v| {
            if i == 0 {
                point(v, cross)
            } else {
                point(cross, v)
            }
        };
        if lo > hi {
            out.push((at(hi), at(lo)));
        } else if !apart {
            for side in 0..2 {
                let (x, y) = (a[i][side], b[i][side]);
                if x != y {
                    out.push((at(x.min(y)), at(x.max(y))));
                }
            }
        }
    }
    out
}
