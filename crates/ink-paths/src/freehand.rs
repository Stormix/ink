use ink_model::{Contour, PathData, Point};
use kurbo::{Line, ParamCurveNearest};

use crate::convert::{corner, k, p};

/// Fit an open path to document coordinates with a one-screen-pixel tolerance.
pub fn freehand(samples: &[Point], zoom: f32) -> Option<PathData> {
    if samples.len() < 2 || !zoom.is_finite() || zoom <= 0. {
        return None;
    }
    let tolerance = 1. / f64::from(zoom);
    let start = k(samples[0]);
    if samples.iter().all(|&at| start.distance(k(at)) <= tolerance) {
        return None;
    }

    // Douglas–Peucker with balanced splits after unusually deep subdivisions. A long
    // zigzag can otherwise peel off a single sample at a time and take quadratic work.
    let mut anchors = vec![corner(samples[0])];
    let mut pending = vec![(0, samples.len() - 1, 0)];
    let depth_limit = 2 * samples.len().ilog2();
    while let Some((first, last, depth)) = pending.pop() {
        let line = Line::new(k(samples[first]), k(samples[last]));
        let mut worst = tolerance * tolerance;
        let mut split = None;
        for i in first + 1..last {
            let distance = line.nearest(k(samples[i]), 0.).distance_sq;
            if distance > worst {
                worst = distance;
                split = Some(i);
            }
        }
        if let Some(i) = split {
            let i = if depth < depth_limit {
                i
            } else {
                first.midpoint(last)
            };
            pending.push((i, last, depth + 1));
            pending.push((first, i, depth + 1));
        } else if samples[last] != samples[first] {
            anchors.push(corner(samples[last]));
        }
    }

    for i in 1..anchors.len() - 1 {
        let at = k(anchors[i].position);
        let before = at - k(anchors[i - 1].position);
        let after = k(anchors[i + 1].position) - at;
        let (a, b) = (before.normalize(), after.normalize());
        // Keep deliberate corners. Limit each smooth handle's departure from the
        // sampled line so long segments cannot bow out by more than a pixel.
        if a.dot(b) > 0.5 {
            let tangent = (a + b).normalize();
            let limit = tolerance / tangent.cross(a).abs();
            let anchor = &mut anchors[i];
            anchor.incoming = Some(p(at - tangent * (before.hypot() / 3.).min(limit)));
            anchor.outgoing = Some(p(at + tangent * (after.hypot() / 3.).min(limit)));
            anchor.smooth = true;
        }
    }
    Some(PathData {
        contours: vec![Contour {
            anchors,
            closed: false,
        }],
    })
}
