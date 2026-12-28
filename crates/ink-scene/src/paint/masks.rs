//! Draws layers through a mask.

use super::{Canvas, Painter, backdrop_margin, is_frosted, pixels, program, world_to_pixels};
use crate::{
    Item, Scene, geometry,
    masks::{Run, extent, runs},
    style,
    style::Shape,
};
use ink_model::{MaskMode, Point, Rect};
use std::sync::atomic::AtomicUsize;
use tiny_skia::{IntRect, Mask, Pixmap, PremultipliedColorU8, Transform};

impl Painter<'_> {
    /// Like a clip, a mask lets what it covers see the pixels under it, so blending and background
    /// effects reach through.
    pub(super) fn run(&self, canvas: &mut Canvas, run: &Run) {
        let draw = |canvas: &mut Canvas| {
            for child in run.layers {
                self.layer(canvas, *child);
            }
        };
        let Some(mask) = run.mask else {
            return draw(canvas);
        };
        let Some(region) = self.room(canvas, run, mask) else {
            return;
        };
        let size = [region.width(), region.height()];
        let Some(cover) = coverage(self.scene, self.budget, mask, canvas.map_in(region), size)
        else {
            return;
        };
        if cover.data().iter().all(|cover| *cover == 0) {
            return;
        }
        let Some(mut layer) = canvas.copy(region) else {
            return;
        };
        draw(&mut layer);
        canvas.swap(&layer.pixmap, region, &cover, 1.);
    }

    /// The pixels needed to draw masked layers.
    fn room(&self, canvas: &Canvas, run: &Run, mask: (usize, MaskMode)) -> Option<IntRect> {
        let items = &self.scene.items;
        let shown = || run.layers.iter().filter(|at| items[**at].node.visible);
        let whole = shown().map(|at| items[*at].reach);
        let whole = whole.reduce(geometry::union)?;
        let area = geometry::intersect(whole, extent(items, mask)?)?;
        // What a layer picks up from around it has to be the same as without the mask.
        let reads = |item: &&Item| {
            item.node.visible && (is_frosted(&item.node) || self.scene.shaders.samples_canvas(item))
        };
        let margin = shown()
            .flat_map(|at| within(items, *at))
            .filter(reads)
            .map(|item| backdrop_margin(&item.node))
            .reduce(f32::max);
        canvas.region(margin.map_or(area, |margin| geometry::grow(whole, margin)))
    }
}

/// A layer and everything in it, which directly follows it.
pub(crate) fn within(items: &[Item], index: usize) -> impl Iterator<Item = &Item> {
    let inside = items[index + 1..].iter();
    let inside =
        inside.take_while(move |item| item.parent_index.is_some_and(|parent| parent >= index));
    std::iter::once(&items[index]).chain(inside)
}

/// How much of what is over a mask shows at each pixel. It is worked out in sRGB for every canvas,
/// so a gain map or a wide canvas is cut the same way.
fn coverage(
    scene: &Scene,
    budget: &AtomicUsize,
    (index, mode): (usize, MaskMode),
    map: Transform,
    [width, height]: [u32; 2],
) -> Option<Mask> {
    // Clipping a curve before rasterizing it changes its antialiasing at tile seams.
    let bounds = geometry::cover(map, scene.items[index].reach);
    let extra = |distance: f32| distance.ceil().clamp(0., 128.) as u32;
    let left = extra(-bounds.x);
    let top = extra(-bounds.y);
    let right = extra(bounds.x + bounds.width - width as f32);
    let bottom = extra(bounds.y + bounds.height - height as f32);
    let stride = width + left + right;
    let rows = height + top + bottom;
    let map = map.post_translate(left as f32, top as f32);
    let full = raster_mask(scene, budget, (index, mode), map, [stride, rows])?;
    if stride == width && rows == height {
        return Some(full);
    }
    let mut crop = Mask::new(width, height)?;
    let source = full.data().chunks_exact(stride as usize).skip(top as usize);
    for (row, pixels) in crop.data_mut().chunks_exact_mut(width as usize).zip(source) {
        row.copy_from_slice(&pixels[left as usize..(left + width) as usize]);
    }
    Some(crop)
}

