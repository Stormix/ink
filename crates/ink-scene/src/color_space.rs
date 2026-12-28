//! Display P3 next to sRGB: which layers use it, files that carry it, and pictures that came in it.
//!
//! Everything draws in sRGB unless a caller asks for a wide canvas. A layer's colors are rewritten
//! for the canvas right before it is painted, so nothing is clipped to sRGB on the way to P3, and a
//! layer without a color space draws the same bytes on an sRGB canvas as it always did.

use crate::{Item, Scene};
use ink_model::{ColorSpace, convert_code, convert_linear, decode_channel, encode_channel};
use std::{
    borrow::Cow,
    sync::{Arc, LazyLock},
};
use tiny_skia::{Pixmap, PremultipliedColorU8};

pub(crate) const BECAME_SRGB: &str =
    "Display P3 colors became the nearest sRGB ones. PNG, JPEG and WebP keep them";

/// Red, green and blue of Display P3 in the space ICC profiles connect through.
const PRIMARIES: [(&[u8; 4], [f32; 3]); 3] = [
    (b"rXYZ", [0.515_102, 0.241_182, -0.001_05]),
    (b"gXYZ", [0.291_965, 0.692_236, 0.041_882]),
    (b"bXYZ", [0.157_153, 0.066_582, 0.784_378]),
];
const WHITE: [f32; 3] = [0.964_2, 1., 0.824_9];

impl Item {
    /// The layer with its colors written for a canvas.
    pub(crate) fn in_space(&self, space: Option<ColorSpace>) -> Cow<'_, Self> {
        let own = self.node.appearance.color_space;
        if own == space {
            return Cow::Borrowed(self);
        }
        let mut item = self.clone();
        item.node.convert_colors(space);
        if let Some(text) = item.text.as_mut().filter(|text| !text.tints.is_empty()) {
            for tint in &mut Arc::make_mut(text).tints {
                tint.color = convert_code(&tint.color, own, space);
            }
        }
        Cow::Owned(item)
    }
}

impl Scene {
    /// Whether something that shows has colors past sRGB, so that a wide canvas is worth it.
    pub fn is_wide(&self) -> bool {
        let wide = |item: &Item| item.visible && item.node.appearance.color_space.is_some();
        self.items.iter().any(wide)
    }

    /// The space that keeps every color of some layers and what is in them.
    pub(crate) fn space_of(&self, roots: &[usize]) -> Option<ColorSpace> {
        let mut stack = roots.to_vec();
        while let Some(index) = stack.pop() {
            let item = &self.items[index];
            if !item.node.visible {
                continue;
            }
            if let Some(space) = item.node.appearance.color_space {
                return Some(space);
            }
            stack.extend(&item.children);
        }
        None
    }

    /// The scene with only sRGB layers, for markup that writes colors itself.
    pub(crate) fn in_srgb(&self) -> Cow<'_, Self> {
        let wide = |item: &Item| item.node.appearance.color_space.is_some();
        if self.items.iter().any(wide) {
            Cow::Owned(self.clone().into_srgb())
        } else {
            Cow::Borrowed(self)
        }
    }

    pub(crate) fn into_srgb(mut self) -> Self {
        for item in &mut self.items {
            if item.node.appearance.color_space.is_some() {
                *item = item.in_space(None).into_owned();
                item.node.appearance.color_space = None;
            }
        }
        self
    }
}

/// Rewrites pixels for another space, clipping what it lacks.
pub(crate) fn recode(pixmap: &mut Pixmap, from: Option<ColorSpace>, to: Option<ColorSpace>) {
    static DECODE: LazyLock<[f32; 256]> =
        LazyLock::new(|| std::array::from_fn(|value| decode_channel(value as f32 / 255.)));
    static ENCODE: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let byte = |value: u16| (encode_channel(f32::from(value) / 65_535.) * 255.).round() as u8;
        (0..=u16::MAX).map(byte).collect()
    });
    if from == to {
        return;
    }
    let (decode, encode) = (&*DECODE, &*ENCODE);
    // Artwork has long runs of one color.
    let mut last = (
        PremultipliedColorU8::TRANSPARENT,
        PremultipliedColorU8::TRANSPARENT,
    );
    for pixel in pixmap.pixels_mut() {
        if *pixel != last.0 {
            let color = pixel.demultiply();
            let linear = [color.red(), color.green(), color.blue()].map(|c| decode[c as usize]);
            let [r, g, b] = convert_linear(linear, from, to)
                .map(|c| encode[(c.clamp(0., 1.) * 65_535.).round() as usize]);
            let new = tiny_skia::ColorU8::from_rgba(r, g, b, color.alpha()).premultiply();
            last = (*pixel, new);
        }
        *pixel = last.1;
    }
}

