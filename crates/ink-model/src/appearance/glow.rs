//! Light around a layer, or along the inside of its edge.

use super::{Blend, ShadowEffect, is_color, normalize, offset, size, unit};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Glow {
    pub visible: bool,
    pub color: String,
    /// Twice the standard deviation, like `Shadow::blur`.
    pub blur: f32,
    /// How far the light keeps its full strength before it fades.
    pub spread: f32,
    pub opacity: f32,
    pub blend: Blend,
}

impl Default for Glow {
    fn default() -> Self {
        Self {
            visible: true,
            color: "#7CB7FF".into(),
            blur: 24.,
            spread: 0.,
            opacity: 0.8,
            blend: Blend::Normal,
        }
    }
}

impl Glow {
    pub fn shows(&self) -> bool {
        self.visible && self.opacity > 0.
    }

    /// The shadow that spreads the same way.
    pub fn shadow(&self) -> ShadowEffect {
        ShadowEffect {
            x: 0.,
            y: 0.,
            blur: self.blur,
            spread: self.spread,
            color: self.color.clone(),
            opacity: self.opacity,
            blend: self.blend,
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if is_color(&self.color) && size(self.blur) && offset(self.spread) && unit(self.opacity) {
            Ok(())
        } else {
            Err("invalid glow".into())
        }
    }

    pub(super) fn normalize_colors(&mut self) {
        normalize(&mut self.color);
    }

    pub(super) fn scale(&mut self, by: f32) {
        self.blur *= by;
        self.spread *= by;
    }
}
