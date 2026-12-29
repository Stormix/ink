use std::collections::BTreeMap;

use ink_model::{Asset, MotionStyles, Node};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct Clip {
    pub(super) ink: u32,
    pub(super) roots: Vec<String>,
    pub(super) nodes: BTreeMap<String, Node>,
    pub(super) assets: BTreeMap<String, Asset>,
    /// The document it was copied from, where links to other screens still lead somewhere.
    #[serde(default)]
    pub(super) source: String,
    /// The motion styles that the layers follow.
    #[serde(default)]
    pub(super) motion_styles: MotionStyles,
}

impl Clip {
    pub(super) fn version(nodes: &BTreeMap<String, Node>) -> u32 {
        if nodes.values().any(Node::needs_v2) {
            2
        } else {
            1
        }
    }
}
