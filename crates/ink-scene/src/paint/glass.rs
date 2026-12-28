//! Effects that change what is behind a layer: backdrop blur and glass.

use super::{Canvas, effect, softness};
use crate::{Item, geometry, style, style::Shape};
use ink_model::{EffectKind, Glass, Node, Rect};
use tiny_skia::{FillRule, IntRect, Mask, Path, Pixmap, PremultipliedColorU8, Transform};

fn is_behind(effect: &EffectKind) -> bool {
    matches!(effect, EffectKind::BackdropBlur(_) | EffectKind::Glass(_))
}

pub fn is_frosted(node: &Node) -> bool {
    node.appearance
        .effects
        .iter()
        .any(|effect| effect.visible && is_behind(&effect.kind))
}

/// How much further than green the edge bends blue, and how much less it bends red, at a full split.
const SPLIT: f32 = 0.5;

/// Pixels a layer's backdrop effects pick up from around it.
pub(super) fn margin(effects: &[EffectKind], scale: f32) -> f32 {
    let sigmas = effects.iter().map(|effect| match effect {
        EffectKind::BackdropBlur(blur) => blur.widest() / 2.,
        EffectKind::Glass(glass) => glass.frost / 2.,
        _ => 0.,
    });
    let bends = effects.iter().map(|effect| match effect {
        EffectKind::Glass(glass) if glass.color_split > 0. => {
            glass.depth * glass.refraction * (1. + glass.color_split * SPLIT)
        }
        _ => 0.,
    });
    ((sigmas.sum::<f32>() * 3. + bends.sum::<f32>()) * scale).ceil()
}

/// How far around a layer its backdrop effects reach, in the world.
pub fn backdrop_margin(node: &Node) -> f32 {
    margin(&node.effects(), 1.)
}

/// What a layer's effects turn its backdrop into: new pixels, where they go, and the layer's shape.
pub fn behind(
    canvas: &Canvas,
    item: &Item,
    effects: &[EffectKind],
) -> Option<(Pixmap, IntRect, Mask)> {
    if !effects.iter().any(is_behind) {
        return None;
    }
    let (path, rule, world) = footprint(item)?;
    let region = canvas.region(world)?;
    let scale = canvas.map.sx;
    let reach = margin(effects, scale) as i32;
    let source = IntRect::from_ltrb(
        (region.x() - reach).max(0),
        (region.y() - reach).max(0),
        region
            .right()
            .saturating_add(reach)
            .min(canvas.pixmap.width() as i32),
        region
            .bottom()
            .saturating_add(reach)
            .min(canvas.pixmap.height() as i32),
    )?;
    let mut pixels = canvas.pixmap.clone_rect(source)?;
    let place = canvas.map.pre_concat(item.world);
    for effect in effects {
        match effect {
            EffectKind::BackdropBlur(blur) => {
                let map = canvas.map_in(source);
                softness::apply(&mut pixels, blur, item, map, true);
            }
            EffectKind::Glass(glass) => {
                effect::soften(&mut pixels, glass.frost / 2. * scale, true);
                let field = Field::new(&path, rule, place, region, glass.depth * scale);
                bend(&mut pixels, source, region, glass, scale, field.as_ref());
            }
            _ => {}
        }
    }
    let inner = IntRect::from_xywh(
        region.x() - source.x(),
        region.y() - source.y(),
        region.width(),
        region.height(),
    )?;
    let mut mask = Mask::new(region.width(), region.height())?;
    let at = place.post_translate(-region.x() as f32, -region.y() as f32);
    mask.fill_path(&path, rule, true, at);
    Some((pixels.clone_rect(inner)?, region, mask))
}

