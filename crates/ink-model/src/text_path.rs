//! Text that follows a curve instead of filling a box.

use crate::{Kind, Node};
use serde::{Deserialize, Serialize};

/// Sets a text layer along the first contour of its own `Node::path`. The text, its font and the
/// curve all stay editable. Text without a curve to follow is set in its box as usual.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextPath {
    /// Moves the text along the curve from where its alignment puts it, as a share of the curve's
    /// length. Text goes round a closed curve and is cut off at the ends of an open one.
    pub offset: f32,
    /// Distance from the curve to the baseline, in document units. Positive is towards the top of
    /// the letters.
    pub lift: f32,
    /// Runs the text along the other side of the curve, from its end to its start.
    pub flip: bool,
}

impl TextPath {
    pub fn scale(&mut self, by: f32) {
        self.lift *= by;
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(-1.0..=1.0).contains(&self.offset) {
            return Err("text can move along its path by -1 to 1 times its length".into());
        }
        if !(-10_000_000.0..=10_000_000.0).contains(&self.lift) {
            return Err("the distance between text and its path is out of range".into());
        }
        Ok(())
    }
}

impl Node {
    /// How a text layer follows its path, if it does.
    pub fn text_path(&self) -> Option<TextPath> {
        self.shape.text_path.filter(|_| {
            self.kind == Kind::Text
                && self
                    .path
                    .contours
                    .iter()
                    .any(|contour| contour.anchors.len() > 1)
        })
    }

    /// Whether `path` decides what the layer looks like, so that the two resize together.
    pub fn draws_path(&self) -> bool {
        self.kind == Kind::Path || self.text_path().is_some()
    }
}
