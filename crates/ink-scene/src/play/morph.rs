//! Moves layers from where they are in one view to where they are in another.

mod mix;
mod pairs;
mod parts;

use super::*;
use crate::{Images, deck::Picture};
use ink_model::{Asset, DocumentFont};
use pairs::Side;
use parts::Part;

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
    /// The two screens come first. They pair by name unless they are the same one.
    pub pairs: Vec<Pair>,
    /// Layers that only the first view has, and only the second. A layer in one that is listed is
    /// not listed itself.
    pub goes: Vec<String>,
    pub comes: Vec<String>,
    parts: Vec<Part>,
    images: Images,
    fonts: Vec<DocumentFont>,
    /// The files of `fonts`.
    files: BTreeMap<String, Asset>,
}

impl Morph {
    pub fn new(document: &Document, from: &View, to: &View) -> Self {
        let (mut before, mut after) = (Side::new(from), Side::new(to));
        let pairs = pairs::find(document, [from, to], [&mut before, &mut after]);
        let mut images = from.scene().images.clone();
        let more = to.scene().images.iter();
        images.extend(more.map(|(id, image)| (id.clone(), image.clone())));
        let files = document.fonts.iter().filter_map(|font| {
            let file = document.assets.get(&font.asset)?;
            Some((font.asset.clone(), file.clone()))
        });
        let depth = from.scene().depth.max(to.scene().depth);
        Self {
            pairs,
            goes: before.alone(),
            comes: after.alone(),
            parts: crate::with_stack(depth, || parts::build(&before, &after, &images)),
            fonts: document.fonts.clone(),
            files: files.collect(),
            images,
        }
    }

    /// Draws the picture at `progress`, from 0 to 1 and already eased. It has the size of the
    /// second view, with the first one at its top left.
    pub fn frame(
        &self,
        document: &Document,
        from: &View,
        to: &View,
        progress: f32,
        scale: f32,
    ) -> Result<Picture, String> {
        if progress >= 1. {
            return to.picture(document, scale);
        }
        let (first, last) = (from.slide(), to.slide());
        if progress <= 0. {
            return if (first.width, first.height) == (last.width, last.height) {
                from.picture(document, scale)
            } else {
                last.on_white(document, first.scene(), scale)
            };
        }
        let between = Document {
            roots: vec![parts::name(0)],
            nodes: parts::draw(&self.parts, progress),
            fonts: self.fonts.clone(),
            assets: self.files.clone(),
            ..Document::default()
        };
        let scene = crate::resolve_expanded(&between, &self.images);
        last.on_white(document, &scene, scale)
    }
}

/// Frames are drawn on several threads at once.
const _: () = {
    const fn is_shared<T: Send + Sync>() {}
    is_shared::<Morph>();
};
