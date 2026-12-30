use crate::load::Texture;
use rune_core::color::{srgb_decode, srgb_encode};
use std::sync::Arc;

/// A picture to put on a material. Renderers keep it for as long as it is held.
#[derive(Debug)]
pub struct Artwork(pub(crate) Texture);

/// Covers the material with this ID. It is stretched over the UV map, with its top left at zero.
#[derive(Clone, Debug)]
pub struct Print {
    pub material: String,
    pub artwork: Arc<Artwork>,
}

impl Artwork {
    /// From rows of sRGB pixels whose colors were multiplied by their alpha the way they are.
    /// Light mixes evenly on a surface, so here that has to happen to the light instead.
    pub fn new(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Self> {
        let is_whole = rgba.len() as u64 == u64::from(width) * u64::from(height) * 4;
        if !is_whole || rgba.is_empty() {
            return None;
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = f32::from(pixel[3]) / 255.;
            if alpha > 0. && alpha < 1. {
                for value in &mut pixel[..3] {
                    let light = srgb_decode((f32::from(*value) / 255. / alpha).min(1.)) * alpha;
                    *value = (srgb_encode(light) * 255.).round() as u8;
                }
            }
        }
        Some(Self(Texture {
            width,
            height,
            rgba,
        }))
    }
}
