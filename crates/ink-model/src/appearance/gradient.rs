//! What a gradient has beyond its shape, line and stops: how its colors mix, whether it repeats,
//! a diamond shape, free points and dithering.
//!
//! A gradient without a `GradientStyle` is stored and drawn as it always was.

use super::{
    GradientShape, color,
    color_space::{channels, code, convert_linear, decode_channel, encode_channel, lab},
    near,
};
use crate::{ColorSpace, Point, Stop};
use serde::{Deserialize, Serialize};

pub const MAX_GRADIENT_POINTS: usize = 64;

/// Straight lines that stand for the curve OKLab and OKLCH make between two stops.
const STEPS: usize = 48;
const FEWEST_STEPS: usize = 4;
/// Steps shared by all stops of one gradient.
const MOST_STEPS: usize = 2048;
/// Below this chroma a color has no hue of its own.
const GREY: f32 = 5e-4;
/// A shorter stretch between the first and last stop doesn't repeat.
const SHORTEST: f32 = 1e-3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GradientStyle {
    #[serde(skip_serializing_if = "is_default")]
    pub interpolation: Interpolation,
    /// Which way around the hue circle OKLCH goes. The others ignore it.
    #[serde(skip_serializing_if = "is_default")]
    pub hue: HuePath,
    /// What comes before the first stop and after the last one.
    #[serde(skip_serializing_if = "is_default")]
    pub spread: Spread,
    /// Makes a radial gradient a diamond with its corners at `to` and `side`.
    #[serde(skip_serializing_if = "is_default")]
    pub diamond: bool,
    /// Hides the steps between similar colors in pixels. SVG, HTML and PDF gradients have none.
    #[serde(skip_serializing_if = "is_default")]
    pub dither: bool,
    /// A place for the color of each stop. The line and the offsets then have no effect.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<Point>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    /// The layer's own color codes.
    #[default]
    Srgb,
    Oklab,
    /// Between free points, which have no order to turn through, this is the same as OKLab.
    Oklch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HuePath {
    #[default]
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    /// The first and last color go on.
    #[default]
    Pad,
    /// The stretch from the first to the last stop starts over.
    Repeat,
    /// Every other repeat runs backwards.
    Mirror,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl GradientStyle {
    /// Whether the gradient looks the same without this.
    pub fn is_plain(&self) -> bool {
        *self
            == Self {
                hue: self.hue,
                ..Self::default()
            }
    }

    /// Whether stops have to stay as they are when their colors are written for another space.
    pub(super) fn keeps_stops(&self) -> bool {
        self.interpolation != Interpolation::Srgb || !self.points.is_empty()
    }

    pub(super) fn validate(&self, shape: GradientShape, stops: usize) -> Result<(), String> {
        if self.diamond && shape != GradientShape::Radial {
            return Err("a diamond gradient needs the radial shape".into());
        }
        if self.points.is_empty() {
            return Ok(());
        }
        if self.diamond {
            return Err("a gradient has either free points or a diamond shape".into());
        }
        if self.points.len() != stops {
            return Err(format!(
                "a gradient with free points needs one for each of its {stops} stops"
            ));
        }
        if self.points.len() > MAX_GRADIENT_POINTS || !self.points.iter().all(near) {
            return Err(format!(
                "a gradient takes up to {MAX_GRADIENT_POINTS} free points near its layer"
            ));
        }
        Ok(())
    }
}

/// Channels of a color code from 0 to 1, not premultiplied.
pub fn color_channels(value: &str) -> [f32; 4] {
    let bytes = channels(value).unwrap_or([0, 0, 0, 255]);
    bytes.map(|channel| f32::from(channel) / 255.)
}

/// Channels of a space as OKLab.
pub fn to_oklab(rgb: [f32; 3], space: Option<ColorSpace>) -> [f32; 3] {
    lab(convert_linear(rgb.map(decode_channel), space, None))
}

/// OKLab as light in a space, outside 0 to 1 where that space has no such color.
pub fn from_oklab([l, a, b]: [f32; 3], space: Option<ColorSpace>) -> [f32; 3] {
    convert_linear(color::linear(l, a, b), None, space)
}

/// The nearest color a space has with the same lightness and hue, as channels.
fn fit([l, a, b]: [f32; 3], space: Option<ColorSpace>) -> [f32; 3] {
    let at = |share: f32| from_oklab([l, a * share, b * share], space);
    let fits = |light: [f32; 3]| light.iter().all(|c| (-0.0005..=1.0005).contains(c));
    let mut light = at(1.);
    if !fits(light) {
        let (mut low, mut high) = (0., 1.);
        for _ in 0..16 {
            let middle = (low + high) / 2.;
            if fits(at(middle)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        light = at(low);
    }
    light.map(encode_channel)
}

fn lerp<const N: usize>(from: [f32; N], to: [f32; N], share: f32) -> [f32; N] {
    std::array::from_fn(|index| from[index] + (to[index] - from[index]) * share)
}

/// Degrees from one hue to another, as in CSS: the longer way between equal hues is a whole turn.
fn turn(from: f32, to: f32, path: HuePath) -> f32 {
    let up = (to - from).rem_euclid(360.);
    let shorter = if up > 180. { up - 360. } else { up };
    match path {
        HuePath::Shorter => shorter,
        HuePath::Longer if shorter > 0. => shorter - 360.,
        HuePath::Longer => shorter + 360.,
        HuePath::Increasing => up,
        HuePath::Decreasing if up == 0. => 0.,
        HuePath::Decreasing => up - 360.,
    }
}

/// Two stops ready to be mixed in OKLab or OKLCH.
struct Pair {
    labs: [[f32; 3]; 2],
    alphas: [f32; 2],
    /// Chroma of both, the first hue and the way to the second. Only for OKLCH.
    polar: Option<([f32; 2], f32, f32)>,
    space: Option<ColorSpace>,
}

impl Pair {
    fn new(from: [f32; 4], to: [f32; 4], style: &GradientStyle, space: Option<ColorSpace>) -> Self {
        let mut labs = [from, to].map(|[r, g, b, _]| to_oklab([r, g, b], space));
        let alphas = [from[3], to[3]];
        // A clear end has no color to add, so it takes the other one's.
        match alphas {
            [0., a] if a > 0. => labs[0] = labs[1],
            [a, 0.] if a > 0. => labs[1] = labs[0],
            _ => {}
        }
        let polar = (style.interpolation == Interpolation::Oklch).then(|| {
            let chroma = labs.map(|[_, a, b]| a.hypot(b));
            let [from, to] = labs.map(|[_, a, b]| b.atan2(a).to_degrees());
            // A grey or clear end keeps the hue of the other one.
            let empty = |end: usize| chroma[end] < GREY || alphas[end] == 0.;
            let (hue, turn) = match [empty(0), empty(1)] {
                [true, _] => (to, 0.),
                [_, true] => (from, 0.),
                _ => (from, turn(from, to, style.hue)),
            };
            (chroma, hue, turn)
        });
        Self {
            labs,
            alphas,
            polar,
            space,
        }
    }

    fn at(&self, share: f32) -> [f32; 4] {
        let [first, last] = self.alphas;
        let alpha = first + (last - first) * share;
        // Colors count by how much of them shows, as in CSS.
        let weight = if alpha > 0. {
            share * last / alpha
        } else {
            share
        };
        let mut lab = lerp(self.labs[0], self.labs[1], weight);
        if let Some(([from, to], hue, turn)) = self.polar {
            let chroma = from + (to - from) * weight;
            let (sin, cos) = (hue + turn * share).to_radians().sin_cos();
            [lab[1], lab[2]] = [chroma * cos, chroma * sin];
        }
        let [r, g, b] = fit(lab, self.space);
        [r, g, b, alpha]
    }
}

/// The colors along a gradient, with straight lines between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    /// Offsets in ascending order and channels that are not premultiplied.
    stops: Vec<(f32, [f32; 4])>,
    /// Where the stops start over. They then run from 0 to this.
    period: Option<f32>,
}

/// A gradient as plain stops, for formats that only mix color codes.
#[derive(Clone, Debug, PartialEq)]
pub struct PlainRamp {
    /// Offsets from 0 to 1 of `length`.
    pub stops: Vec<Stop>,
    /// How much of the gradient's line the stops cover.
    pub length: f32,
    pub repeats: bool,
}

impl Ramp {
    /// `space` is what the color codes of the stops are for, and what the ramp's channels are for.
    pub fn new(stops: &[Stop], style: &GradientStyle, space: Option<ColorSpace>) -> Self {
        let ends: Vec<_> = stops
            .iter()
            .map(|stop| (stop.offset, color_channels(&stop.color)))
            .collect();
        let once = Self {
            stops: mixed(ends, style, space),
            period: None,
        };
        once.repeated(style.spread)
    }

    pub fn at(&self, offset: f32) -> [f32; 4] {
        let offset = self
            .period
            .map_or(offset, |period| offset.rem_euclid(period));
        let next = self.stops.partition_point(|(at, _)| *at <= offset);
        let before = next.checked_sub(1).and_then(|index| self.stops.get(index));
        match (before, self.stops.get(next)) {
            (Some((start, from)), Some((end, to))) => {
                lerp(*from, *to, (offset - start) / (end - start))
            }
            (Some((_, only)), None) | (None, Some((_, only))) => *only,
            (None, None) => [0.; 4],
        }
    }

    /// Lines the repeats up with the start of the gradient, where other formats begin theirs.
    fn repeated(self, spread: Spread) -> Self {
        let (Some(&(first, _)), Some(&(last, _))) = (self.stops.first(), self.stops.last()) else {
            return self;
        };
        let length = last - first;
        if spread == Spread::Pad || length < SHORTEST {
            return self;
        }
        let mut stops: Vec<_> = self
            .stops
            .iter()
            .map(|(at, color)| (at - first, *color))
            .collect();
        let mut period = length;
        if spread == Spread::Mirror {
            period = length * 2.;
            let back = stops.iter().rev().map(|(at, color)| (period - at, *color));
            let back: Vec<_> = back.collect();
            stops.extend(back);
        }
        let cut = (-first).rem_euclid(period);
        if cut > 0. && cut < period {
            let whole = Self {
                stops,
                period: Some(period),
            };
            let seam = whole.at(cut);
            let (early, late): (Vec<_>, Vec<_>) =
                whole.stops.into_iter().partition(|(at, _)| *at <= cut);
            stops = vec![(0., seam)];
            stops.extend(late.into_iter().map(|(at, color)| (at - cut, color)));
            let wrapped = early.into_iter().filter(|(at, _)| *at < cut);
            stops.extend(wrapped.map(|(at, color)| (at - cut + period, color)));
            stops.push((period, seam));
        }
        Self {
            stops,
            period: Some(period),
        }
    }

    pub fn plain(&self) -> PlainRamp {
        let length = self.period.unwrap_or(1.);
        let stops = self.stops.iter().map(|(at, color)| Stop {
            offset: (at / length).clamp(0., 1.),
            color: code(color.map(|channel| (channel * 255.).round() as u8)),
        });
        let mut stops: Vec<_> = stops.collect();
        stops.dedup();
        PlainRamp {
            stops,
            length,
            repeats: self.period.is_some(),
        }
    }
}

fn mixed(
    ends: Vec<(f32, [f32; 4])>,
    style: &GradientStyle,
    space: Option<ColorSpace>,
) -> Vec<(f32, [f32; 4])> {
    if style.interpolation == Interpolation::Srgb {
        return ends;
    }
    let circles = style.interpolation == Interpolation::Oklch && style.hue == HuePath::Longer;
    let steps = (MOST_STEPS / ends.len().max(1)).clamp(FEWEST_STEPS, STEPS);
    let mut out = Vec::with_capacity(ends.len() * (steps + 1));
    out.extend(ends.first().copied());
    for pair in ends.windows(2) {
        let [(start, from), (end, to)] = [pair[0], pair[1]];
        if end <= start || (from == to && !circles) {
            out.push((end, to));
            continue;
        }
        let colors = Pair::new(from, to, style, space);
        out.extend((0..=steps).map(|step| {
            let share = step as f32 / steps as f32;
            (start + (end - start) * share, colors.at(share))
        }));
    }
    out
}
