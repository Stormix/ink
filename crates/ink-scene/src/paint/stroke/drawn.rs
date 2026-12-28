//! A stroke that is only drawn from one place on each contour to another.

use super::spine::{Curve, bend, contours};
use crate::Item;
use ink_model::{Drawn, Strokes};
use tiny_skia::{Path, PathBuilder, Stroke, StrokeDash};

/// Straight pieces a curve is measured with.
const PIECES: usize = 32;
/// Dashes are cut from curves flattened for this many pixels per unit.
const DETAIL: f32 = 8.;

impl Item {
    /// The part of its stroke to draw, unless that is all of it.
    pub(crate) fn part_drawn(&self) -> Option<Drawn> {
        self.drawn.filter(|drawn| !drawn.is_whole())
    }
}

/// The part of a line that shows. Dashes stay where they are on the whole line, so they are cut
/// here and taken off the pen. `None` when nothing shows.
pub(super) fn part(path: &Path, pen: &mut Stroke, strokes: &Strokes, range: Drawn) -> Option<Path> {
    let dashes = pen.dash.take().map(|_| {
        let mut pattern = strokes.dashes.clone();
        if pattern.len() % 2 == 1 {
            pattern.extend_from_within(..);
        }
        pattern
    });
    let (start, end) = (f64::from(range.start), f64::from(range.end));
    let mut out = PathBuilder::new();
    for (curves, _) in contours(path) {
        let lengths: Vec<f64> = curves.iter().map(|curve| length(*curve)).collect();
        let total: f64 = lengths.iter().sum();
        let (from, to) = (start * total, end * total);
        if to - from <= total * 1e-9 {
            continue;
        }
        let mut own = PathBuilder::new();
        let mut begun = false;
        let mut before = 0.;
        for (curve, length) in curves.into_iter().zip(lengths) {
            let ends = [from - before, to - before].map(|place| place.clamp(0., length));
            before += length;
            if ends[1] <= ends[0] {
                continue;
            }
            let [a, b] = ends.map(|place| after(curve, length, place));
            let [first, c, d, last] = between(curve, a, b);
            if !begun {
                own.move_to(first.x as f32, first.y as f32);
                begun = true;
            }
            own.cubic_to(
                c.x as f32,
                c.y as f32,
                d.x as f32,
                d.y as f32,
                last.x as f32,
                last.y as f32,
            );
        }
        let Some(mut own) = own.finish() else {
            continue;
        };
        if let Some(pattern) = &dashes {
            let offset = strokes.dash_offset + from as f32;
            let dash = StrokeDash::new(pattern.clone(), offset);
            // A part inside a gap leaves nothing.
            let Some(dashed) = dash.and_then(|dash| own.dash(&dash, DETAIL)) else {
                continue;
            };
            own = dashed;
        }
        out.push_path(&own);
    }
    out.finish()
}

pub(super) fn sectors(path: &Path, frame: ink_model::Rect) -> Option<Path> {
    let mut out = PathBuilder::new();
    for (curves, _) in contours(path) {
        let start = curves.first()?[0];
        out.move_to(start.x as f32, start.y as f32);
        for [_, a, b, end] in curves {
            out.cubic_to(
                a.x as f32,
                a.y as f32,
                b.x as f32,
                b.y as f32,
                end.x as f32,
                end.y as f32,
            );
        }
        out.line_to(frame.x + frame.width / 2., frame.y + frame.height / 2.);
        out.close();
    }
    out.finish()
}

fn length(curve: Curve) -> f64 {
    pieces(curve).map(|(length, _)| length).sum()
}

/// Straight pieces along a curve, each with the parameter it ends at.
fn pieces(curve: Curve) -> impl Iterator<Item = (f64, f64)> {
    let mut last = curve[0];
    (1..=PIECES).map(move |piece| {
        let t = piece as f64 / PIECES as f64;
        let next = bend(curve, t);
        let length = (next - last).length();
        last = next;
        (length, t)
    })
}

/// The parameter at a distance along a curve.
fn after(curve: Curve, whole: f64, distance: f64) -> f64 {
    if distance <= 0. {
        return 0.;
    }
    if distance >= whole {
        return 1.;
    }
    let mut left = distance;
    for (length, t) in pieces(curve) {
        if left <= length {
            return t - (1. - left / length.max(1e-12)) / PIECES as f64;
        }
        left -= length;
    }
    1.
}

/// The part of a curve between two parameters.
fn between(curve: Curve, from: f64, to: f64) -> Curve {
    let cut = |[a, b, c, d]: Curve, t: f64| -> [Curve; 2] {
        let (ab, bc, cd) = (a.mix(b, t), b.mix(c, t), c.mix(d, t));
        let (abc, bcd) = (ab.mix(bc, t), bc.mix(cd, t));
        let middle = abc.mix(bcd, t);
        [[a, ab, abc, middle], [middle, bcd, cd, d]]
    };
    let [head, _] = cut(curve, to);
    if from <= 0. {
        return head;
    }
    cut(head, from / to)[1]
}
