//! Layers under a mask, as an SVG mask that keeps both editable.

use super::{Pieces, Writer, markup::*};
use crate::{
    Item, geometry,
    masks::{self, Run},
    paint,
    style::Shape,
};
use ink_model::{Blend, MaskMode, Rect};
use std::fmt::Write;
use tiny_skia::Transform;

impl Writer<'_> {
    /// The layers in a frame or group, in paint order.
    pub(super) fn layers(&mut self, out: &mut Pieces, item: &Item) {
        let scene = self.scene;
        for run in masks::runs(&scene.items, &item.children) {
            let Some(mask) = run.mask else {
                for child in run.layers {
                    self.layer(out, *child);
                }
                continue;
            };
            let mut pieces = Pieces::default();
            for child in run.layers {
                self.layer(&mut pieces, *child);
            }
            let content = pieces.finish();
            if content.is_empty() {
                continue;
            }
            if let Some(name) = self.mask(mask, item.world) {
                let masked = format!("<g mask=\"url(#{name})\">{content}</g>");
                out.put(&masked, Blend::Normal);
            }
        }
    }

    /// Defines a mask for use in the space that `world` maps from. `None` when nothing shows.
    fn mask(&mut self, (index, mode): (usize, MaskMode), world: Transform) -> Option<String> {
        let area = masks::extent(&self.scene.items, (index, mode))?;
        let area = geometry::grow(geometry::cover(world.invert()?, area), 1.);
        let content = if mode == MaskMode::Shape {
            self.outline(index)
        } else {
            let mut pieces = Pieces::default();
            self.layer(&mut pieces, index);
            pieces.finish()
        };
        let kind = match mode {
            MaskMode::Brightness => "luminance",
            MaskMode::Shape | MaskMode::Transparency => "alpha",
        };
        let name = self.name();
        let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(n);
        let _ = write!(
            self.defs,
            "<mask id=\"{name}\" maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" \
             width=\"{width}\" height=\"{height}\" mask-type=\"{kind}\" \
             style=\"mask-type:{kind}\">{content}</mask>"
        );
        Some(name)
    }

    /// The outline of a layer, or of what is in a group, in white.
    fn outline(&mut self, index: usize) -> String {
        let scene = self.scene;
        let item = &scene.items[index];
        let mut out = format!("<g{}>", transform(item.placement()));
        if let Some(shape) = Shape::of(item) {
            out.push_str(&element(item, shape, " fill=\"#FFFFFF\"", false));
        } else {
            for run in masks::runs(&scene.items, &item.children) {
                let shown = run.layers.iter();
                let shown = shown.filter(|child| scene.items[**child].node.visible);
                let shapes: String = shown.map(|child| self.outline(*child)).collect();
                match run.mask {
                    None => out.push_str(&shapes),
                    Some(mask) => {
                        if let Some(name) = self.mask(mask, item.world) {
                            let _ = write!(out, "<g mask=\"url(#{name})\">{shapes}</g>");
                        }
                    }
                }
            }
        }
        out.push_str("</g>");
        out
    }

    /// Whether masked layers blend with what is behind them, which an SVG or CSS mask prevents, or
    /// a mask holds a background effect, which has nothing behind it there.
    pub(super) fn mask_needs_pixels(&self, item: &Item) -> bool {
        let items = &self.scene.items;
        masks::runs(items, &item.children).any(|Run { mask, layers }| {
            let Some((mask, mode)) = mask else {
                return false;
            };
            let mut inside = paint::within(items, mask);
            mode != MaskMode::Shape
                && inside.any(|item| item.node.visible && paint::is_frosted(&item.node))
                || self.blends(layers)
        })
    }

    /// A mask for CSS, as the address of a picture, with the part of the world it covers.
    pub fn mask_image(&mut self, mask: (usize, MaskMode)) -> Option<(String, Rect)> {
        let area = masks::extent(&self.scene.items, mask)?;
        let item = &self.scene.items[mask.0];
        let scale = self
            .scale(item, area)
            .min(32_766. / area.width.max(area.height).max(1.));
        let pixels = paint::mask_picture(self.scene, mask, area, scale)?;
        self.warn(item, "the mask became an image");
        Some((png_source(&pixels)?, covered(area, &pixels, scale)))
    }
}
