//! Gradients with a `GradientStyle`, one pixel at a time. tiny-skia draws the others.

use super::fill::handles;
use ink_model::{
    ColorSpace, GradientShape, GradientStyle, Interpolation, Point, Ramp, Source, Stop,
    color_channels, encode_channel, from_oklab, to_oklab,
};
use std::sync::LazyLock;
use tiny_skia::{IntRect, Pixmap, PremultipliedColorU8, Transform};

/// Where and how a gradient goes on a canvas.
pub struct Placing {
    /// Size of the layer's box.
    pub size: [f32; 2],
    /// Maps the layer's own space to the canvas.
    pub place: Transform,
    pub region: IntRect,
    /// A point of the canvas that stays at the same place in the document, so that tiles share one
    /// dither pattern.
    pub origin: [i32; 2],
    pub opacity: f32,
    pub space: Option<ColorSpace>,
}

/// Draws a gradient over `region`, with its opacity. `None` when it has no style or no room.
pub fn raster(source: &Source, to: &Placing) -> Option<Pixmap> {
    let style = source.gradient_style()?;
    let Source::Gradient {
        shape,
        from,
        to: end,
        side,
        stops,
        ..
    } = source
    else {
        return None;
    };
    if !style.points.is_empty() {
        let inverse = to.place.invert()?;
        let spots = Spots::new(stops, style, to);
        return fill(to, style.dither, inverse, |x, y| spots.at(x, y));
    }
    let [width, height] = to.size;
    let line = to
        .place
        .pre_concat(handles(*from, *end, *side, width, height));
    let Some(inverse) = line.invert() else {
        // Squeezed to nothing, it shows its final color.
        let color = color_channels(&stops.last()?.color);
        return fill(to, false, Transform::identity(), |_, _| premultiply(color));
    };
    let ramp = Ramp::new(stops, style, to.space);
    let offset = |x: f32, y: f32| match shape {
        GradientShape::Linear => x,
        GradientShape::Radial if style.diamond => x.abs() + y.abs(),
        GradientShape::Radial => x.hypot(y),
        GradientShape::Angular => (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.),
    };
    fill(to, style.dither, inverse, |x, y| {
        premultiply(ramp.at(offset(x, y)))
    })
}

fn premultiply([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    [r * a, g * a, b * a, a]
}

/// Every pixel in the color that `color` has for its center, mapped by `inverse`.
fn fill(
    to: &Placing,
    dither: bool,
    inverse: Transform,
    color: impl Fn(f32, f32) -> [f32; 4],
) -> Option<Pixmap> {
    let region = to.region;
    let mut pixmap = Pixmap::new(region.width(), region.height())?;
    let width = region.width() as usize;
    for (row, line) in pixmap.pixels_mut().chunks_exact_mut(width).enumerate() {
        let down = region.y() + row as i32;
        let y = down as f32 + 0.5;
        for (column, pixel) in line.iter_mut().enumerate() {
            let across = region.x() + column as i32;
            let x = across as f32 + 0.5;
            let color = color(
                inverse.sx * x + inverse.kx * y + inverse.tx,
                inverse.ky * x + inverse.sy * y + inverse.ty,
            );
            let raise = if dither {
                threshold(across - to.origin[0], down - to.origin[1])
            } else {
                0.5
            };
            // One threshold for all channels never lifts a color above its alpha.
            let [r, g, b, a] =
                color.map(|channel| ((channel * to.opacity).clamp(0., 1.) * 255. + raise) as u8);
            *pixel = PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
    }
    Some(pixmap)
}

/// Jorge Jimenez's interleaved gradient noise. It stays clear of 0 and 1, so that a value which
/// already is a whole number keeps it.
fn threshold(x: i32, y: i32) -> f32 {
    let (x, y) = (x.rem_euclid(4096) as f32, y.rem_euclid(4096) as f32);
    let noise = (52.982_918 * (0.067_110_56 * x + 0.005_837_15 * y).fract()).fract();
    0.0625 + noise * 0.875
}

/// Colors that spread from free points. Each counts by the inverse cube of its distance.
struct Spots {
    /// In the layer's own space, with premultiplied colors to mix.
    spots: Vec<(Point, [f32; 4])>,
    /// Whether the colors are OKLab, for this space.
    lab: Option<Option<ColorSpace>>,
}

impl Spots {
    fn new(stops: &[Stop], style: &GradientStyle, to: &Placing) -> Self {
        let lab = (style.interpolation != Interpolation::Srgb).then_some(to.space);
        let color = |stop: &Stop| {
            let [r, g, b, a] = color_channels(&stop.color);
            let [r, g, b] = match lab {
                Some(space) => to_oklab([r, g, b], space),
                None => [r, g, b],
            };
            premultiply([r, g, b, a])
        };
        let place = |point: &Point| Point {
            x: point.x * to.size[0],
            y: point.y * to.size[1],
        };
        let points = style.points.iter().map(place);
        Self {
            spots: points.zip(stops.iter().map(color)).collect(),
            lab,
        }
    }

    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let mut sum = [0.; 4];
        let mut total = 0.;
        for (point, color) in &self.spots {
            let square = (point.x - x).powi(2) + (point.y - y).powi(2);
            let weight = 1. / (square * square.sqrt()).max(1e-9);
            total += weight;
            for (sum, channel) in sum.iter_mut().zip(color) {
                *sum += channel * weight;
            }
        }
        let mixed = sum.map(|channel| channel / total);
        let (Some(space), alpha) = (self.lab, mixed[3]) else {
            return mixed;
        };
        if alpha <= 0. {
            return [0.; 4];
        }
        let [l, a, b, _] = mixed.map(|channel| channel / alpha);
        let [r, g, b] = from_oklab([l, a, b], space).map(encoded);
        premultiply([r, g, b, alpha])
    }
}

/// `encode_channel` from a table, as this runs for every pixel. Even steps of the square root keep
/// the dark end exact.
fn encoded(light: f32) -> f32 {
    const LAST: usize = 2048;
    static TABLE: LazyLock<Vec<f32>> = LazyLock::new(|| {
        (0..=LAST)
            .map(|at| encode_channel((at as f32 / LAST as f32).powi(2)))
            .collect()
    });
    let table = &*TABLE;
    let at = light.clamp(0., 1.).sqrt() * LAST as f32;
    let index = (at as usize).min(LAST - 1);
    table[index] + (table[index + 1] - table[index]) * (at - index as f32)
}
