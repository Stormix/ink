//! Copies of a layer as a paint.
//!
//! Small copies are drawn once, in the smallest piece that repeats, and that picture fills the
//! shape. Large ones are drawn where they show, so they stay sharp at any zoom. Which of the two it
//! is depends on the scale alone, so neighbouring blocks of the canvas always agree.

use super::{Canvas, Medium, Painter, fill::Target};
use crate::{Item, geometry, headroom::flatten, patterns::Tile};
use ink_model::{Paint as Layer, Pattern, Rect};
use std::sync::Arc;
use tiny_skia::{
    BlendMode, FilterQuality, Paint, Pattern as Shader, Pixmap, PixmapRef, SpreadMode, Transform,
};

/// Pixels along the longer side of a repeating piece, beyond which copies are drawn in place.
const LARGEST_PIECE: f32 = 512.;
/// Patterns inside the layers that patterns repeat. Loops are found before drawing, so this only
/// limits how much work a long chain can be.
pub(super) const DEEPEST: usize = 6;
/// How many steps past its own bounds a copy can paint.
const FARTHEST: f32 = 4.;

/// What the picture of a repeating piece depends on besides the layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Print {
    grid: Grid,
    size: [u32; 2],
    medium: Medium,
    level: Option<u8>,
    nested: usize,
}

/// Where the copies of a layer go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    step: [f32; 2],
    /// How far every other row moves.
    shift: f32,
    /// Size of a copy, where 1 is the size of the layer.
    pub scale: f32,
}

impl Grid {
    pub fn new(pattern: &Pattern, tile: &Tile) -> Self {
        let (step, shift) = pattern.steps(tile.width, tile.height);
        Self {
            step,
            shift,
            scale: pattern.scale,
        }
    }

    /// The smallest piece that repeats in straight rows and columns.
    pub fn piece(&self) -> [f32; 2] {
        let rows = if self.shift == 0. { 1. } else { 2. };
        [self.step[0], self.step[1] * rows]
    }

    /// Top left corners of the copies that paint in `area`, from back to front.
    pub fn places(&self, tile: &Tile, area: Rect) -> Vec<[f32; 2]> {
        let reach = tile.reach();
        let [left, top, right, bottom] = [
            reach.x,
            reach.y,
            reach.x + reach.width,
            reach.y + reach.height,
        ]
        .map(|edge| edge * self.scale);
        let [across, down] = self.step;
        let (width, height) = (tile.width * self.scale, tile.height * self.scale);
        let left = left.max(-across * FARTHEST);
        let right = right.min(width + across * FARTHEST);
        let top = top.max(-down * FARTHEST);
        let bottom = bottom.min(height + down * FARTHEST);
        let range = |low: f32, high: f32, step: f32| {
            (low / step).floor() as i64..=(high / step).ceil() as i64
        };
        let mut places = Vec::new();
        for row in range(area.y - bottom, area.y + area.height - top, down) {
            let shift = if row.rem_euclid(2) == 1 {
                self.shift
            } else {
                0.
            };
            let (low, high) = (area.x - right - shift, area.x + area.width - left - shift);
            for column in range(low, high, across) {
                places.push([column as f32 * across + shift, row as f32 * down]);
            }
        }
        places
    }
}

