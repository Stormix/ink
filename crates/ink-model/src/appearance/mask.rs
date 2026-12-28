//! Layers that hide parts of the layers over them.

use crate::Node;
use serde::{Deserialize, Serialize};

/// What decides how much of the layers over a mask shows. The mask itself is not drawn.
///
/// A mask covers the later layers in the same frame or group, up to the next mask. It does nothing
/// while it is hidden, directly on a page or in a boolean group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskMode {
    /// The inside of its outline, whatever its paint, opacity and effects.
    #[default]
    Shape,
    /// How opaque its finished picture is.
    Transparency,
    /// How light its finished picture is. Black and clear parts hide.
    Brightness,
}

impl MaskMode {
    pub const ALL: [Self; 3] = [Self::Shape, Self::Transparency, Self::Brightness];
}

impl Node {
    /// Whether the layer is set to mask the ones over it.
    pub fn is_mask(&self) -> bool {
        self.appearance.mask.is_some()
    }
}
