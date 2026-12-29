//! Color vision previews for Compare. The renderer and design checks always see the original.

use std::sync::LazyLock;

use ink_model::{
    Document, Rect, color_channels, convert_code, decode_channel, encode_channel, to_oklab,
};
use ink_scene::Scene;

use crate::lint::tokens::PaintUse;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vision {
    #[default]
    Original,
    Protanopia,
    Deuteranopia,
    Tritanopia,
}

impl Vision {
    // Machado, Oliveira & Fernandes (2009), severity 1.0, linear sRGB.
    // https://www.inf.ufrgs.br/~oliveira/pubs_files/CVD_Simulation/CVD_Simulation.html
    fn matrix(self) -> Option<[[f32; 3]; 3]> {
        Some(match self {
            Self::Original => return None,
            Self::Protanopia => [
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ],
            Self::Deuteranopia => [
                [0.367322, 0.860646, -0.227968],
                [0.280085, 0.672501, 0.047413],
                [-0.011820, 0.042940, 0.968881],
            ],
            Self::Tritanopia => [
                [1.255528, -0.076749, -0.178779],
                [-0.078411, 0.930809, 0.147602],
                [0.004733, 0.691367, 0.303900],
            ],
        })
    }

    /// Straight-alpha sRGB after P3 mapping, blending, effects and masks.
    pub fn raster(
        self,
        copy: &Document,
        scene: &Scene,
        area: Rect,
        scale: f32,
    ) -> Result<Vec<u8>, String> {
        let mut rgba = ink_scene::raster(copy, scene, area, scale)?;
        if let Some(matrix) = self.matrix() {
            let mut last = ([0; 3], [0; 3]);
            for [r, g, b, a] in rgba.as_chunks_mut::<4>().0 {
                let rgb = [*r, *g, *b];
                if *a == 0 {
                    continue;
                }
                if rgb != last.0 {
                    last = (rgb, transform(rgb, matrix));
                }
                [*r, *g, *b] = last.1;
            }
        }
        Ok(rgba)
    }

    /// Measure the two paints in isolation against the same backdrop as the preview.
    pub fn pair(self, copy: &Document, picks: [&PaintUse; 2], backdrop: [f32; 3]) -> Option<Pair> {
        let sample = |pick: &PaintUse| {
            let paint = pick.in_preview(copy.nodes.get(&pick.id)?)?;
            let code = convert_code(&paint.color, paint.color_space, None);
            let [r, g, b, a] = color_channels(&code);
            let rgb = [r, g, b].map(|c| (c * 255.).round() as u8);
            let rgb = self.matrix().map_or(rgb, |m| transform(rgb, m));
            let alpha = a * paint.opacity;
            Some(std::array::from_fn(|i| {
                let c = f32::from(rgb[i]) * alpha + backdrop[i] * 255. * (1. - alpha);
                c.round() as u8
            }))
        };
        let colors = [sample(picks[0])?, sample(picks[1])?];
        let [a, b] = colors.map(|rgb| to_oklab(rgb.map(|c| f32::from(c) / 255.), None));
        let distance = a
            .into_iter()
            .zip(b)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f32>()
            .sqrt();
        Some(Pair { colors, distance })
    }
}

fn transform(rgb: [u8; 3], matrix: [[f32; 3]; 3]) -> [u8; 3] {
    static LINEAR: LazyLock<[f32; 256]> =
        LazyLock::new(|| std::array::from_fn(|i| decode_channel(i as f32 / 255.)));
    let [r, g, b] = rgb.map(|c| LINEAR[c as usize]);
    matrix.map(|[x, y, z]| (encode_channel(x * r + y * g + z * b) * 255.).round() as u8)
}

pub struct Pair {
    pub colors: [[u8; 3]; 2],
    pub distance: f32,
}

impl Pair {
    pub fn close(&self) -> bool {
        self.distance <= 0.02
    }
}
