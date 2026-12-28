//! Strokes with a width profile, brush, arrowheads or wiggle, as one outline to fill. It is worked
//! out in the layer's own space from lengths that scale with the layer, never from the zoom.

use super::{
    Clip, Line, Trace,
    ribbon::{Finish, Rib, ellipse, polygon, ribbon},
    spine::{Spine, Spot, V, chance, drift, smooth, v},
};
use crate::{Item, geometry, style, style::Shape};
use ink_model::{ArrowKind, Arrowhead, Brush, BrushKind, Cap, Drawn, Rect, StrokeAlign, Strokes};
use tiny_skia::{FillRule, Path, PathBuilder, PathSegment};

/// Most dashes or dots on one contour. Longer ones are drawn solid, or with more space between.
const MOST: f64 = 4000.;

/// The paths to follow, each with its width.
type Lines = Vec<(Path, f64)>;

pub(super) fn trace<'a>(item: &Item, shape: Shape, strokes: &Strokes) -> Option<Trace<'a>> {
    let plain = |path, rule| {
        Some(Trace {
            line: Line::Area(path, rule),
            clip: None,
        })
    };
    let width = strokes.widest();
    let range = item.part_drawn();
    // Arrowheads sit on the ends of a path, where there is no inside.
    let free = strokes.art.has_arrows() && item.outline.as_deref().is_some_and(is_open);
    let align = if free {
        StrokeAlign::Center
    } else {
        strokes.align
    };
    let by = match align {
        StrokeAlign::Inside => -width / 2.,
        StrokeAlign::Center => 0.,
        StrokeAlign::Outside => width / 2.,
    };
    match shape {
        Shape::Box(rect, radii) if strokes.uniform().is_none() => {
            let lines = sides(rect, geometry::corner(rect, radii).0, strokes);
            plain(draw(lines, strokes, false, range)?.0, FillRule::Winding)
        }
        Shape::Box(..) | Shape::Ellipse(_) => {
            if align == StrokeAlign::Inside && shape.is_swallowed(width) && range.is_none() {
                let (path, rule) = style::outline(item, shape)?;
                return plain(path.into_owned(), rule);
            }
            let line = match shape.grow(by) {
                // Skia subdivides an oval according to its absolute size. Use the same
                // four curves at every scale so lengths and dash positions scale together.
                Shape::Ellipse(rect) => {
                    let mut path = PathBuilder::new();
                    let rx = f64::from(rect.width) / 2.;
                    let ry = f64::from(rect.height) / 2.;
                    let center = v(f64::from(rect.x) + rx, f64::from(rect.y) + ry);
                    super::ribbon::oval(&mut path, center, v(rx, 0.), v(0., ry));
                    path.finish()?
                }
                grown => style::outline(item, grown)?.0.into_owned(),
            };
            let (path, _) = draw(vec![(line, width.into())], strokes, false, range)?;
            plain(path, FillRule::Winding)
        }
        Shape::Curves | Shape::Glyphs => {
            let (line, rule) = style::outline(item, shape)?;
            let line = line.into_owned();
            if align == StrokeAlign::Center {
                let (path, _) = draw(vec![(line, width.into())], strokes, false, range)?;
                return plain(path, FillRule::Winding);
            }
            // Both sides are drawn and one is cut off, along the line once it wiggles.
            let lines = vec![(line, f64::from(width) * 2.)];
            let (path, middle) = draw(lines, strokes, true, range)?;
            Some(Trace {
                line: Line::Area(path, FillRule::Winding),
                clip: Some(Clip {
                    path: middle?,
                    rule,
                    inside: align == StrokeAlign::Inside,
                }),
            })
        }
    }
}

fn is_open(path: &Path) -> bool {
    let count = |found: fn(&PathSegment) -> bool| path.segments().filter(found).count();
    count(|segment| matches!(segment, PathSegment::MoveTo(_)))
        > count(|segment| matches!(segment, PathSegment::Close))
}

