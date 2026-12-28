//! Turns a line with a width at every place into an outline to fill.
//!
//! Every part of an outline runs the same way round, so parts that overlap never cancel out under
//! the non-zero rule.

use super::spine::{V, v};
use ink_model::{Cap, Join};
use tiny_skia::PathBuilder;

/// A place on a line and half the width it has there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rib {
    pub at: V,
    pub into: V,
    pub out: V,
    /// Before and after a corner.
    pub half: [f64; 2],
}

#[derive(Clone, Copy)]
pub(super) struct Finish {
    pub join: Join,
    pub miter: f64,
    pub caps: [Cap; 2],
}

#[derive(Clone, Copy)]
struct Piece {
    from: V,
    /// Handles of a curve.
    by: Option<[V; 2]>,
    to: V,
}

impl Piece {
    fn line(from: V, to: V) -> Self {
        Self { from, by: None, to }
    }

    fn back(self) -> Self {
        Self {
            from: self.to,
            by: self.by.map(|[a, b]| [b, a]),
            to: self.from,
        }
    }
}

fn start(out: &mut PathBuilder, at: V) {
    out.move_to(at.x as f32, at.y as f32);
}

fn push(out: &mut PathBuilder, piece: Piece) {
    let to = piece.to;
    match piece.by {
        None if (piece.to - piece.from).length() < 1e-9 => {}
        None => out.line_to(to.x as f32, to.y as f32),
        Some([a, b]) => out.cubic_to(
            a.x as f32,
            a.y as f32,
            b.x as f32,
            b.y as f32,
            to.x as f32,
            to.y as f32,
        ),
    }
}

/// How one stretch between two ribs begins and ends.
struct Span {
    from: V,
    to: V,
    /// Directions its two sides are measured across.
    ends: [V; 2],
    half: [f64; 2],
    curved: bool,
}

impl Span {
    fn between(a: &Rib, b: &Rib) -> Option<Self> {
        let chord = (b.at - a.at).unit()?;
        let half = [a.half[1], b.half[0]];
        // Where a line turns tighter than its own width, one side would run backwards.
        let advances = [1., -1.].into_iter().all(|side| {
            let from = a.at + a.out.normal() * (half[0] * side);
            let to = b.at + b.into.normal() * (half[1] * side);
            (to - from).dot(chord) > 0.
        });
        let ahead = a.out.dot(chord) > 0.5 && b.into.dot(chord) > 0.5;
        let curved = advances && ahead;
        Some(Self {
            from: a.at,
            to: b.at,
            ends: if curved { [a.out, b.into] } else { [chord; 2] },
            half,
            curved,
        })
    }

    fn side(&self, side: f64, slope: [f64; 2]) -> Piece {
        let [a, b] = self.ends;
        let from = self.from + a.normal() * (self.half[0] * side);
        let to = self.to + b.normal() * (self.half[1] * side);
        let Some(chord) = (to - from).unit().filter(|_| self.curved) else {
            return Piece::line(from, to);
        };
        let lean = |along: V, slope: f64| {
            let lean = (along + along.normal() * (slope * side)).unit();
            lean.unwrap_or(along)
        };
        let (a, b) = (lean(a, slope[0]), lean(b, slope[1]));
        if a.dot(chord) > 0.999_999 && b.dot(chord) > 0.999_999 {
            return Piece::line(from, to);
        }
        let third = (to - from).length() / 3.;
        Piece {
            from,
            by: Some([from + a * third, to - b * third]),
            to,
        }
    }
}

/// An arc around `middle` between two arms, passing `ahead` when they point opposite ways.
fn arc(pieces: &mut Vec<Piece>, middle: V, a: V, b: V, ahead: V, depth: u8) {
    let (la, lb) = (a.length(), b.length());
    let (Some(ua), Some(ub)) = (a.unit(), b.unit()) else {
        pieces.push(Piece::line(middle + a, middle + b));
        return;
    };
    let cos = ua.dot(ub).clamp(-1., 1.);
    if cos < 0.5 && depth < 3 {
        let half = (ua + ub).unit().filter(|_| cos > -0.999_999);
        let half = half.unwrap_or(ahead) * ((la + lb) / 2.);
        arc(pieces, middle, a, half, ahead, depth + 1);
        arc(pieces, middle, half, b, ahead, depth + 1);
        return;
    }
    let turn = ua.cross(ub).signum();
    let handle = 4. / 3. * (cos.acos() / 4.).tan();
    pieces.push(Piece {
        from: middle + a,
        by: Some([
            middle + a + ua.normal() * (turn * handle * la),
            middle + b - ub.normal() * (turn * handle * lb),
        ]),
        to: middle + b,
    });
}