/// Refracts, tints and lights the pixels of `region` inside `source`.
fn bend(
    pixels: &mut Pixmap,
    source: IntRect,
    region: IntRect,
    glass: &Glass,
    scale: f32,
    field: Option<&Field>,
) {
    let before = pixels.clone();
    let tint = style::color(&glass.tint).premultiply();
    let clear = 1. - tint.alpha();
    let tint = [tint.red(), tint.green(), tint.blue(), tint.alpha()].map(|c| c * 255.);
    // A slab narrower than its two curved edges is curved all the way.
    let depth = (glass.depth * scale).min(field.map_or(0., |field| field.deepest));
    let rim = (depth * 0.15).max(1.5 * scale.max(1.));
    let rim = rim + (depth - rim).max(0.) * glass.light_spread;
    let (sin, cos) = glass.angle.to_radians().sin_cos();
    let width = pixels.width() as usize;
    let (left, top) = (region.x() - source.x(), region.y() - source.y());
    let after = pixels.pixels_mut();
    for y in 0..region.height() as i32 {
        for x in 0..region.width() as i32 {
            let (px, py) = ((left + x) as f32, (top + y) as f32);
            let edge = field.map(|field| field.at(x as f32 + 0.5, y as f32 + 0.5));
            let behind = match edge {
                Some((distance, inward)) if distance < depth => {
                    // The curve is steepest at the edge and flat where the slab begins.
                    let slope = 1. - distance / depth;
                    let push = slope * slope * depth * glass.refraction;
                    let bent = |push: f32| {
                        sample(&before, px + inward[0] * push, py + inward[1] * push)
                    };
                    let green = bent(push);
                    if glass.color_split > 0. {
                        let apart = push * glass.color_split * SPLIT;
                        let (red, blue) = (bent(push - apart), bent(push + apart));
                        // The clearest of the three would cut off the others.
                        let alpha = red[3].max(green[3]).max(blue[3]);
                        [red[0], green[1], blue[2], alpha]
                    } else {
                        green
                    }
                }
                _ => sample(&before, px, py),
            };
            let mut color: [f32; 4] = std::array::from_fn(|i| tint[i] + behind[i] * clear);
            if let Some((distance, inward)) = edge
                && distance < rim
            {
                let facing = -(inward[0] * cos + inward[1] * sin);
                // The far side catches some of the light that went through.
                let lit = facing * facing * if facing > 0. { 1. } else { 0.45 };
                let fade = 1. - distance / rim;
                let light = glass.light * lit * fade * fade;
                color = color.map(|value| value + (255. - value) * light);
            }
            let [r, g, b, a] = color.map(|value| value.round().clamp(0., 255.) as u8);
            let index = (top + y) as usize * width + (left + x) as usize;
            after[index] = PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
    }
}

/// Reads between pixels, repeating the edge outside.
pub(super) fn sample(pixmap: &Pixmap, x: f32, y: f32) -> [f32; 4] {
    let (right, bottom) = (pixmap.width() as f32 - 1., pixmap.height() as f32 - 1.);
    let (x, y) = (x.clamp(0., right), y.clamp(0., bottom));
    let (left, top) = (x.floor(), y.floor());
    let (s, t) = (x - left, y - top);
    let stride = pixmap.width() as usize;
    let at = |x: f32, y: f32| y.min(bottom) as usize * stride + x.min(right) as usize;
    let mut out = [0.; 4];
    let corners = [
        (at(left, top), (1. - s) * (1. - t)),
        (at(left + 1., top), s * (1. - t)),
        (at(left, top + 1.), (1. - s) * t),
        (at(left + 1., top + 1.), s * t),
    ];
    for (index, weight) in corners {
        if weight > 0. {
            let pixel = &pixmap.data()[index * 4..index * 4 + 4];
            for (out, value) in out.iter_mut().zip(pixel) {
                *out += f32::from(*value) * weight;
            }
        }
    }
    out
}

/// How deep pixels are inside a shape, up to a limit, and which way is further in.
pub(super) struct Field {
    depth: Vec<f32>,
    pub(super) deepest: f32,
    width: usize,
    height: usize,
    /// Pixels per cell, and how far the field starts before the region.
    cell: f32,
    margin: f32,
}

impl Field {
    /// Covers `region` and enough around it to find edges just out of view.
    pub(super) fn new(
        path: &Path,
        rule: FillRule,
        place: Transform,
        region: IntRect,
        depth: f32,
    ) -> Option<Self> {
        if depth <= 0. {
            return None;
        }
        // A wide curve is smooth, so it needs fewer cells.
        let cell = (depth / 16.).floor().clamp(1., 16.);
        let margin = ((depth.min(2048.) / cell).ceil() + 2.) * cell;
        let side = |length: u32| ((length as f32 + margin * 2.) / cell).ceil() as u32;
        let (width, height) = (side(region.width()), side(region.height()));
        let mut mask = Mask::new(width, height)?;
        let map = place
            .post_translate(margin - region.x() as f32, margin - region.y() as f32)
            .post_scale(1. / cell, 1. / cell);
        mask.fill_path(path, rule, true, map);
        let (width, height) = (width as usize, height as usize);
        let mut depth: Vec<f32> = mask
            .data()
            .iter()
            .map(|cover| if *cover < 128 { 0. } else { FAR })
            .collect();
        distances(&mut depth, width, height);
        for value in &mut depth {
            *value = (value.sqrt() - 0.5).max(0.) * cell;
        }
        // Whole cells make a stepped outline, which would show as ripples in the refraction.
        for _ in 0..2 {
            depth = averaged(&depth, width, height);
        }
        Some(Self {
            deepest: depth.iter().copied().fold(0., f32::max),
            depth,
            width,
            height,
            cell,
            margin,
        })
    }

    pub(super) fn at(&self, x: f32, y: f32) -> (f32, [f32; 2]) {
        let (x, y) = (
            (x + self.margin) / self.cell - 0.5,
            (y + self.margin) / self.cell - 0.5,
        );
        let depth = self.read(x, y);
        let across = self.read(x + 1., y) - self.read(x - 1., y);
        let down = self.read(x, y + 1.) - self.read(x, y - 1.);
        let length = across.hypot(down);
        let inward = if length > 1e-4 {
            [across / length, down / length]
        } else {
            [0., 0.]
        };
        (depth, inward)
    }

    fn read(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0., self.width as f32 - 1.001);
        let y = y.clamp(0., self.height as f32 - 1.001);
        let (column, row) = (x as usize, y as usize);
        let (s, t) = (x - column as f32, y - row as f32);
        let at = |x: usize, y: usize| self.depth[y * self.width + x];
        let top = at(column, row) * (1. - s) + at(column + 1, row) * s;
        let bottom = at(column, row + 1) * (1. - s) + at(column + 1, row + 1) * s;
        top * (1. - t) + bottom * t
    }
}

