//! Glows, bevels and soft edges between two layers.

use super::mix::{color, number};
use ink_model::{Appearance, Bevel, Glow, SoftEdge};

/// Only what shows of them, to start an appearance from.
pub(super) fn of(look: &Appearance) -> Appearance {
    Appearance {
        outer_glow: look.outer_glow.clone().filter(Glow::shows),
        inner_glow: look.inner_glow.clone().filter(Glow::shows),
        bevel: look.bevel.clone().filter(Bevel::shows),
        soft_edge: look.soft_edge.filter(SoftEdge::shows),
        ..Appearance::default()
    }
}

/// Takes them off a layer that only has the stroke of another.
pub(super) fn clear(look: &mut Appearance) {
    look.outer_glow = None;
    look.inner_glow = None;
    look.bevel = None;
}

/// Both ends of an effect, where a missing one becomes the other without its strength.
fn ends<T: Clone>(from: Option<&T>, to: Option<&T>, idle: impl Fn(&mut T)) -> Option<(T, T)> {
    let still = |kept: &T| {
        let mut kept = kept.clone();
        idle(&mut kept);
        kept
    };
    match (from, to) {
        (Some(from), Some(to)) => Some((from.clone(), to.clone())),
        (Some(from), None) => Some((from.clone(), still(from))),
        (None, Some(to)) => Some((still(to), to.clone())),
        (None, None) => None,
    }
}

fn glow(from: Option<&Glow>, to: Option<&Glow>, at: f32) -> Option<Glow> {
    let (from, to) = ends(from, to, |glow| glow.opacity = 0.)?;
    Some(Glow {
        visible: true,
        color: color(&from.color, &to.color, at),
        blur: number(from.blur, to.blur, at),
        spread: number(from.spread, to.spread, at),
        opacity: number(from.opacity, to.opacity, at),
        blend: to.blend,
    })
}

fn bevel(from: Option<&Bevel>, to: Option<&Bevel>, at: f32) -> Option<Bevel> {
    let (from, to) = ends(from, to, |bevel| bevel.light = 0.)?;
    // A raised edge goes flat before it sinks.
    let signed = |bevel: &Bevel| {
        if bevel.sunken {
            -bevel.light
        } else {
            bevel.light
        }
    };
    let light = number(signed(&from), signed(&to), at);
    Some(Bevel {
        visible: true,
        sunken: light < 0.,
        depth: number(from.depth, to.depth, at),
        light: light.abs(),
        angle: number(from.angle, to.angle, at),
        highlight: color(&from.highlight, &to.highlight, at),
        shade: color(&from.shade, &to.shade, at),
    })
}

fn soft_edge(from: Option<&SoftEdge>, to: Option<&SoftEdge>, at: f32) -> Option<SoftEdge> {
    let (from, to) = ends(from, to, |edge| edge.depth = 0.)?;
    if from.side == to.side {
        return Some(SoftEdge {
            depth: number(from.depth, to.depth, at),
            ..to
        });
    }
    // One side becomes sharp before the other fades.
    Some(if at < 0.5 {
        SoftEdge {
            depth: from.depth * (1. - at * 2.),
            ..from
        }
    } else {
        SoftEdge {
            depth: to.depth * (at * 2. - 1.),
            ..to
        }
    })
}

pub(super) fn mix(look: &mut Appearance, from: &Appearance, to: &Appearance, at: f32) {
    look.outer_glow = glow(from.outer_glow.as_ref(), to.outer_glow.as_ref(), at);
    look.inner_glow = glow(from.inner_glow.as_ref(), to.inner_glow.as_ref(), at);
    look.bevel = bevel(from.bevel.as_ref(), to.bevel.as_ref(), at);
    look.soft_edge = soft_edge(from.soft_edge.as_ref(), to.soft_edge.as_ref(), at);
}
