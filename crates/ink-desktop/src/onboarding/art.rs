//! Artwork from the setup page of Ink setup states.ink.

use std::sync::OnceLock;

use rune::{El, ElementShader, ImageLimits, Pixels, ShaderSpec, el, raster_rgba_contain};

use crate::{settings, theme::kit};

macro_rules! image {
    ($file:literal) => {{
        static PIXELS: OnceLock<Pixels> = OnceLock::new();
        let pixels = PIXELS.get_or_init(|| {
            let (w, h, rgba) =
                raster_rgba_contain(include_bytes!($file), 2048, 2048, ImageLimits::new())
                    .expect("bundled setup artwork");
            Pixels::from_rgba(w, h, rgba)
        });
        el().pixels(pixels).a11y_hidden().shrink_by(0.)
    }};
}

pub(crate) fn nib() -> El {
    image!("blue-nib.webp")
}

pub(crate) fn still(dark: bool) -> El {
    if dark {
        image!("bl-welcome-still.png")
    } else {
        image!("bl-welcome-light-still.png")
    }
}

pub(crate) fn editor(dark: bool, width: f32, height: f32) -> El {
    let picture = if dark {
        image!("windows-dark-screen.png")
    } else {
        image!("windows-light-screen.png")
    };
    picture.size(width, height)
}

fn wide(w: f32, h: f32) -> bool {
    w >= 1000. && h >= 640.
}

/// The top of Ask in the two pictures. Home has no editor panel to measure.
pub(super) fn ask_line(w: f32, h: f32) -> [f32; 3] {
    if wide(w, h) {
        [0., h * 788. / 900., w * 264. / 1440.]
    } else {
        [w * 160. / 760., h * 380. / 480., w * 440. / 760.]
    }
}

pub(super) fn workspace(dark: bool, w: f32, h: f32) -> El {
    if wide(w, h) {
        return editor(dark, w, h);
    }
    let picture = if dark {
        image!("compact-dark-screen.png")
    } else {
        image!("compact-light-screen.png")
    };
    picture.size(w, h)
}

pub(super) fn horizon() -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let dark = kit().dark;
    // Rune presents the unshaded element on CPU and when WGSL isn't ready.
    let picture = still(dark);
    if settings::reduced_motion() {
        return picture;
    }
    let shader = SPEC.get_or_init(|| ShaderSpec::new(include_str!("horizon.wgsl")));
    picture.shader(
        ElementShader::new(shader)
            .with_clock()
            .uniform_f32(if dark { 0. } else { 1. }),
    )
}
