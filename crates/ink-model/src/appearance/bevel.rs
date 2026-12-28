//! An edge that catches light on one side and falls into shade on the other.

use super::{is_color, normalize, offset, size, unit};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bevel {
    pub visible: bool,
    /// Pressed into the surface instead of raised from it.
    pub sunken: bool,
    /// Width of the sloped edge.
    pub depth: f32,
    /// Strength of both sides, from 0 to 1.
    pub light: f32,
    /// Where the light comes from, in degrees clockwise from the right, like `Glass::angle`.
    pub angle: f32,
    /// Color of the side towards the light, and of the one away from it.
    pub highlight: String,
    pub shade: String,
}

impl Default for Bevel {
    fn default() -> Self {
        Self {
            visible: true,
            sunken: false,
            depth: 8.,
            light: 0.6,
            angle: 225.,
            highlight: "#FFFFFF".into(),
            shade: "#000000".into(),
        }
    }
}

impl Bevel {
    pub fn shows(&self) -> bool {
        self.visible && self.depth > 0. && self.light > 0.
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if is_color(&self.highlight)
            && is_color(&self.shade)
            && size(self.depth)
            && unit(self.light)
            && offset(self.angle)
        {
            Ok(())
        } else {
            Err("invalid bevel".into())
        }
    }

    pub(super) fn normalize_colors(&mut self) {
        normalize(&mut self.highlight);
        normalize(&mut self.shade);
    }

    pub(super) fn scale(&mut self, by: f32) {
        self.depth *= by;
    }
}
