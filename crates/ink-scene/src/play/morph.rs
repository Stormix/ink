//! Moves layers from where they are in one view to where they are in another.

mod blurs;
mod edges;
mod gradient;
mod mix;
mod pairs;
mod parts;
mod stroke_art;
mod texture;

use super::*;
use crate::{
    Images,
    deck::{self, Picture},
    patterns::Patterns,
};
use ink_model::{Asset, DocumentFont};
use pairs::Side;
use parts::Part;
use std::sync::Arc;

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
    /// Matching text, picture or unnamed shape.
    Content,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pair {
    pub from: String,
    pub to: String,
    pub by: PairedBy,
}

/// Two views and which of their layers belong together.
pub struct Morph {
    /// The two screens come first, unless one of them pairs with nothing. They pair by name when
    /// they are not the same one.
    pub pairs: Vec<Pair>,
    /// Layers that only the first view has, and only the second. A layer in one that is listed is
    /// not listed itself.
    pub goes: Vec<String>,
    pub comes: Vec<String>,
    parts: Vec<Part>,
    images: Images,
    patterns: Arc<Patterns>,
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
            patterns: Patterns::join(&from.scene().patterns, &to.scene().patterns),
            fonts: document.fonts.clone(),
            files: files.collect(),
            images,
        }
    }

    /// The size of the picture at `progress`, in units of the screens. On the way it has room for
    /// both views.
    pub fn size(from: &View, to: &View, progress: f32) -> [f32; 2] {
        let [first, last] = [from, to].map(|view| [view.slide().width, view.slide().height]);
        if progress <= 0. {
            first
        } else if progress >= 1. {
            last
        } else {
            [first[0].max(last[0]), first[1].max(last[1])]
        }
    }

    /// Draws the picture at `progress`, from 0 to 1 and already eased. The screen is at its top
    /// left, and what is outside the size that the screen has by then is clear.
    pub fn frame(
        &self,
        document: &Document,
        from: &View,
        to: &View,
        progress: f32,
        scale: f32,
    ) -> Result<Picture, String> {
        if progress <= 0. {
            return from.picture(document, scale);
        }
        if progress >= 1. {
            return to.picture(document, scale);
        }
        let between = Document {
            roots: vec![parts::name(0)],
            nodes: parts::draw(&self.parts, progress),
            fonts: self.fonts.clone(),
            assets: self.files.clone(),
            ..Document::default()
        };
        let mut scene = crate::resolve_expanded(&between, &self.images);
        scene.patterns = self.patterns.clone();
        let size = Self::size(from, to, progress);
        let mut picture = deck::draw(document, &scene, size, scale)?;
        let pixels = [picture.width as f32, picture.height as f32];
        // Whole pixels at both ends, as the pictures of the views have.
        let ends = [0., 1.].map(|end| {
            let screen = Self::size(from, to, end);
            [0, 1].map(|axis| (screen[axis] / size[axis] * pixels[axis]).round())
        });
        picture.rgba = cut(&picture, mix::numbers(ends[0], ends[1], progress));
        Ok(picture)
    }
}

/// Puts white behind the part of a picture up to these pixels, and clears the rest.
fn cut(picture: &Picture, [across, down]: [f32; 2]) -> Arc<[u8]> {
    let share = |edge: f32, pixel: usize| (edge - pixel as f32).clamp(0., 1.);
    let mut rgba = picture.rgba.to_vec();
    let rows = rgba.chunks_exact_mut(picture.width as usize * 4);
    for (y, row) in rows.enumerate() {
        let down = share(down, y);
        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let shown = down * share(across, x);
            if shown <= 0. {
                pixel.fill(0);
                continue;
            }
            deck::put_on_white(pixel);
            pixel[3] = (shown * 255.).round() as u8;
        }
    }
    rgba.into()
}

/// Frames are drawn on several threads at once.
const _: () = {
    const fn is_shared<T: Send + Sync>() {}
    is_shared::<Morph>();
};