fn raster_mask(
    scene: &Scene,
    budget: &AtomicUsize,
    (index, mode): (usize, MaskMode),
    map: Transform,
    [width, height]: [u32; 2],
) -> Option<Mask> {
    let mut mask = Mask::new(width, height)?;
    if mode == MaskMode::Shape {
        trace(scene, budget, index, map, &mut mask);
        return Some(mask);
    }
    let mut canvas = Canvas::new(map, width, height)?;
    Painter::new(scene, budget).layer(&mut canvas, index);
    let pixels = canvas.pixmap.pixels().iter();
    for (cover, pixel) in mask.data_mut().iter_mut().zip(pixels) {
        *cover = match mode {
            MaskMode::Brightness => brightness(*pixel),
            _ => pixel.alpha(),
        };
    }
    Some(mask)
}

/// The luminance SVG masks use, of a pixel over black.
fn brightness(pixel: PremultipliedColorU8) -> u8 {
    let [r, g, b] = [pixel.red(), pixel.green(), pixel.blue()].map(u32::from);
    ((r * 2126 + g * 7152 + b * 722 + 5000) / 10_000) as u8
}

/// Adds the outline of a layer, or of what is in a group.
fn trace(scene: &Scene, budget: &AtomicUsize, index: usize, map: Transform, mask: &mut Mask) {
    let item = &scene.items[index];
    if let Some(shape) = Shape::of(item) {
        if let Some((path, rule)) = style::outline(item, shape) {
            mask.fill_path(&path, rule, true, map.pre_concat(item.world));
        }
        return;
    }
    let size = [mask.width(), mask.height()];
    for run in runs(&scene.items, &item.children) {
        let add = |mask: &mut Mask| {
            for child in run.layers {
                if scene.items[*child].node.visible {
                    trace(scene, budget, *child, map, mask);
                }
            }
        };
        let Some(inner) = run.mask else {
            add(mask);
            continue;
        };
        let (Some(mut part), Some(cut)) = (
            Mask::new(size[0], size[1]),
            raster_mask(scene, budget, inner, map, size),
        ) else {
            continue;
        };
        add(&mut part);
        let parts = part.data().iter().zip(cut.data());
        for (cover, (part, cut)) in mask.data_mut().iter_mut().zip(parts) {
            let more = 255 - times(*part, *cut);
            *cover = 255 - times(255 - *cover, more);
        }
    }
}

fn times(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

/// Whether a mask lets anything through at a world point.
pub(crate) fn mask_shows(scene: &Scene, mask: (usize, MaskMode), point: Point) -> bool {
    let map = Transform::from_translate(0.5 - point.x, 0.5 - point.y);
    let budget = AtomicUsize::new(program::CAPTURE_WORK);
    crate::with_stack(scene.depth, || {
        coverage(scene, &budget, mask, map, [1, 1])
            .is_some_and(|mask| mask.data().iter().any(|cover| *cover > 0))
    })
}

/// A mask as a white picture that is as opaque as what it lets through.
pub(crate) fn mask_picture(
    scene: &Scene,
    mask: (usize, MaskMode),
    area: Rect,
    scale: f32,
) -> Option<Pixmap> {
    let (width, height) = pixels(area, scale, f64::ceil).ok()?;
    let map = world_to_pixels(area, scale);
    let budget = AtomicUsize::new(program::CAPTURE_WORK);
    let cover = crate::with_stack(scene.depth, || {
        coverage(scene, &budget, mask, map, [width, height])
    })?;
    let mut picture = Pixmap::new(width, height)?;
    for (pixel, cover) in picture.pixels_mut().iter_mut().zip(cover.data()) {
        *pixel = PremultipliedColorU8::from_rgba(*cover, *cover, *cover, *cover)?;
    }
    Some(picture)
}