impl Painter<'_> {
    pub(super) fn pattern<'a>(
        &'a self,
        item: &Item,
        layer: &'a Layer,
    ) -> Option<(&'a Pattern, &'a Arc<Tile>)> {
        self.patterns
            .of(item, layer)
            .filter(|_| self.nested < DEEPEST)
    }

    /// Draws copies on a canvas over the space `Grid::places` is in.
    fn copies(&self, tile: &Tile, grid: Grid, map: Transform, pixmap: Pixmap) -> Pixmap {
        let area = Canvas::over(map, pixmap);
        let places = grid.places(tile, area.view);
        let mut pixmap = area.pixmap;
        let painter = Painter {
            medium: match self.medium {
                Medium::Gain => Medium::Color(None),
                medium => medium,
            },
            patterns: self.patterns,
            nested: self.nested + 1,
            ..Painter::new(&tile.scene, self.budget)
        };
        crate::with_stack(tile.scene.depth, || {
            for [x, y] in places {
                let map = map.pre_translate(x, y).pre_scale(grid.scale, grid.scale);
                let mut canvas = Canvas::over(map, pixmap);
                painter.layer(&mut canvas, 0);
                pixmap = canvas.pixmap;
            }
            pixmap
        })
    }

    pub(super) fn draw_pattern(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        (pattern, tile): (&Pattern, &Tile),
        target: Target,
        opacity: f32,
        blend_mode: BlendMode,
    ) {
        let place = canvas.map.pre_concat(item.world);
        let level = self.level(item);
        let grid = Grid::new(pattern, tile);
        let offset = Transform::from_translate(pattern.offset.x, pattern.offset.y);
        let (sx, sy) = place.get_scale();
        let scale = sx.max(sy);
        let mut fill = |pixels: PixmapRef, spread, quality, put| {
            let paint = Paint {
                shader: Shader::new(pixels, spread, quality, opacity, put),
                blend_mode,
                ..Paint::default()
            };
            target.draw(&mut canvas.pixmap, &paint, place);
        };
        let finish = |mut pixels: Pixmap| {
            if let Some(level) = level {
                flatten(&mut pixels, level);
            }
            pixels
        };

        let piece = grid.piece();
        let [width, height] = piece.map(|side| (side * scale).ceil().max(1.));
        if width.max(height) <= LARGEST_PIECE {
            let print = Print {
                grid,
                size: [width as u32, height as u32],
                medium: self.medium,
                level,
                nested: self.nested,
            };
            // Whole pixels, so that the piece meets itself without a seam.
            let map = Transform::from_scale(width / piece[0], height / piece[1]);
            let picture = tile.picture(print, || {
                let pixmap = Pixmap::new(width as u32, height as u32)?;
                Some(finish(self.copies(tile, grid, map, pixmap)))
            });
            if let Some(picture) = picture {
                let put = offset.pre_scale(piece[0] / width, piece[1] / height);
                let (spread, quality) = (SpreadMode::Repeat, FilterQuality::Bilinear);
                fill((*picture).as_ref(), spread, quality, put);
            }
            return;
        }

        let (Some(region), Some(inverse)) = (canvas_region(canvas.view, item), place.invert())
        else {
            return;
        };
        // An upright layer gets the pixels of the canvas itself.
        let upright = geometry::upright(place) && place.sx > 0. && place.sy > 0.;
        let (map, corner, size) = if upright {
            let shown = geometry::cover(canvas.map, region);
            let (left, top) = (shown.x.floor(), shown.y.floor());
            let size = [
                (shown.x + shown.width).ceil() - left,
                (shown.y + shown.height).ceil() - top,
            ];
            let map = place.post_translate(-left, -top);
            let corner = inverse.pre_translate(left, top);
            (map, corner, size)
        } else {
            let shown = geometry::cover(inverse, geometry::cover(canvas.map, region));
            let (left, top) = ((shown.x * scale).floor(), (shown.y * scale).floor());
            let size = [
                ((shown.x + shown.width) * scale).ceil() - left,
                ((shown.y + shown.height) * scale).ceil() - top,
            ];
            let map = Transform::from_row(scale, 0., 0., scale, -left, -top);
            let corner = Transform::from_scale(1. / scale, 1. / scale).pre_translate(left, top);
            (map, corner, size)
        };
        let [width, height] = size.map(|side| side.max(1.) as u32);
        let Some(pixmap) = Pixmap::new(width, height) else {
            return;
        };
        let pixels = finish(self.copies(tile, grid, map.pre_concat(offset), pixmap));
        let quality = if upright {
            FilterQuality::Nearest
        } else {
            FilterQuality::Bilinear
        };
        fill(pixels.as_ref(), SpreadMode::Pad, quality, corner);
    }
}

/// The part of the world a layer paints on a canvas.
fn canvas_region(view: Rect, item: &Item) -> Option<Rect> {
    geometry::intersect(view, item.reach)
}
