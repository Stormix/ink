//! Colour, fade and dissolve, on the pixels of a layer that was drawn by itself.
//!
//! Every pixel only depends on itself and on where it is in the layer, so tiles line up and an
//! edit needs no margin around it.

use crate::{Item, geometry};
use ink_model::{Adjust, Dissolve, Fade, Finish, Point, linear_handles};
use tiny_skia::{Mask, Pixmap, PremultipliedColorU8, Transform};

/// Stops of light at full exposure.
const STOPS: f32 = 2.;
/// Change of red and blue light at full warmth.
const WARM: f32 = 0.3;
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Finishes pixels that `map` maps the world to.
pub(super) fn apply(finish: &Finish, item: &Item, map: Transform, pixmap: &mut Pixmap) {
    if let Some(adjust) = &finish.adjust {
        Tone::new(adjust).apply(pixmap);
    }
    let Some(cover) = Cover::new(finish, item, map) else {
        return;
    };
    let width = pixmap.width() as usize;
    for (y, row) in pixmap.pixels_mut().chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            if pixel.alpha() == 0 {
                continue;
            }
            let share = cover.at(x, y);
            if share < 1. {
                let part = |value: u8| (f32::from(value) * share).round() as u8;
                let [r, g, b, a] =
                    [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()].map(part);
                *pixel = PremultipliedColorU8::from_rgba(r, g, b, a)
                    .unwrap_or(PremultipliedColorU8::TRANSPARENT);
            }
        }
    }
}

/// Takes the same parts out of the shape that a layer's glass or background blur fills.
pub(super) fn trim(finish: &Finish, item: &Item, map: Transform, mask: &mut Mask) {
    let Some(cover) = Cover::new(finish, item, map) else {
        return;
    };
    let width = mask.width() as usize;
    for (y, row) in mask.data_mut().chunks_exact_mut(width).enumerate() {
        for (x, value) in row.iter_mut().enumerate() {
            if *value > 0 {
                *value = (f32::from(*value) * cover.at(x, y)).round() as u8;
            }
        }
    }
}

/// How much of a layer is left at each pixel.
struct Cover {
    /// Pixels to the layer's own space.
    place: Transform,
    ramp: Option<Ramp>,
    grain: Option<Grain>,
}

impl Cover {
    fn new(finish: &Finish, item: &Item, map: Transform) -> Option<Self> {
        if finish.fade.is_none() && finish.dissolve.is_none() {
            return None;
        }
        let place = map.pre_concat(item.world).invert()?;
        let size = [item.local.width, item.local.height];
        Some(Self {
            place,
            ramp: finish.fade.map(|fade| Ramp::new(&fade, size, place)),
            grain: finish.dissolve.map(|dissolve| Grain::new(dissolve, place)),
        })
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        let center = Point {
            x: x as f32 + 0.5,
            y: y as f32 + 0.5,
        };
        let at = geometry::map(self.place, center);
        let faded = self.ramp.as_ref().map_or(1., |ramp| ramp.at(at));
        if faded <= 0. {
            return 0.;
        }
        faded * self.grain.as_ref().map_or(1., |grain| grain.at(at))
    }
}

struct Ramp {
    from: Point,
    /// Change along the line per unit of the layer.
    slope: Point,
    middle: f32,
    width: f32,
    rest: f32,
}

impl Ramp {
    fn new(fade: &Fade, [width, height]: [f32; 2], place: Transform) -> Self {
        let (width, height) = (width.max(1e-3), height.max(1e-3));
        let [from, to, _] = linear_handles(fade.angle, width, height).map(|point| Point {
            x: point.x * width,
            y: point.y * height,
        });
        let (x, y) = (to.x - from.x, to.y - from.y);
        let square = (x * x + y * y).max(1e-12);
        let slope = Point {
            x: x / square,
            y: y / square,
        };
        // A sharper edge than one pixel would show steps.
        let pixel = f32::hypot(
            slope.x * place.sx + slope.y * place.ky,
            slope.x * place.kx + slope.y * place.sy,
        );
        Self {
            from,
            slope,
            middle: (fade.start + fade.end) / 2.,
            width: (fade.end - fade.start).max(pixel).max(1e-6),
            rest: fade.opacity,
        }
    }

    fn at(&self, point: Point) -> f32 {
        let along = (point.x - self.from.x) * self.slope.x + (point.y - self.from.y) * self.slope.y;
        let whole = (0.5 - (along - self.middle) / self.width).clamp(0., 1.);
        self.rest + (1. - self.rest) * whole
    }
}

struct Grain {
    dissolve: Dissolve,
    /// Half the grains across and down that one pixel covers.
    half: [f32; 2],
    /// How far grains are too small to draw, from 0 to 1. Those become even transparency.
    blur: f32,
}

