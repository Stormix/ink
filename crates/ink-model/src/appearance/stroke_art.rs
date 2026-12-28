//! What makes a stroke more than an even line: a width that changes, a brush, arrowheads and a
//! wiggle. All of it is worked out from the path, the stroke's width and a seed, so the path stays
//! editable and the result is the same at any zoom and in every export.

use super::{StrokeStyle, unit};
use serde::{Deserialize, Serialize};

pub const MAX_WIDTH_POINTS: usize = 32;
/// Most a width profile can multiply the stroke's width by.
pub const MAX_WIDTH_FACTOR: f32 = 10.;
pub const MAX_STROKE_SEED: u32 = 999_999;
pub const BRISTLES: std::ops::RangeInclusive<u32> = 2..=32;
/// Most of a dry brush that can be missing.
pub const MAX_GAPS: f32 = 0.95;
pub const DOT_SPACING: std::ops::RangeInclusive<f32> = 0.1..=20.;
pub const ARROW_SIZES: std::ops::RangeInclusive<f32> = 1.5..=30.;
pub const MAX_WIGGLE: f32 = 10_000.;
pub const WIGGLE_LENGTHS: std::ops::RangeInclusive<f32> = 0.5..=100_000.;

/// The width at one place along a path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidthPoint {
    /// Share of the path's length, from 0 to 1.
    pub at: f32,
    /// Multiplies the stroke's width.
    pub width: f32,
}

impl Default for WidthPoint {
    fn default() -> Self {
        Self { at: 0., width: 1. }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushKind {
    /// A flat pen, whose line depends on the direction it is drawn in.
    #[default]
    Nib,
    /// Separate hairs that leave the paper now and then.
    Bristle,
    Dots,
}

/// Each kind only uses some of these.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Brush {
    pub kind: BrushKind,
    /// Direction of the long side of a nib or dot, in degrees clockwise from the right.
    pub angle: f32,
    /// Short side of a nib or dot as a share of the long one.
    pub roundness: f32,
    pub bristles: u32,
    /// Roughly how much of the line the bristles leave out.
    pub gaps: f32,
    /// Distance between dots, in stroke widths.
    pub spacing: f32,
    /// How far dots stray from the path, in stroke widths, and how much their sizes differ.
    pub scatter: f32,
    pub seed: u32,
}

impl Default for Brush {
    fn default() -> Self {
        Self::new(BrushKind::Nib)
    }
}

impl Brush {
    pub fn new(kind: BrushKind) -> Self {
        let nib = kind == BrushKind::Nib;
        Self {
            kind,
            angle: if nib { 45. } else { 0. },
            roundness: if nib { 0.2 } else { 1. },
            bristles: 9,
            gaps: 0.35,
            spacing: 1.5,
            scatter: 0.3,
            seed: 1,
        }
    }

    fn validate(&self) -> Result<(), String> {
        let fine = self.angle.abs() <= 1_000_000.
            && unit(self.roundness)
            && BRISTLES.contains(&self.bristles)
            && (0.0..=MAX_GAPS).contains(&self.gaps)
            && DOT_SPACING.contains(&self.spacing)
            && unit(self.scatter)
            && self.seed <= MAX_STROKE_SEED;
        fine.then_some(()).ok_or_else(|| {
            format!(
                "a brush needs a roundness and scatter from 0 to 1, {} to {} bristles, gaps from 0 \
                 to {MAX_GAPS}, a spacing from {} to {} and a seed up to {MAX_STROKE_SEED}",
                BRISTLES.start(),
                BRISTLES.end(),
                DOT_SPACING.start(),
                DOT_SPACING.end(),
            )
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrowKind {
    /// Two lines that meet in a point.
    Line,
    #[default]
    Triangle,
    /// Centred on the end of the path, like the diamond.
    Circle,
    Diamond,
    Bar,
}

/// The end of an open path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Arrowhead {
    pub kind: ArrowKind,
    /// Length and breadth, in stroke widths.
    pub size: f32,
}

impl Default for Arrowhead {
    fn default() -> Self {
        Self {
            kind: ArrowKind::Triangle,
            size: 4.,
        }
    }
}

/// Bends the line from side to side of its path.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wiggle {
    pub visible: bool,
    /// How far it strays to either side.
    pub size: f32,
    /// Distance along the path from one wave to the next.
    pub length: f32,
    /// 0 is an even wave and 1 an unsteady hand.
    pub uneven: f32,
    pub seed: u32,
}

impl Default for Wiggle {
    fn default() -> Self {
        Self {
            visible: true,
            size: 3.,
            length: 24.,
            uneven: 1.,
            seed: 1,
        }
    }
}

impl Wiggle {
    fn validate(&self) -> Result<(), String> {
        let fine = (0.0..=MAX_WIGGLE).contains(&self.size)
            && WIGGLE_LENGTHS.contains(&self.length)
            && unit(self.uneven)
            && self.seed <= MAX_STROKE_SEED;
        fine.then_some(()).ok_or_else(|| {
            format!(
                "a wiggle needs a size from 0 to {MAX_WIGGLE}, a length from {} to {}, an uneven \
                 share from 0 to 1 and a seed up to {MAX_STROKE_SEED}",
                WIGGLE_LENGTHS.start(),
                WIGGLE_LENGTHS.end(),
            )
        })
    }
}

/// The parts of a stroke style in this module that change what it draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrokeArt {
    pub width_profile: Option<Vec<WidthPoint>>,
    pub brush: Option<Brush>,
    pub start_arrow: Option<Arrowhead>,
    pub end_arrow: Option<Arrowhead>,
    pub wiggle: Option<Wiggle>,
}

impl StrokeArt {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn has_arrows(&self) -> bool {
        self.start_arrow.is_some() || self.end_arrow.is_some()
    }

