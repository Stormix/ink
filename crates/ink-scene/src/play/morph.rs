//! Moves layers from where they are in one view to where they are in another.

use super::*;
use crate::deck::Picture;

/// Why two layers count as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PairedBy {
    /// Someone gave both the same `design.prototype.pair`.
    Choice,
    /// It is the same layer in both views.
    Same,
    /// Both are the only instance of one component or of its set.
    Component,
    /// Both have the same name and kind at the same place in the tree.
    Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pair {
    pub from: String,
    pub to: String,
    pub by: PairedBy,
}

/// Two views and which of their layers belong together.
pub struct Morph {
    pub pairs: Vec<Pair>,
    /// Layers that only the first view has, and only the second. A layer in one that is listed is
    /// not listed itself.
    pub goes: Vec<String>,
    pub comes: Vec<String>,
}

impl Morph {
    pub fn new(_document: &Document, _from: &View, _to: &View) -> Self {
        Self {
            pairs: vec![],
            goes: vec![],
            comes: vec![],
        }
    }

    /// Draws the picture at `progress`, from 0 to 1 and already eased.
    pub fn frame(
        &self,
        document: &Document,
        _from: &View,
        to: &View,
        _progress: f32,
        scale: f32,
    ) -> Result<Picture, String> {
        to.picture(document, scale)
    }
}