impl Grain {
    fn new(dissolve: Dissolve, place: Transform) -> Self {
        let half = [
            (place.sx.abs() + place.kx.abs()) / 2.,
            (place.ky.abs() + place.sy.abs()) / 2.,
        ]
        .map(|half| (half / dissolve.size).max(1e-4));
        let across = half[0].max(half[1]) * 2.;
        Self {
            dissolve,
            half,
            blur: ((across - 2.) / 4.).clamp(0., 1.),
        }
    }

    /// The share of the grains under a pixel that is left, by area.
    fn at(&self, point: Point) -> f32 {
        let even = 1. - self.dissolve.amount;
        if self.blur >= 1. {
            return even;
        }
        let [(left, right), (top, bottom)] = [(point.x, self.half[0]), (point.y, self.half[1])]
            .map(|(at, half)| {
                let at = at / self.dissolve.size;
                (at - half, at + half)
            });
        // Rounding can leave no width at all far from the layer's corner.
        let area = (right - left) * (bottom - top);
        if area <= 0. {
            return f32::from(self.keeps(left.floor() as i32, top.floor() as i32));
        }
        let mut kept = 0.;
        for y in top.floor() as i32..=bottom.floor() as i32 {
            let down = bottom.min(y as f32 + 1.) - top.max(y as f32);
            for x in left.floor() as i32..=right.floor() as i32 {
                if self.keeps(x, y) {
                    kept += down * (right.min(x as f32 + 1.) - left.max(x as f32));
                }
            }
        }
        let sharp = (kept / area).clamp(0., 1.);
        sharp + (even - sharp) * self.blur
    }

    fn keeps(&self, x: i32, y: i32) -> bool {
        noise(x, y, self.dissolve.seed) >= self.dissolve.amount
    }
}

/// An even number from 0 up to, but never, 1 for each grain.
fn noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut hash = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77).rotate_left(13)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    hash = (hash ^ (hash >> 15)).wrapping_mul(0x2C1B_3C6D);
    hash = (hash ^ (hash >> 12)).wrapping_mul(0x297A_2D39);
    hash ^= hash >> 15;
    (hash >> 8) as f32 / 16_777_216.
}

struct Tone {
    adjust: Adjust,
    /// Exposure and warmth for each channel, which work on light instead of stored values.
    curves: [[f32; 256]; 3],
}

impl Tone {
    fn new(adjust: &Adjust) -> Self {
        let gains = [1. + WARM * adjust.warmth, 1., 1. - WARM * adjust.warmth];
        // Warmth alone keeps a gray as light as it was.
        let level: f32 = LUMA.iter().zip(gains).map(|(luma, gain)| luma * gain).sum();
        let light = (adjust.exposure * STOPS).exp2() / level;
        Self {
            adjust: *adjust,
            curves: gains.map(|gain| {
                std::array::from_fn(|value| {
                    encode(decode(value as f32 / 255.) * gain * light).min(1.)
                })
            }),
        }
    }

    fn apply(&self, pixmap: &mut Pixmap) {
        // Flat areas are common, and repeat one pixel.
        let mut last = (
            PremultipliedColorU8::TRANSPARENT,
            PremultipliedColorU8::TRANSPARENT,
        );
        for pixel in pixmap.pixels_mut() {
            if *pixel != last.0 {
                last = (*pixel, self.pixel(*pixel));
            }
            *pixel = last.1;
        }
    }

    fn pixel(&self, pixel: PremultipliedColorU8) -> PremultipliedColorU8 {
        let alpha = pixel.alpha();
        if alpha == 0 {
            return pixel;
        }
        let whole = f32::from(alpha);
        let own = [pixel.red(), pixel.green(), pixel.blue()];
        // Boost source colours before adding warmth, so a warm grey stays a grey
        // with the same cast. Desaturation acts on the final colour.
        let source = own.map(|value| f32::from(value) * 255. / whole);
        let neutral = luma(source);
        let boost = self.adjust.saturation.max(0.);
        let mut color: [f32; 3] = std::array::from_fn(|channel| {
            let value = (source[channel] + boost * (source[channel] - neutral)).round() as usize;
            self.curves[channel][value.min(255)]
        });
        let Adjust {
            contrast,
            highlights,
            shadows,
            saturation,
            ..
        } = self.adjust;
        // Using another channel to scale a clipped highlight can darken it as
        // exposure rises. Each channel follows the same monotone curve instead.
        color = color.map(|value| {
            let dark = 1. - value;
            let scale = 1. + shadows * dark * dark + highlights * value * dark;
            0.5 + (value * scale - 0.5) * (1. + contrast)
        });
        let gray = luma(color);
        let [r, g, b] = color.map(|value| {
            let value = gray + (value - gray) * (1. + saturation.min(0.));
            (value.clamp(0., 1.) * whole).round() as u8
        });
        PremultipliedColorU8::from_rgba(r, g, b, alpha).unwrap_or(pixel)
    }
}

fn luma(color: [f32; 3]) -> f32 {
    color
        .iter()
        .zip(LUMA)
        .map(|(value, luma)| value * luma)
        .sum()
}

fn decode(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(light: f32) -> f32 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1. / 2.4) - 0.055
    }
}