fn averaged(from: &[f32], width: usize, height: usize) -> Vec<f32> {
    let mut out = from.to_vec();
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            let mut sum = 0.;
            for row in [y - 1, y, y + 1] {
                let start = row * width + x - 1;
                sum += from[start..start + 3].iter().sum::<f32>();
            }
            out[y * width + x] = sum / 9.;
        }
    }
    out
}

/// Larger than any squared distance on a canvas.
const FAR: f32 = 1e12;

/// Turns zeros and `FAR` into the squared distance to the nearest zero, one axis at a time.
fn distances(cells: &mut [f32], width: usize, height: usize) {
    let longest = width.max(height);
    let mut line = vec![0.; longest];
    let mut hull = Hull {
        from: vec![0; longest],
        until: vec![0.; longest + 1],
    };
    for x in 0..width {
        for y in 0..height {
            line[y] = cells[y * width + x];
        }
        hull.solve(&line[..height], |y, value| cells[y * width + x] = value);
    }
    for row in cells.chunks_exact_mut(width) {
        line[..width].copy_from_slice(row);
        hull.solve(&line[..width], |x, value| row[x] = value);
    }
}

/// The lowest of a row of parabolas, each rising from one cell's value.
struct Hull {
    from: Vec<usize>,
    until: Vec<f32>,
}

impl Hull {
    fn solve(&mut self, line: &[f32], mut write: impl FnMut(usize, f32)) {
        let height = |q: usize| f64::from(line[q]) + (q * q) as f64;
        let mut last = 0;
        self.from[0] = 0;
        self.until[0] = f32::NEG_INFINITY;
        self.until[1] = f32::INFINITY;
        for q in 1..line.len() {
            loop {
                let p = self.from[last];
                let meet = ((height(q) - height(p)) / (2 * (q - p)) as f64) as f32;
                // The first parabola starts at minus infinity, so this always ends.
                if meet <= self.until[last] {
                    last -= 1;
                    continue;
                }
                last += 1;
                self.from[last] = q;
                self.until[last] = meet;
                self.until[last + 1] = f32::INFINITY;
                break;
            }
        }
        let mut current = 0;
        for q in 0..line.len() {
            while self.until[current + 1] < q as f32 {
                current += 1;
            }
            let p = self.from[current];
            let away = q.abs_diff(p) as f32;
            write(q, line[p] + away * away);
        }
    }
}

/// A layer's shape, and the world rectangle it covers before strokes and effects.
pub(super) fn footprint(item: &Item) -> Option<(Path, FillRule, Rect)> {
    let (path, rule) = style::outline(item, Shape::of(item)?)?;
    let world = geometry::cover(item.world, geometry::from_path(&path));
    Some((path.into_owned(), rule, world))
}
