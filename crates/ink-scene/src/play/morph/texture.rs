//! Noise and rough edges between two layers. One that only one layer has grows out of nothing.

use super::mix::{color, number};
use ink_model::{Appearance, Noise, RoughEdge};

pub(super) fn between(
    from: &Appearance,
    to: &Appearance,
    at: f32,
) -> (Option<Noise>, Option<RoughEdge>) {
    (
        noise(from.shown_noise(), to.shown_noise(), at),
        edge(from.shown_rough_edge(), to.shown_rough_edge(), at),
    )
}

fn noise(from: Option<&Noise>, to: Option<&Noise>, at: f32) -> Option<Noise> {
    let look = to.or(from)?;
    let opacity = |noise: Option<&Noise>| noise.map_or(0., |noise| noise.opacity);
    let mut mixed = Noise {
        opacity: number(opacity(from), opacity(to), at),
        ..look.clone()
    };
    if let (Some(from), Some(to)) = (from, to) {
        mixed.size = number(from.size, to.size, at);
        mixed.density = number(from.density, to.density, at);
        if from.colors.len() == to.colors.len() {
            let pairs = from.colors.iter().zip(&to.colors);
            mixed.colors = pairs.map(|(from, to)| color(from, to, at)).collect();
        }
    }
    Some(mixed)
}

fn edge(from: Option<&RoughEdge>, to: Option<&RoughEdge>, at: f32) -> Option<RoughEdge> {
    let look = *to.or(from)?;
    let depth = |edge: Option<&RoughEdge>| edge.map_or(0., |edge| edge.depth);
    let size = |edge: Option<&RoughEdge>| edge.map_or(look.size, |edge| edge.size);
    Some(RoughEdge {
        depth: number(depth(from), depth(to), at),
        size: number(size(from), size(to), at),
        ..look
    })
}