/// One straight line per edge with a width. Rounded corners between them stay open.
fn sides(rect: Rect, radii: [f32; 4], strokes: &Strokes) -> Lines {
    let (outset, inset) = (strokes.outset(), strokes.inset());
    let shift: [f32; 4] = std::array::from_fn(|i| (outset[i] - inset[i]) / 2.);
    let [left, top] = [rect.x, rect.y];
    let [right, bottom] = [rect.x + rect.width, rect.y + rect.height];
    // A square corner reaches as far as the edge it meets.
    let reach = |corner: usize, side: usize| {
        if radii[corner] > 0. {
            -radii[corner]
        } else {
            outset[side]
        }
    };
    let ends = [
        (
            left - reach(0, 3),
            top - shift[0],
            right + reach(1, 1),
            top - shift[0],
        ),
        (
            right + shift[1],
            top - reach(1, 0),
            right + shift[1],
            bottom + reach(2, 2),
        ),
        (
            right + reach(2, 1),
            bottom + shift[2],
            left - reach(3, 3),
            bottom + shift[2],
        ),
        (
            left - shift[3],
            bottom + reach(3, 2),
            left - shift[3],
            top - reach(0, 0),
        ),
    ];
    let line = |(ax, ay, bx, by): (f32, f32, f32, f32)| {
        let mut path = PathBuilder::new();
        path.move_to(ax, ay);
        path.line_to(bx, by);
        path.finish()
    };
    let lines = ends.into_iter().zip(strokes.widths);
    lines
        .filter(|(_, width)| *width > 0.)
        .filter_map(|(ends, width)| Some((line(ends)?, width.into())))
        .collect()
}

/// The outline of the stroke, and the line in its middle. `halved` when half of it will be cut off.
fn draw(
    lines: Lines,
    strokes: &Strokes,
    halved: bool,
    range: Option<Drawn>,
) -> Option<(Path, Option<Path>)> {
    let art = &strokes.art;
    let (mut out, mut middle) = (PathBuilder::new(), PathBuilder::new());
    let mut stream = 0;
    for (path, width) in lines {
        let own = if halved { width / 2. } else { width };
        let mut step = f64::INFINITY;
        if let Some(wiggle) = art.wiggle {
            step = f64::from(wiggle.length) / 16.;
        }
        if art
            .brush
            .is_some_and(|brush| brush.kind == BrushKind::Bristle)
        {
            step = step.min(own);
        }
        for mut spine in Spine::trace(&path, step) {
            if art.width_profile.is_some() {
                spine.refine(spine.length() / 48.);
            }
            stream += 1;
            let pen = Pen {
                strokes,
                width,
                own,
                halved,
                stream,
                range,
            };
            pen.contour(&mut out, &mut middle, spine);
        }
    }
    Some((out.finish()?, middle.finish()))
}

struct Pen<'a> {
    strokes: &'a Strokes,
    /// What is drawn, and the stroke's own width.
    width: f64,
    own: f64,
    halved: bool,
    stream: u64,
    /// The part of the contour that shows.
    range: Option<Drawn>,
}