    /// What multiplies the stroke's width at a share of the path's length.
    pub fn width_at(&self, at: f32) -> f32 {
        self.width_profile
            .as_deref()
            .map_or(1., |points| width_at(points, at))
    }

    /// The largest of `width_at`.
    pub fn widest(&self) -> f32 {
        let points = self.width_profile.iter().flatten();
        points
            .map(|point| point.width)
            .reduce(f32::max)
            .unwrap_or(1.)
    }

    /// How far the line itself can be from where an even one would be.
    pub fn stray(&self, width: f32) -> f32 {
        let dots = self.brush.filter(|brush| brush.kind == BrushKind::Dots);
        self.wiggle.map_or(0., |wiggle| wiggle.size)
            + dots.map_or(0., |brush| brush.scatter * width)
    }
}

/// Smooth between the points, without going past them.
fn width_at(points: &[WidthPoint], at: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 1.;
    };
    if at <= first.at {
        return first.width;
    }
    if at >= last.at {
        return last.width;
    }
    let next = points.partition_point(|point| point.at <= at);
    let (a, b) = (points[next - 1], points[next]);
    let span = b.at - a.at;
    let rise = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        (b.width - a.width) / (b.at - a.at).max(1e-6)
    };
    let slope = |i: usize| {
        let ends = points.len() - 1;
        if ends == 1 {
            return rise(0);
        }
        if i == 0 || i == ends {
            // The curve through three points, held back so that it does not overshoot.
            let (near, far) = if i == 0 { (0, 1) } else { (ends - 1, ends - 2) };
            let wide = |i: usize| points[i + 1].at - points[i].at;
            let (h, g) = (wide(near), wide(far));
            let (d, e) = (rise(near), rise(far));
            let slope = ((2. * h + g) * d - h * e) / (h + g).max(1e-6);
            return if slope * d <= 0. {
                0.
            } else {
                slope.abs().min(3. * d.abs()) * d.signum()
            };
        }
        let (d, e) = (rise(i - 1), rise(i));
        if d * e <= 0. {
            0.
        } else {
            2. * d * e / (d + e)
        }
    };
    let t = (at - a.at) / span;
    let (m, n) = (slope(next - 1) * span, slope(next) * span);
    let (t2, t3) = (t * t, t * t * t);
    let width = (2. * t3 - 3. * t2 + 1.) * a.width
        + (t3 - 2. * t2 + t) * m
        + (3. * t2 - 2. * t3) * b.width
        + (t3 - t2) * n;
    width.clamp(a.width.min(b.width), a.width.max(b.width))
}

impl StrokeStyle {
    /// The width profile, brush, arrowheads and wiggle, without those that change nothing.
    pub fn art(&self) -> StrokeArt {
        let even = |points: &Vec<WidthPoint>| points.iter().all(|point| point.width == 1.);
        StrokeArt {
            width_profile: self.width_profile.clone().filter(|points| !even(points)),
            brush: self.brush,
            start_arrow: self.start_arrow,
            end_arrow: self.end_arrow,
            wiggle: self.wiggle.filter(|own| own.visible && own.size > 0.),
        }
    }

    pub fn set_art(&mut self, art: StrokeArt) {
        self.width_profile = art.width_profile;
        self.brush = art.brush;
        self.start_arrow = art.start_arrow;
        self.end_arrow = art.end_arrow;
        self.wiggle = art.wiggle;
    }

    pub(super) fn validate_art(&self) -> Result<(), String> {
        if let Some(points) = &self.width_profile {
            let fine = (2..=MAX_WIDTH_POINTS).contains(&points.len())
                && points
                    .iter()
                    .all(|point| unit(point.at) && (0.0..=MAX_WIDTH_FACTOR).contains(&point.width))
                && points.windows(2).all(|pair| pair[0].at < pair[1].at);
            if !fine {
                return Err(format!(
                    "a width profile needs 2 to {MAX_WIDTH_POINTS} points in order from 0 to 1, \
                     with widths from 0 to {MAX_WIDTH_FACTOR}"
                ));
            }
        }
        self.brush.as_ref().map_or(Ok(()), Brush::validate)?;
        let mut arrows = self.start_arrow.iter().chain(&self.end_arrow);
        if !arrows.all(|arrow| ARROW_SIZES.contains(&arrow.size)) {
            return Err(format!(
                "an arrowhead needs a size from {} to {}",
                ARROW_SIZES.start(),
                ARROW_SIZES.end()
            ));
        }
        self.wiggle.as_ref().map_or(Ok(()), Wiggle::validate)
    }

    /// The rest follows the stroke's width.
    pub(super) fn scale_art(&mut self, by: f32) {
        if let Some(wiggle) = &mut self.wiggle {
            wiggle.size = (wiggle.size * by).clamp(0., MAX_WIGGLE);
            wiggle.length =
                (wiggle.length * by).clamp(*WIGGLE_LENGTHS.start(), *WIGGLE_LENGTHS.end());
        }
    }
}

/// Whether a number inside `appearance.stroke` can follow a variable.
pub(crate) fn is_bindable(path: &str) -> bool {
    matches!(
        path,
        "appearance.stroke.wiggle.size"
            | "appearance.stroke.wiggle.length"
            | "appearance.stroke.wiggle.uneven"
            | "appearance.stroke.start_arrow.size"
            | "appearance.stroke.end_arrow.size"
            | "appearance.stroke.brush.roundness"
            | "appearance.stroke.brush.gaps"
            | "appearance.stroke.brush.spacing"
            | "appearance.stroke.brush.scatter"
    )
}
