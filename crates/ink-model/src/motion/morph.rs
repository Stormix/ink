//! One shape on its way to another.
//!
//! Contours pair up in order, and one without a partner grows out of a point. Two contours with as
//! many anchors pair those up. Otherwise each gets an anchor wherever the other has one along its
//! length, which leaves both shapes as they were.

use super::*;
use curves::{Chain, Curve, P, mix};

/// Anchors closer along the contour than this are one place.
const SAME_PLACE: f64 = 1e-3;
/// Places compared to find where a closed contour should start.
const LOOKS: usize = 24;
/// The most starts to try.
const STARTS: usize = 64;

impl Outline {
    /// The shape part of the way to another. A spring takes it past the end.
    pub fn toward(&self, to: &Self, along: f32) -> Self {
        if along == 0. || self == to {
            return self.clone();
        }
        if along == 1. {
            return to.clone();
        }
        let chains = |outline: &Self| -> Vec<Chain> {
            outline.path().contours.iter().map(Chain::of).collect()
        };
        let (mut from, mut to) = (chains(self), chains(to));
        // Reversing all contours at once keeps holes open.
        let turn = |chains: &[Chain]| {
            let closed = chains.iter().filter(|chain| chain.closed);
            closed.map(Chain::area).sum::<f64>()
        };
        if turn(&from) * turn(&to) < 0. {
            to = to.iter().map(Chain::reversed).collect();
        }
        fill(&mut from, &to);
        fill(&mut to, &from);
        let pairs = from.into_iter().zip(to);
        let contours = pairs.map(|(from, to)| between(from, to, along.into()));
        Self::new(&PathData {
            contours: contours.collect(),
        })
    }
}

/// Adds a point for every contour that only the other shape has.
fn fill(chains: &mut Vec<Chain>, other: &[Chain]) {
    for partner in other.iter().skip(chains.len()) {
        let middle = partner.middle();
        chains.push(Chain {
            curves: vec![Curve::line(middle, middle); partner.curves.len()],
            closed: partner.closed,
        });
    }
}

fn between(from: Chain, mut to: Chain, along: f64) -> Contour {
    // An open contour has no curve back to its start, so a closed one keeps its own as a side.
    let closed = from.closed && to.closed;
    if closed {
        to = started(&from, to);
    }
    let (from, to) = if from.curves.len() == to.curves.len() {
        (from.curves, to.curves)
    } else {
        matched(&from, &to)
    };
    let mixed = from.iter().zip(&to).map(|(from, to)| Curve {
        at: std::array::from_fn(|index| mix(from.at[index], to.at[index], along)),
        is_line: from.is_line && to.is_line,
    });
    let chain = Chain {
        curves: mixed.collect(),
        closed,
    };
    chain.contour()
}

/// Starts a closed contour at the anchor that has the least far to go, so it doesn't twist.
fn started(from: &Chain, mut to: Chain) -> Chain {
    let look = |chain: &Chain, shares: &[f64], share: f64| -> P {
        let (index, t) = chain.at(shares, share);
        chain.curves[index].place(t)
    };
    let (own, other) = (from.shares(), to.shares());
    let step = |look: usize| look as f64 / LOOKS as f64;
    let goals: Vec<P> = (0..LOOKS).map(|at| look(from, &own, step(at))).collect();
    let cost = |start: f64| -> f64 {
        let places = (0..LOOKS).map(|at| look(&to, &other, (start + step(at)).fract()));
        let pairs = places.zip(&goals);
        pairs
            .map(|(a, b)| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2))
            .sum()
    };
    let count = to.curves.len();
    let mut best = (cost(0.), 0);
    for index in (1..count).step_by(count.div_ceil(STARTS)) {
        let cost = cost(other[index - 1]);
        // The first anchor stays the start when another is no real gain.
        if cost < best.0 * 0.999 - 1e-9 {
            best = (cost, index);
        }
    }
    to.curves.rotate_left(best.1);
    to
}

/// Cuts both contours wherever either has an anchor.
fn matched(from: &Chain, to: &Chain) -> (Vec<Curve>, Vec<Curve>) {
    let (own, other) = (from.shares(), to.shares());
    let inner = |shares: &[f64]| shares[..shares.len() - 1].to_vec();
    let (a, b) = (inner(&own), inner(&other));
    // Each place as it is along one contour and along the other.
    let mut places: Vec<[f64; 2]> = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let next = [a.get(i), b.get(j)].map(|share| share.copied().unwrap_or(f64::INFINITY));
        if (next[0] - next[1]).abs() < SAME_PLACE {
            places.push(next);
            (i, j) = (i + 1, j + 1);
        } else if next[0] < next[1] {
            places.push([next[0]; 2]);
            i += 1;
        } else {
            places.push([next[1]; 2]);
            j += 1;
        }
    }
    let cut = |chain: &Chain, shares: &[f64], side: usize| -> Vec<Curve> {
        let mut out = Vec::with_capacity(places.len() + 1);
        let mut rest = chain.curves.iter().copied().zip(shares.iter().copied());
        let Some((mut curve, mut end)) = rest.next() else {
            return out;
        };
        let mut start = 0.;
        for place in &places {
            let share = place[side];
            if (end - share).abs() < 1e-9 {
                out.push(curve);
                start = end;
                if let Some(next) = rest.next() {
                    (curve, end) = next;
                }
                continue;
            }
            let part = ((share - start) / (end - start).max(1e-12)).clamp(0., 1.);
            let [head, tail] = curve.split(curve.after(part * curve.length()));
            out.push(head);
            (curve, start) = (tail, share);
        }
        out.push(curve);
        out
    };
    (cut(from, &own, 0), cut(to, &other, 1))
}
