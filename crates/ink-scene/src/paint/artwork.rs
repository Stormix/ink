//! Layers that cover the materials of a 3D model.

use super::{Budget, Canvas, Painter, pattern::DEEPEST, program};
use crate::{
    Item, Scene,
    patterns::{Patterns, Tile},
};
use ink_mesh::{Artwork, Print, Quality};
use ink_model::{ModelView, Source};
use std::sync::PoisonError;
use tiny_skia::{Pixmap, Transform};

/// Pixels along the longer side of what goes on a material.
const SIDE: f32 = 2048.;
const DRAFT_SIDE: f32 = 1024.;

impl Painter<'_> {
    /// The artwork on a model. A material whose layer is gone looks like it does in the file.
    pub(super) fn prints(&self, item: &Item, source: &Source) -> Vec<Print> {
        let Source::Model {
            model: ModelView { artwork, .. },
        } = source
        else {
            return vec![];
        };
        // Loops that nobody found before drawing end here.
        if self.nested >= DEEPEST {
            return vec![];
        }
        let prints = artwork.iter().filter_map(|art| {
            let tile = self.patterns.tile(item, &art.layer)?;
            let quality = self.budget.need.quality();
            let side = match quality {
                Quality::Draft => DRAFT_SIDE,
                Quality::Final => SIDE,
            };
            Some(Print {
                material: art.material.clone(),
                artwork: tile.artwork(quality, || self.artwork(tile, side))?,
            })
        });
        prints.collect()
    }

    fn artwork(&self, tile: &Tile, side: f32) -> Option<(Artwork, bool)> {
        let scale = side / tile.width.max(tile.height);
        let [width, height] = [tile.width, tile.height].map(|side| (side * scale).round().max(1.));
        let map = Transform::from_scale(width / tile.width, height / tile.height);
        let pixmap = Pixmap::new(width as u32, height as u32)?;
        // It is kept for every canvas tile and export, so what this one has left doesn't matter.
        let budget = Budget {
            need: self.budget.need,
            ..Budget::new(program::CAPTURE_WORK, false)
        };
        let painter = Painter {
            patterns: self.patterns,
            nested: self.nested + 1,
            ..Painter::new(&tile.scene, &budget)
        };
        let pixmap = crate::with_stack(tile.scene.depth, || {
            let mut canvas = Canvas::over(map, pixmap);
            painter.layer(&mut canvas, 0);
            canvas.pixmap
        });
        let trouble = budget.trouble.into_inner();
        let trouble = trouble.unwrap_or_else(PoisonError::into_inner);
        let is_whole = trouble.is_none();
        if trouble.is_some() {
            let outer = self.budget.trouble.lock();
            outer
                .unwrap_or_else(PoisonError::into_inner)
                .clone_from(&trouble);
        }
        let artwork = Artwork::new(pixmap.width(), pixmap.height(), pixmap.take())?;
        Some((artwork, is_whole))
    }
}

/// The artwork on a model for a file. Fails when a model in it can't be drawn.
pub(crate) fn prints(
    scene: &Scene,
    patterns: &Patterns,
    item: &Item,
    source: &Source,
) -> Result<Vec<Print>, String> {
    let budget = Budget::new(program::CAPTURE_WORK, false);
    let painter = Painter {
        patterns,
        ..Painter::new(scene, &budget)
    };
    let prints = painter.prints(item, source);
    drop(painter);
    let trouble = budget.trouble.into_inner();
    trouble
        .unwrap_or_else(PoisonError::into_inner)
        .map_or(Ok(prints), Err)
}
