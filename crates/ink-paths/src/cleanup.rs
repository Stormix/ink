//! Turns raw clipping output into contours that are pleasant to edit.
//!
//! Where input edges only nearly coincide, clipping keeps both of them. The result then has
//! hairline slivers, spikes and bridges that fill to nothing but add anchors and draw strokes.

use kurbo::{BezPath, CubicBez, Line, ParamCurve, ParamCurveNearest, PathSeg, Point, Shape};
use linesweeper::topology::Contours;

/// `hairline` is the widest gap that counts as no gap, and `detail` the shortest segment to keep.
pub(crate) fn clean(contours: &Contours, hairline: f64, detail: f64) -> BezPath {
    let rings = contours
        .contours()
        .filter(|contour| contour.path.area().abs() > hairline * contour.path.perimeter(detail))
        .map(|contour| segments(&contour.path, detail))
        .collect();
    let mut out = BezPath::new();
    for ring in cancel(rings, hairline.max(detail)) {
        let ring = merge(ring, detail);
        let Some(last) = ring.last() else { continue };
        out.move_to(last.end());
        out.extend(ring.iter().map(PathSeg::as_path_el));
        out.close_path();
    }
    out
}

fn segments(path: &BezPath, detail: f64) -> Vec<PathSeg> {
    path.segments()
        .map(|segment| match segment {
            PathSeg::Quad(quad) => PathSeg::Cubic(quad.raise()),
            other => other,
        })
        .filter(|segment| segment.bounding_box().size().max_side() > detail)
        .collect()
}

/// Removes edges that run back along one another, then reconnects what is left.
fn cancel(rings: Vec<Vec<PathSeg>>, gap: f64) -> Vec<Vec<PathSeg>> {
    let vertices: Vec<Point> = rings
        .iter()
        .flatten()
        .map(|segment| segment.start())
        .collect();
    let mut edges: Vec<PathSeg> = Vec::new();
    let mut next: Vec<usize> = Vec::new();
    for ring in &rings {
        let first = edges.len();
        for segment in ring {
            split(*segment, &vertices, gap, &mut edges);
        }
        next.extend(first + 1..edges.len());
        if edges.len() > first {
            next.push(first);
        }
    }

    let mut used = vec![false; edges.len()];
    for a in 0..edges.len() {
        if used[a] {
            continue;
        }
        if let Some(b) =
            (a + 1..edges.len()).find(|&b| !used[b] && opposes(edges[a], edges[b], gap))
        {
            used[a] = true;
            used[b] = true;
        }
    }
    if !used.contains(&true) {
        return rings;
    }

    let mut out = Vec::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let mut ring = Vec::new();
        let mut current = first;
        loop {
            used[current] = true;
            ring.push(edges[current]);
            let end = edges[current].end();
            let distance = |edge: usize| edges[edge].start().distance(end);
            // Stay on the original contour while it lasts, so untouched parts keep their order.
            current = if !used[next[current]] {
                next[current]
            } else if next[current] == first || distance(first) <= gap * 4. {
                break;
            } else {
                let near =
                    (0..edges.len()).filter(|&edge| !used[edge] && distance(edge) <= gap * 4.);
                match near.min_by(|&a, &b| distance(a).total_cmp(&distance(b))) {
                    Some(edge) => edge,
                    None => break,
                }
            };
        }
        out.push(ring);
    }
    out
}

/// Splits a segment wherever another contour's anchor touches it.
fn split(segment: PathSeg, vertices: &[Point], gap: f64, out: &mut Vec<PathSeg>) {
    let reach = segment.bounding_box().inflate(gap, gap);
    let mut cuts: Vec<f64> = vertices
        .iter()
        .filter(|vertex| reach.contains(**vertex))
        .filter(|vertex| {
            segment.start().distance(**vertex) > gap * 3.
                && segment.end().distance(**vertex) > gap * 3.
        })
        .map(|vertex| segment.nearest(*vertex, gap * 0.01))
        .filter(|hit| hit.distance_sq <= gap * gap)
        .map(|hit| hit.t)
        .collect();
    cuts.sort_by(f64::total_cmp);
    let mut from = 0.;
    for cut in cuts {
        if segment.eval(from).distance(segment.eval(cut)) > gap * 3. {
            out.push(segment.subsegment(from..cut));
            from = cut;
        }
    }
    out.push(if from == 0. {
        segment
    } else {
        segment.subsegment(from..1.)
    });
}

fn opposes(a: PathSeg, b: PathSeg, gap: f64) -> bool {
    a.start().distance(b.end()) <= gap * 3.
        && a.end().distance(b.start()) <= gap * 3.
        && [0.25, 0.5, 0.75]
            .into_iter()
            .all(|t| b.nearest(a.eval(t), gap * 0.01).distance_sq <= gap * gap)
}

fn merge(ring: Vec<PathSeg>, tolerance: f64) -> Vec<PathSeg> {
    let mut merged: Vec<PathSeg> = Vec::with_capacity(ring.len());
    for segment in ring {
        match merged.last_mut() {
            Some(last) => match join(*last, segment, tolerance) {
                Some(joined) => *last = joined,
                None => merged.push(segment),
            },
            None => merged.push(segment),
        }
    }
    while merged.len() > 2 {
        let Some(joined) = join(merged[merged.len() - 1], merged[0], tolerance) else {
            break;
        };
        merged[0] = joined;
        merged.pop();
    }
    merged
}

/// Rebuilds the single segment that `a` and `b` were split from, if there was one.
fn join(a: PathSeg, b: PathSeg, tolerance: f64) -> Option<PathSeg> {
    match (a, b) {
        (PathSeg::Line(a), PathSeg::Line(b)) => {
            let whole = Line::new(a.p0, b.p1);
            let direction = whole.p1 - whole.p0;
            let offset = direction.cross(a.p1 - a.p0).abs();
            let forward = (a.p1 - a.p0).dot(b.p1 - b.p0) > 0.;
            (forward && offset <= tolerance * direction.hypot()).then_some(PathSeg::Line(whole))
        }
        (PathSeg::Cubic(a), PathSeg::Cubic(b)) => {
            let (before, after) = ((a.p3 - a.p2).hypot(), (b.p1 - b.p0).hypot());
            if before <= tolerance || after <= tolerance {
                return None;
            }
            // Splitting a cubic at t divides the tangent at the split in the ratio t : 1 - t.
            let t = before / (before + after);
            let whole = CubicBez::new(
                a.p0,
                a.p0 + (a.p1 - a.p0) / t,
                b.p3 + (b.p2 - b.p3) / (1. - t),
                b.p3,
            );
            let matches = |part: CubicBez, original: CubicBez| {
                [
                    (part.p0, original.p0),
                    (part.p1, original.p1),
                    (part.p2, original.p2),
                    (part.p3, original.p3),
                ]
                .into_iter()
                .all(|(x, y)| x.distance(y) <= tolerance * 4.)
            };
            (matches(whole.subsegment(0. ..t), a) && matches(whole.subsegment(t..1.), b))
                .then_some(PathSeg::Cubic(whole))
        }
        _ => None,
    }
}
