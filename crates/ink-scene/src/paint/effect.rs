//! Shadows and blurs.

use super::{Canvas, Painter, mode, texture};
use crate::{Item, style, style::Shape};
use ink_model::{EffectKind, ShadowEffect, Source};
use tiny_skia::{
    BlendMode, Color, FilterQuality, Mask, Paint, Pixmap, PixmapPaint, PremultipliedColorU8,
    Stroke, Transform,
};

/// Standard deviation of a layer's own blurs together, where they are widest, in its own units.
pub fn layer_sigma(effects: &[EffectKind]) -> f32 {
    let squares = effects.iter().map(|effect| match effect {
        EffectKind::LayerBlur(blur) => blur.widest() * blur.widest() / 4.,
        _ => 0.,
    });
    squares.sum::<f32>().sqrt()
}

/// A shadow's offset in the world. It turns with its layer.
pub fn offset(world: Transform, shadow: &ShadowEffect) -> (f32, f32) {
    (
        world.sx * shadow.x + world.kx * shadow.y,
        world.ky * shadow.x + world.sy * shadow.y,
    )
}

/// The strength of a drop shadow cast from the layer's shape alone, and how far its stroke makes
/// that shape bigger. `None` when the shadow comes from everything the layer paints instead.
pub(crate) fn shadow_shape(item: &Item) -> Option<(f32, f32)> {
    Shape::of(item)?;
    if item.node.appearance.shown_rough_edge().is_some() {
        return None;
    }
    // A stroke with a shape of its own does more than grow the outline.
    let strokes = item.node.stroke_style();
    if strokes.is_some_and(|strokes| !strokes.art.is_empty()) {
        return None;
    }
    let fills = item.node.fills(item.local.width, item.local.height);
    if fills.is_empty() || style::tints(item).next().is_some() {
        return None;
    }
    let mut clear = 1.;
    for fill in &fills {
        if fill.pattern.is_some() {
            return None;
        }
        let alpha = match &fill.source {
            Source::Solid { color } => style::color(color).alpha(),
            Source::Gradient { .. } => 1.,
            Source::Mesh { .. }
            | Source::Image { .. }
            | Source::Shader { .. }
            | Source::Model { .. } => return None,
        };
        clear *= 1. - alpha * fill.opacity;
    }
    let [_, outset] = item.node.stroke_extents();
    Some((1. - clear, outset.into_iter().fold(0., f32::max)))
}

/// Wide blurs hide detail, so they are computed on fewer pixels.
fn shrink(sigma: f32) -> f32 {
    let mut shrink = 1.;
    while sigma / shrink > 8. {
        shrink *= 2.;
    }
    shrink
}

/// Fills a shape with its edges moved outwards by `amount`. `place` maps the layer's own space to
/// pixels.
pub(crate) fn silhouette(
    pixmap: &mut Pixmap,
    place: Transform,
    item: &Item,
    shape: Shape,
    amount: f32,
) {
    let Some((path, rule)) = style::outline(item, shape.grow(amount)) else {
        return;
    };
    let mut paint = Paint::default();
    pixmap.fill_path(&path, &paint, rule, place, None);
    if amount != 0. && matches!(shape, Shape::Curves | Shape::Glyphs) {
        if amount < 0. {
            paint.blend_mode = BlendMode::DestinationOut;
        }
        let line = Stroke {
            width: amount.abs() * 2.,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &line, place, None);
    }
}

fn alphas(pixmap: &Pixmap) -> Vec<u8> {
    pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect()
}

/// Replaces pixels with one color at the given coverage.
pub(crate) fn tint(
    pixmap: &mut Pixmap,
    coverage: impl Iterator<Item = u8>,
    color: Color,
    strength: f32,
) {
    let strength = strength * color.alpha();
    for (pixel, alpha) in pixmap.pixels_mut().iter_mut().zip(coverage) {
        let alpha = f32::from(alpha) * strength;
        let [r, g, b] =
            [color.red(), color.green(), color.blue()].map(|c| (c * alpha).round() as u8);
        *pixel = PremultipliedColorU8::from_rgba(r, g, b, alpha.round() as u8)
            .unwrap_or(PremultipliedColorU8::TRANSPARENT);
    }
}

