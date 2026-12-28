//! Noise and rough edges. Every value comes from the layer's own coordinates, so tiles line up and
//! a capture at another scale shows the same grains and notches.

use super::Canvas;
use crate::{Item, geometry, style};
use ink_model::{Blend, Noise, RoughEdge};
use tiny_skia::{IntRect, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};

/// Edges further away than this many pixels are looked for in a smaller picture.
const MOST_MARGIN: f32 = 512.;
/// Grains smaller than this many pixels are drawn as their average.
const LEAST_GRAIN: f32 = 0.25;

/// Runs `draw`, then textures what it drew. Without a texture it draws straight on the canvas.
pub(super) fn textured(
    canvas: &mut Canvas,
    item: &Item,
    opacity: f32,
    draw: impl Fn(&mut Canvas, f32),
) {
    let look = &item.node.appearance;
    if !look.is_textured() {
        return draw(canvas, opacity);
    }
    let Some(mut region) = canvas.region(item.reach) else {
        return;
    };
    // Clipping a curve changes its antialias coverage. For small shapes, keep the same
    // outline in every tile, including when coverage feeds the rough-edge distance field.
    let size = geometry::cover(canvas.map, item.reach);
    if size.width.max(size.height) <= 128.
        && let Some(whole) = canvas.region_within(item.reach, 128)
    {
        region = whole;
    }
    let place = canvas.map_in(region).pre_concat(item.world);
    let Some(to_local) = place.invert() else {
        return;
    };
    let across = place.sx.hypot(place.ky);
    let down = place.kx.hypot(place.sy);
    let scale = across.min(down);
    let drawn = match look.shown_rough_edge() {
        Some(edge) => roughened(canvas, item, region, (edge, to_local, scale), &draw),
        None => layer(canvas, region).map(|mut layer| {
            draw(&mut layer, 1.);
            layer.pixmap
        }),
    };
    let Some(mut pixmap) = drawn else { return };
    if let Some(noise) = look.shown_noise() {
        grain(&mut pixmap, noise, to_local, scale);
    }
    canvas.stamp(&pixmap, region, opacity, Blend::Normal);
}

