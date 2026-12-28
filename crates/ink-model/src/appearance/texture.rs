//! Grain over a layer and an uneven edge around it. Both follow the layer's own coordinates and a
//! seed, so they look the same at any zoom, in any export and wherever the layer moves.

use super::{is_color, normalize, unit};
use crate::Appearance;
use serde::{Deserialize, Serialize};

pub const MAX_NOISE_COLORS: usize = 8;
pub const MAX_TEXTURE_SEED: u32 = 999_999;
pub const MAX_ROUGH_DEPTH: f32 = 64.;
/// Smallest and largest grain of either texture, in the layer's units.
pub const TEXTURE_SIZES: std::ops::RangeInclusive<f32> = 0.25..=256.;

/// Square grains over everything the layer paints. The layer's transparency stays as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Noise {
    pub visible: bool,
    /// Each grain takes one of these.
    pub colors: Vec<String>,
    /// Side of a grain.
    pub size: f32,
    /// Share of the layer that has grains, from 0 to 1.
    pub density: f32,
    pub opacity: f32,
    pub seed: u32,
}

impl Default for Noise {
    fn default() -> Self {
        Self {
            visible: true,
            colors: vec!["#111111".into()],
            size: 2.,
            density: 0.5,
            opacity: 0.25,
            seed: 1,
        }
    }
}

/// Eats into the edge of everything the layer paints. It never paints past the old edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoughEdge {
    pub visible: bool,
    /// How far in the deepest notches reach.
    pub depth: f32,
    /// Distance between notches.
    pub size: f32,
    pub seed: u32,
}

impl Default for RoughEdge {
    fn default() -> Self {
        Self {
            visible: true,
            depth: 6.,
            size: 12.,
            seed: 1,
        }
    }
}

impl Noise {
    fn shows(&self) -> bool {
        self.visible && self.density > 0. && self.opacity > 0.
    }

    fn validate(&self) -> Result<(), String> {
        let fine = (1..=MAX_NOISE_COLORS).contains(&self.colors.len())
            && self.colors.iter().all(|color| is_color(color))
            && TEXTURE_SIZES.contains(&self.size)
            && unit(self.density)
            && unit(self.opacity)
            && self.seed <= MAX_TEXTURE_SEED;
        fine.then_some(()).ok_or_else(|| {
            format!(
                "noise needs 1 to {MAX_NOISE_COLORS} colors, a size from {} to {}, a density and \
                 opacity from 0 to 1 and a seed up to {MAX_TEXTURE_SEED}",
                TEXTURE_SIZES.start(),
                TEXTURE_SIZES.end(),
            )
        })
    }
}

impl RoughEdge {
    fn shows(&self) -> bool {
        self.visible && self.depth > 0.
    }

    fn validate(&self) -> Result<(), String> {
        let fine = (0.0..=MAX_ROUGH_DEPTH).contains(&self.depth)
            && TEXTURE_SIZES.contains(&self.size)
            && self.seed <= MAX_TEXTURE_SEED;
        fine.then_some(()).ok_or_else(|| {
            format!(
                "a rough edge needs a depth from 0 to {MAX_ROUGH_DEPTH}, a size from {} to {} and \
                 a seed up to {MAX_TEXTURE_SEED}",
                TEXTURE_SIZES.start(),
                TEXTURE_SIZES.end(),
            )
        })
    }
}

impl Appearance {
    /// The noise, if it changes anything.
    pub fn shown_noise(&self) -> Option<&Noise> {
        self.noise.as_ref().filter(|noise| noise.shows())
    }

    /// The rough edge, if it changes anything.
    pub fn shown_rough_edge(&self) -> Option<&RoughEdge> {
        self.rough_edge.as_ref().filter(|edge| edge.shows())
    }

    pub fn is_textured(&self) -> bool {
        self.shown_noise().is_some() || self.shown_rough_edge().is_some()
    }

    pub(super) fn validate_texture(&self) -> Result<(), String> {
        self.noise.as_ref().map_or(Ok(()), Noise::validate)?;
        self.rough_edge.as_ref().map_or(Ok(()), RoughEdge::validate)
    }

    pub(super) fn normalize_texture(&mut self) {
        let colors = self.noise.iter_mut().flat_map(|noise| &mut noise.colors);
        colors.for_each(normalize);
    }

    pub(super) fn scale_texture(&mut self, by: f32) {
        let size = |size: f32| (size * by).clamp(*TEXTURE_SIZES.start(), *TEXTURE_SIZES.end());
        if let Some(noise) = &mut self.noise {
            noise.size = size(noise.size);
        }
        if let Some(edge) = &mut self.rough_edge {
            edge.size = size(edge.size);
            edge.depth = (edge.depth * by).clamp(0., MAX_ROUGH_DEPTH);
        }
    }
}
