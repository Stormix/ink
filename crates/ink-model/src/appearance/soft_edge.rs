//! One side of a layer that fades out.

use super::size;
use serde::{Deserialize, Serialize};

/// A side of the layer's own box, so it turns and flips with the layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoftSide {
    Top,
    Right,
    #[default]
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SoftEdge {
    pub visible: bool,
    pub side: SoftSide,
    /// How far inside the box the layer is whole again. It is clear at the side itself.
    pub depth: f32,
}

impl Default for SoftEdge {
    fn default() -> Self {
        Self {
            visible: true,
            side: SoftSide::Bottom,
            depth: 32.,
        }
    }
}

impl SoftEdge {
    pub fn shows(&self) -> bool {
        self.visible && self.depth > 0.
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if size(self.depth) {
            Ok(())
        } else {
            Err("invalid soft edge".into())
        }
    }

    pub(super) fn scale(&mut self, by: f32) {
        self.depth *= by;
    }
}