/// Pixels to draw a blurred silhouette on, and where they go on the canvas.
pub(super) struct Cast {
    pub(super) canvas: Canvas,
    sigma: f32,
    pub(super) place: Transform,
}

impl Cast {
    /// Big enough for everything that shows in `target` once blurred and moved.
    pub(super) fn new(
        canvas: &Canvas,
        item: &Item,
        shadow: &ShadowEffect,
        target: tiny_skia::IntRect,
    ) -> Option<Self> {
        let sigma = shadow.blur / 2. * canvas.map.sx;
        let shrink = shrink(sigma);
        let (move_x, move_y) = offset(canvas.map.pre_concat(item.world), shadow);
        let margin = (sigma * 3.).ceil() + shrink;
        let left = (target.x() as f32 - move_x - margin).floor();
        let top = (target.y() as f32 - move_y - margin).floor();
        let side = |length: u32| ((length as f32 + margin * 2. + 1.) / shrink).ceil() as u32;
        let map = canvas
            .map
            .post_translate(-left, -top)
            .post_scale(1. / shrink, 1. / shrink);
        Some(Self {
            canvas: Canvas::new(map, side(target.width()), side(target.height()))?,
            sigma: sigma / shrink,
            place: Transform::from_scale(shrink, shrink)
                .post_translate(left + move_x, top + move_y),
        })
    }

    pub(super) fn blurred(&self) -> Vec<u8> {
        let pixmap = &self.canvas.pixmap;
        let mut alpha = alphas(pixmap);
        let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
        blur(&mut alpha, width, height, self.sigma);
        alpha
    }

    pub(super) fn draw(&self, onto: &mut Pixmap, place: Transform, blend_mode: BlendMode) {
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            blend_mode,
            ..PixmapPaint::default()
        };
        onto.draw_pixmap(0, 0, self.canvas.pixmap.as_ref(), &paint, place, None);
    }
}

