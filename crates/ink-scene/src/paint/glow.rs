//! Light around a layer and along the inside of its edge.

use super::{
    Canvas, Painter,
    effect::{Cast, shadow_shape, silhouette, tint},
};
use crate::{Item, geometry, style, style::Shape};
use ink_model::{Node, Rect};
use tiny_skia::{BlendMode, PixmapPaint, Transform};

/// Grows what a layer reaches by the light around it.
pub(super) fn reach(node: &Node, reach: Rect) -> Option<Rect> {
    let glow = node.appearance.outer_glow.as_ref()?;
    // Three standard deviations, with the blur radius being two.
    let edge = glow.blur * 1.5 + glow.spread.max(0.);
    glow.shows().then(|| geometry::grow(reach, edge))
}

impl Painter<'_> {
    /// Unlike a shadow without an offset, this stays out of a layer that is see-through.
    pub(super) fn outer_glow(&self, canvas: &mut Canvas, item: &Item) {
        let glow = item.node.appearance.outer_glow.as_ref();
        let Some(glow) = glow.filter(|glow| glow.shows()) else {
            return;
        };
        let Some(target) = canvas.region(item.reach) else {
            return;
        };
        let (Some(mut cast), Some(mut own), Some(mut light)) = (
            Cast::new(canvas, item, &glow.shadow(), target),
            canvas.sub(target),
            canvas.sub(target),
        ) else {
            return;
        };
        match (shadow_shape(item), Shape::of(item)) {
            (Some((_, outset)), Some(shape)) => {
                let place = cast.canvas.map.pre_concat(item.world);
                let amount = glow.spread + outset;
                silhouette(&mut cast.canvas.pixmap, place, item, shape, amount);
                let place = own.map.pre_concat(item.world);
                silhouette(&mut own.pixmap, place, item, shape, outset);
            }
            _ => {
                self.everything(&mut cast.canvas, item);
                self.everything(&mut own, item);
            }
        }
        let alpha = cast.blurred();
        let color = style::color(&glow.color);
        tint(
            &mut cast.canvas.pixmap,
            alpha.into_iter(),
            color,
            glow.opacity,
        );
        let place = cast
            .place
            .post_translate(-target.x() as f32, -target.y() as f32);
        cast.draw(&mut light.pixmap, place, BlendMode::SourceOver);
        let erase = PixmapPaint {
            blend_mode: BlendMode::DestinationOut,
            ..PixmapPaint::default()
        };
        let still = Transform::identity();
        light
            .pixmap
            .draw_pixmap(0, 0, own.pixmap.as_ref(), &erase, still, None);
        canvas.stamp(&light.pixmap, target, 1., glow.blend);
    }

    pub(super) fn inner_glow(&self, canvas: &mut Canvas, item: &Item) {
        let glow = item.node.appearance.inner_glow.as_ref();
        if let Some(glow) = glow.filter(|glow| glow.shows()) {
            self.inner_shadow(canvas, item, &glow.shadow());
        }
    }
}