/// Goes from the end of one stretch to the start of the next on one side.
fn joint(pieces: &mut Vec<Piece>, a: &Span, b: &Span, side: f64, finish: &Finish, sharp: bool) {
    let middle = a.to;
    let (from, to) = (a.ends[1], b.ends[0]);
    let (u, w) = (from.normal() * side, to.normal() * side);
    let (h, g) = (a.half[1], b.half[0]);
    let (arm, next) = (u * h, w * g);
    let gap = (next - arm).length();
    if gap <= h.max(g) * 1e-6 {
        return;
    }
    let turn = from.cross(to);
    if turn.abs() < 1e-6 && from.dot(to) > 0. {
        pieces.push(Piece::line(middle + arm, middle + next));
        return;
    }
    if turn * side > 0. {
        pieces.push(Piece::line(middle + arm, middle));
        pieces.push(Piece::line(middle, middle + next));
        return;
    }
    let join = if sharp { finish.join } else { Join::Round };
    match join {
        Join::Round => arc(pieces, middle, arm, next, from, 0),
        Join::Bevel => pieces.push(Piece::line(middle + arm, middle + next)),
        Join::Miter => {
            let across = u.cross(w);
            let tip = v(h * w.y - g * u.y, g * u.x - h * w.x) * (1. / across);
            let fits = across.abs() > 1e-6
                && tip.dot(from) > 0.
                && tip.dot(to) < 0.
                && tip.length() <= finish.miter * h.max(g);
            if fits {
                pieces.push(Piece::line(middle + arm, middle + tip));
                pieces.push(Piece::line(middle + tip, middle + next));
            } else {
                pieces.push(Piece::line(middle + arm, middle + next));
            }
        }
    }
}

/// The end of an open line, from one side to the other. `ahead` points out of it.
fn cap(pieces: &mut Vec<Piece>, at: V, arm: V, ahead: V, cap: Cap) {
    let half = arm.length();
    match cap {
        Cap::Round if half > 0. => arc(pieces, at, arm, -arm, ahead, 0),
        Cap::Square => {
            let out = ahead * half;
            pieces.push(Piece::line(at + arm, at + arm + out));
            pieces.push(Piece::line(at + arm + out, at - arm + out));
            pieces.push(Piece::line(at - arm + out, at - arm));
        }
        _ => pieces.push(Piece::line(at + arm, at - arm)),
    }
}

pub(super) fn ribbon(out: &mut PathBuilder, ribs: &[Rib], closed: bool, finish: &Finish) {
    // How fast the line gets wider at each end of a stretch.
    let slope = |index: usize, end: usize| {
        let rib = &ribs[index];
        let even = rib.half[0] == rib.half[1] && rib.into.dot(rib.out) > 0.9995;
        let (a, b) = if even && index > 0 && index + 1 < ribs.len() {
            (index - 1, index + 1)
        } else if end == 0 {
            (index, index + 1)
        } else {
            (index - 1, index)
        };
        let run = (a..b).map(|i| (ribs[i + 1].at - ribs[i].at).length());
        let run: f64 = run.sum();
        if run > 0. {
            (ribs[b].half[0] - ribs[a].half[1]) / run
        } else {
            0.
        }
    };
    let spans: Vec<(Span, [f64; 2], bool)> = (1..ribs.len())
        .filter_map(|index| {
            let (a, b) = (&ribs[index - 1], &ribs[index]);
            let span = Span::between(a, b)?;
            let sharp = b.into.dot(b.out) < 0.9995;
            Some((span, [slope(index - 1, 0), slope(index, 1)], sharp))
        })
        .collect();
    let (Some((first, ..)), Some((last, ..))) = (spans.first(), spans.last()) else {
        return;
    };
    let [left, right] = [1., -1.].map(|side| {
        let mut pieces = Vec::with_capacity(spans.len() + 8);
        for (index, (span, slope, sharp)) in spans.iter().enumerate() {
            pieces.push(span.side(side, *slope));
            match spans.get(index + 1) {
                Some((next, ..)) => joint(&mut pieces, span, next, side, finish, *sharp),
                None if closed => joint(&mut pieces, span, first, side, finish, *sharp),
                None => {}
            }
        }
        pieces
    });
    let mut ends = [Vec::new(), Vec::new()];
    if !closed {
        let arm = last.ends[1].normal() * last.half[1];
        cap(&mut ends[0], last.to, arm, last.ends[1], finish.caps[1]);
        let arm = -first.ends[0].normal() * first.half[0];
        cap(
            &mut ends[1],
            first.from,
            arm,
            -first.ends[0],
            finish.caps[0],
        );
    }
    let [far, near] = ends;
    start(out, left[0].from);
    left.iter().chain(&far).for_each(|piece| push(out, *piece));
    if closed {
        out.close();
        start(out, right[right.len() - 1].to);
    }
    let back = right.iter().rev().map(|piece| piece.back());
    back.chain(near).for_each(|piece| push(out, piece));
    out.close();
}

/// A shape with straight sides, turned the way ribbons run.
pub(super) fn polygon(out: &mut PathBuilder, mut points: Vec<V>) {
    let next = |i: usize| points[(i + 1) % points.len()];
    let area: f64 = (0..points.len()).map(|i| points[i].cross(next(i))).sum();
    if area > 0. {
        points.reverse();
    }
    start(out, points[0]);
    for pair in points.windows(2) {
        push(out, Piece::line(pair[0], pair[1]));
    }
    out.close();
}

/// An ellipse from its two half axes, turned the way ribbons run.
pub(super) fn ellipse(out: &mut PathBuilder, at: V, a: V, b: V) {
    oval(out, at, a, if a.cross(b) > 0. { -b } else { b });
}

pub(super) fn oval(out: &mut PathBuilder, at: V, a: V, b: V) {
    const ARC: f64 = 0.552_284_749_8;
    start(out, at + a);
    for (from, to) in [(a, b), (b, -a), (-a, -b), (-b, a)] {
        push(
            out,
            Piece {
                from: at + from,
                by: Some([at + from + to * ARC, at + to + from * ARC]),
                to: at + to,
            },
        );
    }
    out.close();
}
