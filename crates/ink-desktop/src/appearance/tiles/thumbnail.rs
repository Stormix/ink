//! An original metallic nib over a blue wash. The same image makes the modes comparable.
use rune::Pixels;
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    static IMAGES: RefCell<HashMap<&'static str, Pixels>> = RefCell::default();
}

pub(super) fn image(mode: &'static str) -> Pixels {
    IMAGES.with_borrow_mut(|images| images.entry(mode).or_insert_with(|| render(mode)).clone())
}

fn nib(x: f32, y: f32, soft: bool) -> [f32; 3] {
    let grey = if (x.floor() as i32 % 16 == 0) || (y.floor() as i32 % 16 == 0) {
        0.083
    } else {
        0.067
    };
    let along = (x - 3.) / 61.;
    let axis = 8. + 44. * along;
    let width = 17. * (1. - along).max(0.).powf(1.25);
    let cross = (y - axis) / width.max(0.01);
    let inside = (width - (y - axis).abs())
        .min(x - 1. - 6. * (cross - 0.5).powi(2))
        .min(y - 1.);
    let feather = if soft { 5. } else { 0.75 };
    let cover = (0.5 + inside / feather).clamp(0., 1.);
    let shine = |center: f32, spread: f32| (-((cross - center) / spread).powi(2)).exp();
    let metal =
        0.018 + 0.27 * shine(0.44, 0.28) + 0.62 * shine(0.7, 0.11) + 0.38 * shine(-0.49, 0.14);
    let blue = shine(-0.84, 0.12) * (1. - along);
    [metal, metal * 1.04 + blue * 0.25, metal * 1.15 + blue].map(|v| grey + (v - grey) * cover)
}

fn render(mode: &str) -> Pixels {
    let mut rgba = Vec::with_capacity(128 * 104 * 4);
    for y in 0..104 {
        for x in 0..128 {
            let (x, y) = (x as f32 * 0.5, y as f32 * 0.5);
            let mut rgb = nib(
                x,
                y,
                matches!(mode, "layer_blur" | "backdrop_blur" | "glass"),
            );
            if mode == "layer_blur" {
                let mut blur = [0.; 3];
                for dx in -2..=2 {
                    for dy in -2..=2 {
                        let sample = nib(x + dx as f32, y + dy as f32, true);
                        for (v, c) in blur.iter_mut().zip(sample) {
                            *v += c / 25.;
                        }
                    }
                }
                rgb = blur;
            }
            let luma = rgb[0] * 0.21 + rgb[1] * 0.72 + rgb[2] * 0.07;
            let wash = (x / 64. + y / 52.) / 2.;
            for (a, b) in rgb.into_iter().zip([wash * 0.54, 0.14 + wash * 0.53, 1.]) {
                let value = match mode {
                    "multiply" => a * b,
                    "screen" => a + b - a * b,
                    "overlay" if a <= 0.5 => 2. * a * b,
                    "overlay" => 1. - 2. * (1. - a) * (1. - b),
                    "darken" => a.min(b),
                    "lighten" => a.max(b),
                    "color-dodge" => a / (1. - b).max(0.001),
                    "color-burn" => 1. - (1. - a) / b.max(0.001),
                    "linear-dodge" => a + b,
                    "linear-burn" => a + b - 1.,
                    "hard-light" if b <= 0.5 => 2. * a * b,
                    "hard-light" => 1. - 2. * (1. - a) * (1. - b),
                    "soft-light" => a + (2. * b - 1.) * a * (1. - a),
                    "difference" => (a - b).abs(),
                    "exclusion" => a + b - 2. * a * b,
                    "luminosity" => a - luma + 0.18 + 0.5 * wash,
                    "color" | "hue" => b * luma * 2.,
                    "saturation" => luma + (a - luma) * 3.,
                    "gray" => luma,
                    "invert" => 1. - a,
                    "sharpen" => 1.6 * a - 0.18,
                    "drop_shadow" => a * 0.8,
                    "inner_shadow" => a * 0.6,
                    "glow" => a + 0.085,
                    "glass" => a + 0.2 * (1. - wash),
                    "shader" => a + 0.6 * b * wash,
                    _ => a,
                };
                rgba.push((value * 255.).round() as u8);
            }
            rgba.push(255);
        }
    }
    Pixels::from_rgba(128, 104, rgba)
}