impl Pen<'_> {
    fn contour(&self, out: &mut PathBuilder, middle: &mut PathBuilder, mut spine: Spine) {
        let art = &self.strokes.art;
        let arrows = if spine.closed {
            [None; 2]
        } else {
            [art.start_arrow, art.end_arrow]
        };
        let sizes = arrows.map(|arrow| arrow.map_or(0., |arrow| f64::from(arrow.size) * self.own));
        if let Some(wiggle) = &art.wiggle {
            spine.wiggle(wiggle, self.stream, sizes);
        }
        if self.halved {
            spine.draw(middle);
        }
        let length = spine.length();
        let range = self.range.unwrap_or_default();
        let ends = [range.start, range.end].map(|share| length * f64::from(share));
        let shown = ends[1] - ends[0];
        if shown <= 0. {
            return;
        }
        let mut trims = [0, 1].map(|end| {
            arrows[end].map_or(0., |arrow| match arrow.kind {
                ArrowKind::Line => self.own * std::f64::consts::FRAC_1_SQRT_2,
                ArrowKind::Triangle => sizes[end] * 0.9,
                ArrowKind::Bar => self.own / 2.,
                ArrowKind::Circle | ArrowKind::Diamond => 0.,
            })
        });
        for (end, arrow) in arrows.into_iter().enumerate() {
            if let Some(arrow) = arrow {
                self.arrow(out, &spine, arrow, end == 1, ends);
            }
        }
        let trimmed = trims[0] + trims[1];
        if trimmed >= shown {
            if arrows.iter().flatten().count() == 2 {
                return;
            }
            trims = trims.map(|trim| trim.min(shown));
        }
        let (from, to) = (ends[0] + trims[0], ends[1] - trims[1]);
        if to - from <= length * 1e-9 {
            return;
        }
        let dots = art.brush.filter(|brush| brush.kind == BrushKind::Dots);
        for (from, to) in self.dashes(trims[0], from, to) {
            match (dots, art.brush) {
                (Some(brush), _) => self.dots(out, &spine, &brush, from, to),
                (None, Some(brush)) if brush.kind == BrushKind::Bristle => {
                    self.bristles(
                        out,
                        &spine,
                        &brush,
                        from,
                        to,
                        arrows.map(|own| own.is_some()),
                    );
                }
                _ => self.line(out, &spine, from, to, arrows.map(|own| own.is_some())),
            }
        }
    }

    /// The parts of a contour that dashes leave, which is all of it without any. The first dash
    /// starts at `base`, wherever the part begins.
    fn dashes(&self, base: f64, from: f64, to: f64) -> Vec<(f64, f64)> {
        let mut pattern: Vec<f64> = self
            .strokes
            .dashes
            .iter()
            .map(|dash| (*dash).into())
            .collect();
        if pattern.len() % 2 == 1 {
            pattern.extend_from_within(..);
        }
        let period: f64 = pattern.iter().sum();
        if period <= 0. || (to - from) / period * pattern.len() as f64 > MOST * 2. {
            return vec![(from, to)];
        }
        let mut at = base - f64::from(self.strokes.dash_offset).rem_euclid(period);
        let mut out = Vec::new();
        while at < to {
            for (index, length) in pattern.iter().enumerate() {
                let end = at + length;
                // A dash without a length still shows its round or square caps.
                if index % 2 == 0 && end >= from && at < to {
                    let least = self.own * 1e-3;
                    let start = at.max(from);
                    out.push((start, end.min(to).max((start + least).min(to))));
                }
                at = end;
            }
        }
        out.retain(|(start, end)| end > start);
        out
    }

    /// Half the width at a distance along the contour.
    fn half(&self, spine: &Spine, s: f64) -> f64 {
        let share = (s / spine.length()) as f32;
        self.width / 2. * f64::from(self.strokes.art.width_at(share))
    }

    fn finish(&self, whole: [bool; 2]) -> Finish {
        Finish {
            join: self.strokes.join,
            miter: self.strokes.miter.into(),
            caps: whole.map(|flat| if flat { Cap::Butt } else { self.strokes.cap }),
        }
    }

    fn line(&self, out: &mut PathBuilder, spine: &Spine, from: f64, to: f64, arrows: [bool; 2]) {
        let nib = self
            .strokes
            .art
            .brush
            .filter(|brush| brush.kind == BrushKind::Nib);
        let rib = |spot: &Spot| {
            let half = self.half(spine, spot.s);
            let across = |along: V| half * nib.map_or(1., |brush| breadth(&brush, along));
            Rib {
                at: spot.at,
                into: spot.into,
                out: spot.out,
                half: [across(spot.into), across(spot.out)],
            }
        };
        let length = spine.length();
        let whole = from <= 0. && to >= length;
        if whole && spine.closed {
            let ribs: Vec<_> = spine.spots.iter().map(rib).collect();
            let [a, b] = [ribs[0].half[1], ribs[ribs.len() - 1].half[1]];
            if (a - b).abs() <= self.width * 1e-4 {
                return ribbon(out, &ribs, true, &self.finish([false; 2]));
            }
        }
        // A closed contour whose width jumps where it meets itself ends flat on both sides.
        let meets_itself = spine.closed && self.range.is_none();
        let flat = [
            from <= 0. && meets_itself || arrows[0] && self.meets(spine, from, 0),
            to >= length && meets_itself || arrows[1] && self.meets(spine, to, 1),
        ];
        let ribs: Vec<_> = spine.piece(from, to).iter().map(rib).collect();
        ribbon(out, &ribs, false, &self.finish(flat));
    }

    /// Whether a place on the line is inside the arrowhead at one end.
    fn meets(&self, spine: &Spine, s: f64, end: usize) -> bool {
        let art = &self.strokes.art;
        let arrow = [art.start_arrow, art.end_arrow][end];
        let range = self.range.unwrap_or_default();
        let length = spine.length();
        let ends = [range.start, range.end].map(|share| length * f64::from(share));
        let away = [s - ends[0], ends[1] - s][end];
        arrow.is_some_and(|arrow| away <= f64::from(arrow.size) * self.own * 0.95)
    }

    fn bristles(
        &self,
        out: &mut PathBuilder,
        spine: &Spine,
        brush: &Brush,
        from: f64,
        to: f64,
        arrows: [bool; 2],
    ) {
        let count = i64::from(brush.bristles) * if self.halved { 2 } else { 1 };
        let gaps = f64::from(brush.gaps);
        let length = spine.length();
        let whole = spine.closed && from <= 0. && to >= length;
        let spots = if whole {
            spine.spots.clone()
        } else {
            spine.piece(from, to)
        };
        // A bristle leaves the paper for about this long.
        let stretch = self.own * 5.;
        for index in 0..count {
            let luck = |what: i64| chance(brush.seed, self.stream, index * 8 + what);
            let hair = self.stream.wrapping_mul(0x1_0001) ^ ((index as u64 + 1) << 32);
            let lane = 1. - 1. / count as f64;
            let place = (index as f64 + 0.5) / count as f64 * 2. - 1.;
            let place = (place + (luck(0) - 0.5) / count as f64).clamp(-lane, lane);
            let thick = (0.9 + 0.4 * luck(1)) / count as f64;
            let ragged = [luck(2), luck(3)].map(|share| share * self.own * 1.5);
            let press = |s: f64| {
                let mut press = 1.;
                if gaps > 0. {
                    let noise = |s: f64| drift(brush.seed, hair, s / stretch);
                    let noise = spine.closed_mix(s, stretch, noise);
                    press = smooth((noise - gaps) / 0.2 + 0.5);
                }
                if !whole {
                    for (end, left) in [s - from, to - s].into_iter().enumerate() {
                        if !arrows[end] {
                            press *= smooth(left / ragged[end].max(1e-9));
                        }
                    }
                }
                press
            };
            let ribs: Vec<Rib> = spots
                .iter()
                .map(|spot| {
                    let along = spot.along();
                    let half = self.half(spine, spot.s);
                    let sharp = along.dot(spot.out).max(0.5);
                    Rib {
                        at: spot.at + along.normal() * (place * half / sharp),
                        into: spot.into,
                        out: spot.out,
                        half: [half * thick * press(spot.s); 2],
                    }
                })
                .collect();
            let finish = self.finish([true; 2]);
            if whole && ribs.iter().all(|rib| rib.half[0] > 0.) {
                let gap = (ribs[0].half[0] - ribs[ribs.len() - 1].half[0]).abs();
                if gap <= self.width * 1e-4 {
                    ribbon(out, &ribs, true, &finish);
                    continue;
                }
            }
            let mut first = 0;
            for index in 1..=ribs.len() {
                // Where the bristle is off the paper on both sides, the line stops.
                let lifted = index == ribs.len()
                    || ribs[index - 1].half[0] <= 0. && ribs[index].half[0] <= 0.;
                if lifted {
                    if index - first > 1 {
                        ribbon(out, &ribs[first..index], false, &finish);
                    }
                    first = index;
                }
            }
        }
    }

    fn dots(&self, out: &mut PathBuilder, spine: &Spine, brush: &Brush, from: f64, to: f64) {
        let run = to - from;
        let space = (f64::from(brush.spacing) * self.own).max(run / MOST);
        let around = spine.closed && from <= 0. && to >= spine.length();
        // Dots end where the line does, or go round evenly.
        let count = (run / space).round().max(1.);
        let space = run / count;
        let dots = count as i64 + i64::from(!around);
        let (sin, cos) = f64::from(brush.angle).to_radians().sin_cos();
        let scatter = f64::from(brush.scatter);
        for index in 0..dots {
            let s = (from + index as f64 * space).min(to);
            let index = index + (from / space).round() as i64;
            let luck = |what: i64| chance(brush.seed, self.stream, index * 4 + what);
            let spot = spine.at(s);
            let side = (luck(0) * 2. - 1.) * scatter * self.own;
            let half = self.half(spine, s) * (1. - scatter * 0.6 * luck(1));
            let short = half * f64::from(brush.roundness).max(0.02);
            if half > 0. {
                let at = spot.at + spot.along().normal() * side;
                ellipse(out, at, v(cos, sin) * half, v(-sin, cos) * short);
            }
        }
    }

    /// A head on one of the `ends` of what shows, given as distances along the line.
    fn arrow(
        &self,
        out: &mut PathBuilder,
        spine: &Spine,
        arrow: Arrowhead,
        last: bool,
        ends: [f64; 2],
    ) {
        let size = f64::from(arrow.size) * self.own;
        let [start, end] = ends;
        let (tip, behind) = if last {
            (spine.at(end), spine.at((end - size).max(start)))
        } else {
            (spine.at(start), spine.at((start + size).min(end)))
        };
        // Along the part of the line under the head, so that a curve runs into its middle.
        let straight = if last { tip.into } else { -tip.out };
        let centred = matches!(arrow.kind, ArrowKind::Circle | ArrowKind::Diamond);
        let ahead = (tip.at - behind.at)
            .unit()
            .filter(|_| !centred)
            .unwrap_or(straight);
        let place = |along: f64, side: f64| tip.at + ahead * along + ahead.normal() * side;
        let half = size / 2.;
        match arrow.kind {
            ArrowKind::Triangle => polygon(
                out,
                vec![place(0., 0.), place(-size, half), place(-size, -half)],
            ),
            ArrowKind::Diamond => polygon(
                out,
                vec![
                    place(half, 0.),
                    place(0., half),
                    place(-half, 0.),
                    place(0., -half),
                ],
            ),
            ArrowKind::Circle => ellipse(out, tip.at, ahead * half, ahead.normal() * half),
            ArrowKind::Bar => {
                let thick = self.own;
                let corners = [(0., half), (0., -half), (-thick, -half), (-thick, half)];
                polygon(out, corners.map(|(along, side)| place(along, side)).into());
            }
            ArrowKind::Line => {
                // A right angle with its point on the end of the path.
                let thick = self.own * std::f64::consts::FRAC_1_SQRT_2;
                for side in [1., -1.] {
                    let corners = [
                        (0., 0.),
                        (-half, half),
                        (-half - thick, half - thick),
                        (-thick * 2., 0.),
                    ];
                    let points = corners.map(|(along, across)| place(along, across * side));
                    polygon(out, points.into());
                }
            }
        }
    }
}

/// Width of a flat pen across the direction it is drawn in, as a share of its long side.
fn breadth(brush: &Brush, along: V) -> f64 {
    let (sin, cos) = f64::from(brush.angle).to_radians().sin_cos();
    let across = along.normal();
    let long = across.dot(v(cos, sin));
    let short = across.dot(v(-sin, cos)) * f64::from(brush.roundness).max(0.02);
    (long * long + short * short).sqrt()
}
