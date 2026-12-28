//! Width profiles, brushes, arrowheads and wiggles between two strokes. An arrowhead or a wiggle
//! that only one of them has grows out of nothing.

use super::mix::number;
use ink_model::{Arrowhead, Brush, StrokeArt, StrokeStyle, WidthPoint, Wiggle};

/// Whether one stroke can turn into the other. Otherwise they fade.
pub(super) fn is_alike(from: &StrokeStyle, to: &StrokeStyle) -> bool {
    let (from, to) = (from.art(), to.art());
    let brushes = match (from.brush, to.brush) {
        (None, None) => true,
        (Some(from), Some(to)) => {
            (from.kind, from.seed, from.bristles) == (to.kind, to.seed, to.bristles)
        }
        _ => false,
    };
    let arrows = [
        (from.start_arrow, to.start_arrow),
        (from.end_arrow, to.end_arrow),
    ];
    let arrows = arrows.into_iter().all(|pair| match pair {
        (Some(from), Some(to)) => from.kind == to.kind,
        _ => true,
    });
    let wiggles = match (from.wiggle, to.wiggle) {
        (Some(from), Some(to)) => from.seed == to.seed,
        _ => true,
    };
    brushes && arrows && wiggles
}

/// The stroke between two that `is_alike` accepted.
pub(super) fn between(from: &StrokeStyle, to: &StrokeStyle, at: f32) -> StrokeArt {
    let (from, to) = (from.art(), to.art());
    StrokeArt {
        width_profile: profile(&from, &to, at),
        brush: from.brush.zip(to.brush).map(|(from, to)| Brush {
            angle: number(from.angle, to.angle, at),
            roundness: number(from.roundness, to.roundness, at),
            gaps: number(from.gaps, to.gaps, at),
            spacing: number(from.spacing, to.spacing, at),
            scatter: number(from.scatter, to.scatter, at),
            ..to
        }),
        start_arrow: arrow(from.start_arrow, to.start_arrow, at),
        end_arrow: arrow(from.end_arrow, to.end_arrow, at),
        wiggle: wiggle(from.wiggle, to.wiggle, at),
    }
}

fn profile(from: &StrokeArt, to: &StrokeArt, at: f32) -> Option<Vec<WidthPoint>> {
    let ends = [&from.width_profile, &to.width_profile];
    if ends.iter().all(|points| points.is_none()) {
        return None;
    }
    let mut places: Vec<f32> = ends
        .into_iter()
        .flatten()
        .flatten()
        .map(|point| point.at)
        .chain([0., 1.])
        .collect();
    places.sort_by(f32::total_cmp);
    places.dedup();
    let point = |place| WidthPoint {
        at: place,
        width: number(from.width_at(place), to.width_at(place), at),
    };
    Some(places.into_iter().map(point).collect())
}

fn arrow(from: Option<Arrowhead>, to: Option<Arrowhead>, at: f32) -> Option<Arrowhead> {
    let kind = to.or(from)?.kind;
    let size = |arrow: Option<Arrowhead>| arrow.map_or(0., |arrow| arrow.size);
    let size = number(size(from), size(to), at);
    (size > 0.).then_some(Arrowhead { kind, size })
}

fn wiggle(from: Option<Wiggle>, to: Option<Wiggle>, at: f32) -> Option<Wiggle> {
    let look = to.or(from)?;
    let size = |wiggle: Option<Wiggle>| wiggle.map_or(0., |wiggle| wiggle.size);
    let (first, last) = (from.unwrap_or(look), to.unwrap_or(look));
    Some(Wiggle {
        size: number(size(from), size(to), at),
        length: number(first.length, last.length, at),
        uneven: number(first.uneven, last.uneven, at),
        ..look
    })
}