impl Painter<'_> {
    /// Draws what a layer paints, to take its silhouette. Another painter does it, so that a layer
    /// `self` is to stop at is only found where it really is.
    pub(super) fn everything(&self, canvas: &mut Canvas, item: &Item) {
        let painter = Painter {
            patterns: self.patterns,
            nested: self.nested,
            ..Painter::new(self.scene, self.budget)
        };
        texture::textured(canvas, item, 1., |canvas, opacity| {
            painter.content(canvas, item, &[], opacity, false);
        });
    }

    /// Draws a blurred copy of the layer's silhouette behind it. With `cut`, nothing shows through
    /// the layer's own shape.
    pub(super) fn drop_shadow(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        shadow: &ShadowEffect,
        cut: bool,
    ) {
        let Some(target) = canvas.region(item.reach) else {
            return;
        };
        let Some(mut cast) = Cast::new(canvas, item, shadow, target) else {
            return;
        };
        let mut strength = shadow.opacity;
        match (shadow_shape(item), Shape::of(item)) {
            (Some((alpha, outset)), Some(shape)) => {
                strength *= alpha;
                let place = cast.canvas.map.pre_concat(item.world);
                let amount = shadow.spread + outset;
                silhouette(&mut cast.canvas.pixmap, place, item, shape, amount);
            }
            _ => self.everything(&mut cast.canvas, item),
        }
        let alpha = cast.blurred();
        let color = style::color(&shadow.color);
        tint(&mut cast.canvas.pixmap, alpha.into_iter(), color, strength);
        if !cut && let Some(blend) = mode(shadow.blend) {
            return cast.draw(&mut canvas.pixmap, cast.place, blend);
        }
        let Some(mut layer) = canvas.sub(target) else {
            return;
        };
        let place = cast
            .place
            .post_translate(-target.x() as f32, -target.y() as f32);
        cast.draw(&mut layer.pixmap, place, BlendMode::SourceOver);
        if cut
            && let Some((path, rule)) =
                Shape::of(item).and_then(|shape| style::outline(item, shape))
        {
            let erase = Paint {
                blend_mode: BlendMode::DestinationOut,
                ..Paint::default()
            };
            let place = layer.map.pre_concat(item.world);
            layer.pixmap.fill_path(&path, &erase, rule, place, None);
        }
        canvas.stamp(&layer.pixmap, target, 1., shadow.blend);
    }

    pub(super) fn inner_shadows(&self, canvas: &mut Canvas, item: &Item, effects: &[EffectKind]) {
        for effect in effects {
            if let EffectKind::InnerShadow(shadow) = effect {
                self.inner_shadow(canvas, item, shadow);
            }
        }
    }

    /// Shades the layer's shape where a smaller, moved and blurred copy of it does not reach.
    pub(super) fn inner_shadow(&self, canvas: &mut Canvas, item: &Item, shadow: &ShadowEffect) {
        let Some(target) = canvas.region(item.reach) else {
            return;
        };
        let (Some(mut cast), Some(mut layer)) =
            (Cast::new(canvas, item, shadow, target), canvas.sub(target))
        else {
            return;
        };
        let shape = Shape::of(item);
        let mask = match shape {
            Some(shape) => {
                let place = cast.canvas.map.pre_concat(item.world);
                silhouette(&mut cast.canvas.pixmap, place, item, shape, -shadow.spread);
                let mask = Mask::new(target.width(), target.height());
                let (Some(mut mask), Some((path, rule))) = (mask, style::outline(item, shape))
                else {
                    return;
                };
                mask.fill_path(&path, rule, true, layer.map.pre_concat(item.world));
                mask
            }
            None => {
                self.everything(&mut cast.canvas, item);
                let Some(mut whole) = canvas.sub(target) else {
                    return;
                };
                self.everything(&mut whole, item);
                Mask::from_pixmap(whole.pixmap.as_ref(), tiny_skia::MaskType::Alpha)
            }
        };
        let light = cast.blurred();
        let shade = light.into_iter().map(|alpha| 255 - alpha);
        let color = style::color(&shadow.color);
        tint(&mut cast.canvas.pixmap, shade, color, shadow.opacity);
        let place = cast
            .place
            .post_translate(-target.x() as f32, -target.y() as f32);
        cast.draw(&mut layer.pixmap, place, BlendMode::Source);
        layer.pixmap.apply_mask(&mask);
        canvas.stamp(&layer.pixmap, target, 1., shadow.blend);
    }
}

/// Radii of three box blurs that together come close to a Gaussian.
fn boxes(sigma: f32) -> [usize; 3] {
    let ideal = (sigma * sigma * 4. + 1.).sqrt();
    let mut lower = ideal.floor() as usize;
    if lower.is_multiple_of(2) {
        lower -= 1;
    }
    let low = lower as f32;
    let narrow =
        ((12. * sigma * sigma - 3. * low * low - 12. * low - 9.) / (-4. * low - 4.)).round();
    [0., 1., 2.].map(|pass| (if pass < narrow { lower } else { lower + 2 }) / 2)
}

/// Blurs one channel. Outside is empty.
pub(crate) fn blur(alpha: &mut Vec<u8>, width: usize, height: usize, sigma: f32) {
    if sigma < 0.1 {
        return;
    }
    let mut scratch = vec![0; alpha.len()];
    for radius in boxes(sigma) {
        // Each pass also transposes, so two of them cover both directions.
        smear(alpha, &mut scratch, width, height, radius);
        smear(&scratch, alpha, height, width, radius);
    }
}