/// An empty canvas for part of another one, or for what is just outside it.
fn layer(canvas: &Canvas, region: IntRect) -> Option<Canvas> {
    let mut layer = canvas.sub(region)?;
    if let Some(from) = &canvas.backdrop {
        let mut backdrop = Pixmap::new(region.width(), region.height())?;
        backdrop.draw_pixmap(
            -region.x(),
            -region.y(),
            from.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        layer.backdrop = Some(backdrop);
    }
    Some(layer)
}

fn roughened(
    canvas: &Canvas,
    item: &Item,
    region: IntRect,
    (edge, to_local, scale): (&RoughEdge, Transform, f32),
    draw: &impl Fn(&mut Canvas, f32),
) -> Option<Pixmap> {
    let depth = edge.depth * scale;
    let margin = depth.ceil() + 2.;
    let shrink = (MOST_MARGIN / margin).min(1.);
    // Clear pixels around the layer show where it ends. Past the margin it counts as going on.
    let around = geometry::grow(item.reach, 2. / (canvas.map.sx * shrink));
    let extra = if region.width().max(region.height()) <= 130 { 130 } else { 0 };
    let wide = canvas.region_within(around, (margin as i32).max(extra))?;
    let (left, top) = (region.x() - wide.x(), region.y() - wide.y());

    let (mut pixmap, field) = if shrink < 1. {
        let mut own = layer(canvas, region)?;
        draw(&mut own, 1.);
        let side = |length: u32| (length as f32 * shrink).ceil().max(1.) as u32;
        let map = canvas.map_in(wide).post_scale(shrink, shrink);
        let mut small = Canvas::new(map, side(wide.width()), side(wide.height()))?;
        draw(&mut small, 1.);
        (own.pixmap, Distances::of(&small.pixmap))
    } else {
        let mut whole = layer(canvas, wide)?;
        draw(&mut whole, 1.);
        let own = IntRect::from_xywh(left, top, region.width(), region.height())?;
        (whole.pixmap.clone_rect(own)?, Distances::of(&whole.pixmap))
    };

    let width = pixmap.width() as usize;
    for (at, pixel) in pixmap.pixels_mut().iter_mut().enumerate() {
        if pixel.alpha() == 0 {
            continue;
        }
        let (x, y) = ((at % width) as f32, (at / width) as f32);
        let inside = field.at(
            (x + left as f32 + 0.5) * shrink - 0.5,
            (y + top as f32 + 0.5) * shrink - 0.5,
        ) / shrink;
        if inside >= depth + 1. {
            continue;
        }
        let (x, y) = local(to_local, x + 0.5, y + 0.5);
        let keep = (inside - depth * unevenness(edge, x, y)).clamp(0., 1.);
        if keep < 1. {
            let [r, g, b, a] = [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
                .map(|part| (f32::from(part) * keep).round() as u8);
            *pixel = PremultipliedColorU8::from_rgba(r, g, b, a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
    }
    Some(pixmap)
}

/// In doubles, because a grain far from the layer's corner has to land on the same pixels in every
/// tile.
fn local(to_local: Transform, x: f32, y: f32) -> (f64, f64) {
    let t = to_local;
    let [sx, kx, tx, ky, sy, ty, x, y] = [t.sx, t.kx, t.tx, t.ky, t.sy, t.ty, x, y].map(f64::from);
    (sx * x + kx * y + tx, ky * x + sy * y + ty)
}

fn mix(mut bits: u32) -> u32 {
    bits = (bits ^ (bits >> 16)).wrapping_mul(0x7FEB_352D);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x846C_A68B);
    bits ^ (bits >> 16)
}

/// A number for a cell of an endless grid.
fn hash(seed: u32, x: i64, y: i64) -> u32 {
    let start = mix(seed.wrapping_add(0x9E37_79B9));
    mix(mix(start ^ x as u32).wrapping_add(0x6D2B_79F5) ^ y as u32)
}

/// From 0 up to, but not including, 1.
fn share(bits: u32) -> f32 {
    (bits >> 8) as f32 / 16_777_216.
}

/// Smooth noise from 0 to 1 whose bumps are one unit apart.
fn smooth(seed: u32, x: f64, y: f64) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3. - 2. * t);
    let (u, v) = (ease((x - left) as f32), ease((y - top) as f32));
    let corner = |dx, dy| share(hash(seed, left as i64 + dx, top as i64 + dy));
    let row = |dy| corner(0, dy) * (1. - u) + corner(1, dy) * u;
    row(0) * (1. - v) + row(1) * v
}

/// How much of the depth is gone at a point, from 0 to 1.
fn unevenness(edge: &RoughEdge, x: f64, y: f64) -> f32 {
    let size = f64::from(edge.size);
    let (x, y) = (x / size, y / size);
    let fine = smooth(edge.seed ^ 0x5BD1_E995, x * 3., y * 3.);
    smooth(edge.seed, x, y) * 0.7 + fine * 0.3
}

/// Lays grains over what is painted without changing how much of each pixel is covered.
fn grain(pixmap: &mut Pixmap, noise: &Noise, to_local: Transform, scale: f32) {
    let colors: Vec<[f32; 4]> = noise
        .colors
        .iter()
        .map(|color| {
            let color = style::color(color);
            let alpha = color.alpha() * noise.opacity;
            [color.red(), color.green(), color.blue(), 1.].map(|part| part * alpha)
        })
        .collect();
    if colors.is_empty() {
        return;
    }
    let count = colors.len() as f32;
    let add = |sum: [f32; 4], color: &[f32; 4]| -> [f32; 4] {
        std::array::from_fn(|i| sum[i] + color[i])
    };
    let average = colors
        .iter()
        .fold([0.; 4], add)
        .map(|part| part / count * noise.density);
    let side = noise.size * scale;
    let samples = (2. / side).ceil().clamp(2., 4.) as usize;
    let size = f64::from(noise.size);
    let width = pixmap.width() as usize;
    for (at, pixel) in pixmap.pixels_mut().iter_mut().enumerate() {
        if pixel.alpha() == 0 {
            continue;
        }
        let over = if side < LEAST_GRAIN {
            average
        } else {
            let mut sum = [0.; 4];
            for step in 0..samples * samples {
                let offset = |step: usize| (step as f32 + 0.5) / samples as f32;
                let (x, y) = local(
                    to_local,
                    (at % width) as f32 + offset(step % samples),
                    (at / width) as f32 + offset(step / samples),
                );
                let bits = hash(
                    noise.seed,
                    (x / size).floor() as i64,
                    (y / size).floor() as i64,
                );
                if share(bits) < noise.density {
                    // Another number, or sparse noise would only use the first colors.
                    let pick = (share(mix(bits)) * count) as usize;
                    sum = add(sum, &colors[pick.min(colors.len() - 1)]);
                }
            }
            sum.map(|part| part / (samples * samples) as f32)
        };
        let alpha = pixel.alpha();
        let lay = |below: u8, over_part: f32| {
            let mixed = f32::from(below) * (1. - over[3]) + over_part * f32::from(alpha);
            (mixed.round() as u8).min(alpha)
        };
        *pixel = PremultipliedColorU8::from_rgba(
            lay(pixel.red(), over[0]),
            lay(pixel.green(), over[1]),
            lay(pixel.blue(), over[2]),
            alpha,
        )
        .unwrap_or(*pixel);
    }
}

/// How far each pixel is from the nearest clear one.
struct Distances {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl Distances {
    /// Squared distances along columns, then the lowest of the parabolas they make along rows.
    fn of(pixmap: &Pixmap) -> Self {
        let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
        let far = (width + height) as f32;
        let mut values = vec![far; width * height];
        for (value, pixel) in values.iter_mut().zip(pixmap.pixels()) {
            if pixel.alpha() == 0 {
                *value = 0.;
            }
        }
        for at in width..values.len() {
            values[at] = values[at].min(values[at - width] + 1.);
        }
        for at in (0..values.len() - width).rev() {
            values[at] = values[at].min(values[at + width] + 1.);
        }
        let mut heights = vec![0f64; width];
        let mut lowest = vec![0usize; width];
        let mut starts = vec![0f64; width];
        for row in values.chunks_exact_mut(width) {
            for (height, value) in heights.iter_mut().zip(&*row) {
                *height = f64::from(*value).powi(2);
            }
            let mut last = 0;
            lowest[0] = 0;
            starts[0] = f64::NEG_INFINITY;
            for x in 1..width {
                let meet = |other: usize| {
                    let (a, b) = (x as f64, other as f64);
                    (heights[x] + a * a - heights[other] - b * b) / (2. * (a - b))
                };
                // The first one starts at minus infinity, so this stops there.
                while meet(lowest[last]) <= starts[last] {
                    last -= 1;
                }
                let start = meet(lowest[last]);
                last += 1;
                lowest[last] = x;
                starts[last] = start;
            }
            let mut now = 0;
            for (x, value) in row.iter_mut().enumerate() {
                while now < last && starts[now + 1] < x as f64 {
                    now += 1;
                }
                let across = x as f64 - lowest[now] as f64;
                *value = (across * across + heights[lowest[now]]).sqrt() as f32;
            }
        }
        Self {
            width,
            height,
            values,
        }
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0., (self.width - 1) as f32);
        let y = y.clamp(0., (self.height - 1) as f32);
        let (left, top) = (x as usize, y as usize);
        let (u, v) = (x - left as f32, y - top as f32);
        let value = |x: usize, y: usize| {
            self.values[y.min(self.height - 1) * self.width + x.min(self.width - 1)]
        };
        let row = |y| value(left, y) * (1. - u) + value(left + 1, y) * u;
        row(top) * (1. - v) + row(top + 1) * v
    }
}
