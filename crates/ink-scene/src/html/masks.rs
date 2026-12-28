//! Layers under a mask. They stay live, and only the mask is a picture.

use super::Page;
use crate::{Item, masks, svg::n};
use std::fmt::Write;
use tiny_skia::Transform;

impl Page<'_> {
    /// The layers in a frame or group that has masks, in paint order.
    pub(super) fn masked(&mut self, out: &mut String, item: &Item) {
        let scene = self.scene;
        for run in masks::runs(&scene.items, &item.children) {
            let mut content = String::new();
            for child in run.layers {
                self.layer(&mut content, *child, scene.items[*child].placement());
            }
            let Some(mask) = run.mask else {
                out.push_str(&content);
                continue;
            };
            let (Some((image, area)), Some(back)) =
                (self.svg.mask_image(mask), item.world.invert())
            else {
                continue;
            };
            if self.live.is_some() {
                let warning = "the mask keeps its first look and place when layers react";
                self.svg.warn(&scene.items[mask.0], warning);
                if self.svg.blends(run.layers) {
                    let warning = "layers under the mask do not blend with what is behind it";
                    self.svg.warn(&scene.items[mask.0], warning);
                }
            }
            // The picture is upright in the world, so this leaves the parent's space and returns.
            let outer = back.pre_translate(area.x, area.y);
            let inner = item.world.post_translate(-area.x, -area.y);
            let _ = write!(
                out,
                "<div style=\"{}width:{}px;height:{}px;pointer-events:none;\
                 --ink-mask:url({image}) 0 0/100% 100% no-repeat;\
                 -webkit-mask:var(--ink-mask);mask:var(--ink-mask)\">\
                 <div style=\"{}width:0;height:0;pointer-events:auto\">{content}</div></div>",
                space(outer),
                n(area.width),
                n(area.height),
                space(inner),
            );
        }
    }
}

fn space(place: Transform) -> String {
    if place.is_identity() || place.is_translate() {
        let [left, top] = [place.tx, place.ty].map(n);
        return format!("position:absolute;left:{left}px;top:{top}px;");
    }
    let [a, b, c, d] = [place.sx, place.ky, place.kx, place.sy]
        .map(|value| (f64::from(value) * 1e6).round() / 1e6 + 0.);
    format!(
        "position:absolute;left:0;top:0;transform-origin:0 0;\
         transform:matrix({a},{b},{c},{d},{},{});",
        n(place.tx),
        n(place.ty),
    )
}
