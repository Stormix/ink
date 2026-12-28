//! Edges that catch the light, over a layer's fills.

use super::{Canvas, Painter, glass};
use crate::{Item, style};
use ink_model::Blend;
use tiny_skia::{Mask, PremultipliedColorU8};

impl Painter<'_> {
    pub(super) fn bevel(&self, canvas: &mut Canvas, item: &Item) {
        let Some(bevel) = item.bevel().filter(|bevel| bevel.shows()) else {
            return;
        };
        let Some((path, rule, world)) = glass::footprint(item) else {
            return;
        };
        let Some(region) = canvas.region(world) else {
            return;
        };
        let place = canvas.map.pre_concat(item.world);
        let depth = bevel.depth * canvas.map.sx;
        let (Some(field), Some(mut layer), Some(mut mask)) = (
            glass::Field::new(&path, rule, place, region, depth),
            canvas.sub(region),
            Mask::new(region.width(), region.height()),
        ) else {
            return;
        };
        // A shape narrower than its two sloped edges slopes all the way.
        let depth = depth.min(field.deepest);
        if depth <= 0. {
            return;
        }
        let (sin, cos) = bevel.angle.to_radians().sin_cos();
        let turn = if bevel.sunken { -1. } else { 1. };
        let colors = [&bevel.highlight, &bevel.shade].map(|color| style::color(color));
        let width = region.width() as usize;
        for (index, pixel) in layer.pixmap.pixels_mut().iter_mut().enumerate() {
            let (x, y) = ((index % width) as f32 + 0.5, (index / width) as f32 + 0.5);
            let (distance, inward) = field.at(x, y);
            if distance >= depth {
                continue;
            }
            let facing = -(inward[0] * cos + inward[1] * sin) * turn;
            let color = colors[usize::from(facing < 0.)];
            let strength = bevel.light * facing.abs() * (1. - distance / depth);
            let alpha = (strength * color.alpha()).clamp(0., 1.) * 255.;
            let [r, g, b] =
                [color.red(), color.green(), color.blue()].map(|c| (c * alpha).round() as u8);
            *pixel = PremultipliedColorU8::from_rgba(r, g, b, alpha.round() as u8)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
        mask.fill_path(&path, rule, true, layer.map.pre_concat(item.world));
        layer.pixmap.apply_mask(&mask);
        canvas.stamp(&layer.pixmap, region, 1., Blend::Normal);
    }
}
