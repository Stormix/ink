//! Colors of a layer that reach past sRGB.
//!
//! Colors stay `#RRGGBB` everywhere. `Appearance::color_space` says which primaries a layer's own
//! codes are for. Both spaces have the same white and transfer curve, so greys are the same codes.

use super::{Appearance, EffectKind, Source, color::fitted};
use crate::{Fill, Node, Stop};
use serde::{Deserialize, Serialize};

/// Anything but sRGB, which is what a layer without one has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSpace {
    DisplayP3,
}

/// Colors between two stops of a gradient, so it runs the same way in another space.
const STEPS: u8 = 8;
/// Gradients with more stops than this are fine enough already.
const COARSE: usize = 64;

/// One channel as light, both from 0 to 1.
pub fn decode_channel(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// Light as one channel, clipped to what the space has.
pub fn encode_channel(value: f32) -> f32 {
    let value = value.clamp(0., 1.);
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    }
}

/// The same light in another space, outside 0 to 1 where that space has no such color.
pub fn convert_linear(
    [r, g, b]: [f32; 3],
    from: Option<ColorSpace>,
    to: Option<ColorSpace>,
) -> [f32; 3] {
    match (from, to) {
        (None, Some(ColorSpace::DisplayP3)) => [
            0.822_461_96 * r + 0.177_538_04 * g,
            0.033_194_2 * r + 0.966_805_8 * g,
            0.017_082_63 * r + 0.072_397_44 * g + 0.910_519_9 * b,
        ],
        (Some(ColorSpace::DisplayP3), None) => [
            1.224_940_2 * r - 0.224_940_18 * g,
            -0.042_056_955 * r + 1.042_057 * g,
            -0.019_637_555 * r - 0.078_636_05 * g + 1.098_273_6 * b,
        ],
        _ => [r, g, b],
    }
}

/// Channels in another space. A color it lacks keeps its lightness and hue and loses chroma.
fn mapped(rgb: [f32; 3], from: Option<ColorSpace>, to: Option<ColorSpace>) -> [f32; 3] {
    let linear = convert_linear(rgb.map(decode_channel), from, to);
    // Rounding a P3 code to 8 bits can push an in-gamut sRGB colour just past
    // the boundary. Half a code at white, transformed by the largest row norm.
    let rounding = (1. - decode_channel(254.5 / 255.)) * 1.45;
    let fits = |channel: &f32| (-rounding..=1. + rounding).contains(channel);
    if to.is_some() || linear.iter().all(fits) {
        return linear.map(encode_channel);
    }
    let [l, a, b] = lab(linear);
    fitted(l, a, b)
}

/// Linear sRGB as OKLab.
pub(super) fn lab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let long = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b).cbrt();
    let medium = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let short = (0.088_302_46 * r + 0.281_718_84 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
    ]
}

pub(super) fn channels(code: &str) -> Option<[u8; 4]> {
    let digits = code.strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.is_ascii() {
        return None;
    }
    let mut out = [255; 4];
    for (index, value) in out.iter_mut().take(digits.len() / 2).enumerate() {
        *value = u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub(super) fn code([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// A `#RRGGBB` or `#RRGGBBAA` code for the same color in another space, or the nearest one there.
pub fn convert_code(value: &str, from: Option<ColorSpace>, to: Option<ColorSpace>) -> String {
    let Some([r, g, b, a]) = channels(value).filter(|_| from != to) else {
        return value.to_owned();
    };
    let rgb = [r, g, b].map(|channel| f32::from(channel) / 255.);
    let [r, g, b] = mapped(rgb, from, to).map(|channel| (channel * 255.).round() as u8);
    code([r, g, b, a])
}

fn between(from: &Stop, to: &Stop, step: u8) -> Option<Stop> {
    let share = f32::from(step) / f32::from(STEPS);
    let (a, b) = (channels(&from.color)?, channels(&to.color)?);
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Some(Stop {
        offset: from.offset + (to.offset - from.offset) * share,
        color: code(std::array::from_fn(|index| mix(a[index], b[index]))),
    })
}

fn convert_stops(stops: &mut Vec<Stop>, from: Option<ColorSpace>, to: Option<ColorSpace>) {
    // Only into P3 does a straight mix of the ends drift from what the layer shows elsewhere.
    if to.is_some() && stops.len() <= COARSE {
        let mut fine = Vec::with_capacity(stops.len() * usize::from(STEPS));
        for pair in stops.windows(2) {
            fine.push(pair[0].clone());
            if pair[1].offset > pair[0].offset && pair[0].color != pair[1].color {
                fine.extend((1..STEPS).filter_map(|step| between(&pair[0], &pair[1], step)));
            }
        }
        fine.extend(stops.last().cloned());
        *stops = fine;
    }
    for stop in stops {
        stop.color = convert_code(&stop.color, from, to);
    }
}

impl Appearance {
    fn convert_colors(&mut self, to: Option<ColorSpace>) {
        let from = self.color_space;
        let set = |color: &mut String| *color = convert_code(color, from, to);
        for paint in self.fills.iter_mut().chain(&mut self.stroke.paints) {
            match &mut paint.source {
                Source::Solid { color } => set(color),
                Source::Gradient {
                    stops,
                    style: Some(style),
                    ..
                } if style.keeps_stops() => stops.iter_mut().for_each(|stop| set(&mut stop.color)),
                Source::Gradient { stops, .. } => convert_stops(stops, from, to),
                Source::Mesh { mesh } => {
                    mesh.points
                        .iter_mut()
                        .for_each(|point| set(&mut point.color));
                }
                Source::Image { .. } | Source::Shader { .. } | Source::Model { .. } => {}
            }
        }
        for glow in self.outer_glow.iter_mut().chain(&mut self.inner_glow) {
            set(&mut glow.color);
        }
        if let Some(bevel) = &mut self.bevel {
            set(&mut bevel.highlight);
            set(&mut bevel.shade);
        }
        if let Some(noise) = &mut self.noise {
            noise.colors.iter_mut().for_each(set);
        }
        for effect in &mut self.effects {
            match &mut effect.kind {
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
                    set(&mut shadow.color);
                }
                EffectKind::Glass(glass) => set(&mut glass.tint),
                _ => {}
            }
        }
    }
}

impl Node {
    /// Rewrites the layer's own colors for another space. `color_space` still says what they were
    /// written in, which pictures and shaders on the layer need to know.
    pub fn convert_colors(&mut self, to: Option<ColorSpace>) {
        let from = self.appearance.color_space;
        if from == to {
            return;
        }
        match &mut self.fill {
            Some(Fill::Solid { color }) => *color = convert_code(color, from, to),
            Some(Fill::Linear { stops, .. } | Fill::Radial { stops, .. }) => {
                convert_stops(stops, from, to);
            }
            Some(Fill::Image { .. }) | None => {}
        }
        let stroke = self.stroke.iter_mut().map(|stroke| &mut stroke.color);
        let shadow = self.shadow.iter_mut().map(|shadow| &mut shadow.color);
        let spans = self.typography.spans.iter_mut();
        let spans = spans.filter_map(|span| span.color.as_mut());
        for color in stroke.chain(shadow).chain(spans) {
            *color = convert_code(color, from, to);
        }
        self.appearance.convert_colors(to);
    }

    /// The layer as an ordinary sRGB one, for formats and motion that know nothing else.
    pub fn to_srgb(&mut self) {
        self.convert_colors(None);
        self.appearance.color_space = None;
    }
}