/// An sRGB color behind a picture that is in another space.
pub(crate) fn recode_rgb(color: [u8; 3], to: Option<ColorSpace>) -> [u8; 3] {
    let linear = color.map(|channel| decode_channel(f32::from(channel) / 255.));
    if to.is_none() {
        return color;
    }
    convert_linear(linear, None, to).map(|channel| (encode_channel(channel) * 255.).round() as u8)
}

/// Marks a PNG as Display P3 for readers that prefer this over its profile. The numbers are from
/// ITU-T H.273: P3 primaries, the sRGB curve, no matrix, full range.
pub(crate) const CICP: [u8; 4] = [12, 13, 0, 1];

/// An ICC profile for Display P3.
pub(crate) fn profile() -> Vec<u8> {
    let fixed = |value: f32| ((value * 65_536.).round() as i32).to_be_bytes();
    let numbers = |kind: &[u8; 4], values: &[f32]| {
        let mut out = [&kind[..], &[0; 4]].concat();
        out.extend(values.iter().flat_map(|value| fixed(*value)));
        out
    };
    let words = |text: &str| {
        let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut out = b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0cenUS".to_vec();
        out.extend((letters.len() as u32).to_be_bytes());
        out.extend(28u32.to_be_bytes());
        out.extend(letters);
        out.resize(out.len().next_multiple_of(4), 0);
        out
    };
    let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
    let sizes = [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.040_45];
    curve.extend(sizes.iter().flat_map(|value| fixed(*value)));
    let adapt = [
        1.047_882, 0.022_919, -0.050_217, 0.029_587, 0.990_479, -0.017_059, -0.009_232, 0.015_076,
        0.751_678,
    ];
    let mut tags = vec![
        (*b"desc", words("Display P3")),
        (*b"cprt", words("Public domain")),
        (*b"wtpt", numbers(b"XYZ ", &WHITE)),
        (*b"chad", numbers(b"sf32", &adapt)),
    ];
    tags.extend(PRIMARIES.map(|(name, color)| (*name, numbers(b"XYZ ", &color))));
    tags.extend([b"rTRC", b"gTRC", b"bTRC"].map(|name| (*name, curve.clone())));

    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    let start = 128 + 4 + tags.len() * 12;
    for (name, body) in tags {
        table.extend(name);
        table.extend(((start + data.len()) as u32).to_be_bytes());
        table.extend((body.len() as u32).to_be_bytes());
        data.extend(body);
    }
    let mut out = vec![0; 128];
    out[0..4].copy_from_slice(&((start + data.len()) as u32).to_be_bytes());
    out[8] = 4;
    out[12..24].copy_from_slice(b"mntrRGB XYZ ");
    // The first of January 2026.
    out[24..30].copy_from_slice(&[0x07, 0xEA, 0, 1, 0, 1]);
    out[36..40].copy_from_slice(b"acsp");
    for (at, value) in WHITE.iter().enumerate() {
        out[68 + at * 4..72 + at * 4].copy_from_slice(&fixed(*value));
    }
    out.extend(table);
    out.extend(data);
    out
}

/// Whether a picture's ICC profile has the primaries of Display P3.
pub(crate) fn is_display_p3(profile: &[u8]) -> bool {
    let word = |at: usize| {
        let bytes = profile.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    let count = word(128).unwrap_or(0).min(100) as usize;
    let tag = |name: &[u8; 4]| {
        let entries = (0..count).map(|index| 132 + index * 12);
        let entry = entries
            .into_iter()
            .find(|at| profile.get(*at..*at + 4) == Some(&name[..]))?;
        Some(word(entry + 4)? as usize)
    };
    PRIMARIES.iter().all(|(name, color)| {
        let Some(at) = tag(name) else { return false };
        color.iter().enumerate().all(|(axis, wanted)| {
            word(at.saturating_add(8 + axis * 4))
                .is_some_and(|value| (value as i32 as f32 / 65_536. - wanted).abs() < 0.003)
        })
    })
}
