//! What a canvas holds, and layers that are written for something else.

use super::{Canvas, Painter};
use crate::{Item, color_space::recode, headroom::flatten};
use ink_model::{ColorSpace, Shader};
use std::borrow::Cow;
use tiny_skia::{IntRect, Pixmap, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Medium {
    /// Colors, in sRGB without a space.
    Color(Option<ColorSpace>),
    /// Stops above white. See `crate::headroom`.
    Gain,
}

impl Painter<'_> {
    pub(super) fn space(&self) -> Option<ColorSpace> {
        match self.medium {
            Medium::Color(space) => space,
            Medium::Gain => None,
        }
    }

    /// The level pictures and shaders of a layer are flattened to in a gain map.
    pub(super) fn level(&self, item: &Item) -> Option<u8> {
        (self.medium == Medium::Gain)
            .then(|| self.scene.index.get(&item.node.id))
            .flatten()
            .map(|index| self.scene.level_of(*index))
    }

    /// A layer written for this canvas.
    pub(super) fn written(&self, index: usize) -> Cow<'_, Item> {
        let item = &self.scene.items[index];
        match self.medium {
            Medium::Color(space) => item.in_space(space),
            Medium::Gain => Cow::Owned(item.in_level(self.scene.level_of(index))),
        }
    }

    /// `fragment`, with what the program reads and writes in the layer's own space.
    pub(super) fn fragment_in_space(
        &self,
        canvas: &Canvas,
        item: &Item,
        shader: &Shader,
        region: IntRect,
    ) -> Option<(Pixmap, Transform)> {
        if let Some(level) = self.level(item) {
            let (mut pixels, place) = self.fragment(canvas, item, shader, region)?;
            flatten(&mut pixels, level);
            return Some((pixels, place));
        }
        let own = item.node.appearance.color_space;
        let space = self.space();
        if own == space {
            return self.fragment(canvas, item, shader, region);
        }
        let copy = |pixmap: &Pixmap| {
            let mut pixmap = pixmap.clone();
            recode(&mut pixmap, space, own);
            pixmap
        };
        let (mut pixels, place) = if self.scene.shaders.samples_canvas(item) {
            let mut source = Canvas::over(canvas.map, copy(&canvas.pixmap));
            source.backdrop = canvas.backdrop.as_ref().map(copy);
            self.fragment(&source, item, shader, region)?
        } else {
            self.fragment(canvas, item, shader, region)?
        };
        recode(&mut pixels, own, space);
        Some((pixels, place))
    }
}