fn smear(from: &[u8], to: &mut [u8], width: usize, height: usize, radius: usize) {
    let window = (radius * 2 + 1) as u32;
    for y in 0..height {
        let row = &from[y * width..(y + 1) * width];
        let mut sum: u32 = row.iter().take(radius).map(|value| u32::from(*value)).sum();
        for x in 0..width {
            sum += row.get(x + radius).map_or(0, |value| u32::from(*value));
            to[x * height + y] = ((sum + window / 2) / window) as u8;
            if x >= radius {
                sum -= u32::from(row[x - radius]);
            }
        }
    }
}

/// Blurs pixels in place. Outside is empty, or repeats the edge when `extend` is set.
pub fn soften(pixmap: &mut Pixmap, sigma: f32, extend: bool) {
    if sigma < 0.1 {
        return;
    }
    let shrink = shrink(sigma);
    if shrink <= 1. {
        return smooth(pixmap, sigma, extend);
    }
    let Some(mut small) = reduce(pixmap, shrink as u32, extend) else {
        return;
    };
    smooth(&mut small, sigma / shrink, extend);
    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        blend_mode: BlendMode::Source,
        ..PixmapPaint::default()
    };
    let place = Transform::from_scale(shrink, shrink);
    pixmap.draw_pixmap(0, 0, small.as_ref(), &paint, place, None);
}

/// Averages blocks of pixels. Blocks over the edge count what is missing as empty or repeated.
fn reduce(pixmap: &Pixmap, by: u32, extend: bool) -> Option<Pixmap> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut small = Pixmap::new(width.div_ceil(by), height.div_ceil(by))?;
    let across = small.width();
    let from = pixmap.data();
    for (index, out) in small.data_mut().chunks_exact_mut(4).enumerate() {
        let (left, top) = (index as u32 % across * by, index as u32 / across * by);
        let (right, bottom) = ((left + by).min(width), (top + by).min(height));
        let mut sum = [0u32; 4];
        for y in top..bottom {
            let start = (y * width + left) as usize * 4;
            let row = &from[start..start + (right - left) as usize * 4];
            for pixel in row.chunks_exact(4) {
                for (sum, value) in sum.iter_mut().zip(pixel) {
                    *sum += u32::from(*value);
                }
            }
        }
        let count = if extend {
            (right - left) * (bottom - top)
        } else {
            by * by
        };
        for (out, sum) in out.iter_mut().zip(sum) {
            *out = ((sum + count / 2) / count) as u8;
        }
    }
    Some(small)
}

fn smooth(pixmap: &mut Pixmap, sigma: f32, extend: bool) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let data = pixmap.data_mut();
    let mut scratch = vec![0; data.len()];
    for radius in boxes(sigma) {
        smear_pixels(data, &mut scratch, width, height, radius, extend);
        smear_pixels(&scratch, data, height, width, radius, extend);
    }
}

/// `smear` for four channels at once.
fn smear_pixels(
    from: &[u8],
    to: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    extend: bool,
) {
    let window = (radius * 2 + 1) as u32;
    for (y, row) in from.chunks_exact(width * 4).enumerate() {
        let at = |x: isize| -> [u32; 4] {
            let inside = x.clamp(0, width as isize - 1);
            if inside != x && !extend {
                return [0; 4];
            }
            let start = inside as usize * 4;
            [row[start], row[start + 1], row[start + 2], row[start + 3]].map(u32::from)
        };
        let reach = radius as isize;
        let mut sum = [0u32; 4];
        let add = |sum: &mut [u32; 4], pixel: [u32; 4]| {
            for (sum, value) in sum.iter_mut().zip(pixel) {
                *sum += value;
            }
        };
        for x in -reach..reach {
            add(&mut sum, at(x));
        }
        for x in 0..width {
            add(&mut sum, at(x as isize + reach));
            let start = (x * height + y) * 4;
            for (out, sum) in to[start..start + 4].iter_mut().zip(sum) {
                *out = ((sum + window / 2) / window) as u8;
            }
            for (sum, value) in sum.iter_mut().zip(at(x as isize - reach)) {
                *sum -= value;
            }
        }
    }
}
