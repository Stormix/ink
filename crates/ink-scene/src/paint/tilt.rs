//! Draws a layer that is turned out of the page: flat on a canvas of its own first, with everything
//! in it, and then each pixel through its lens.

use super::{Canvas, Painter, reach};
use crate::{
    Item, geometry,
    tilt::{Lens, NEAREST},
};
use ink_model::{Blend, Rect};
use tiny_skia::{IntRect, Pixmap, PremultipliedColorU8, Transform};

/// Most pixels of a flat picture. A larger one is drawn at half the size, or a quarter.
const MOST_PIXELS: f32 = 24_000_000.;
/// Pixels around the part of the flat picture that shows, for reading between them.
const ROOM: f32 = 2.;
/// Where the closest part of the layer is enlarged by more than this, its picture has twice the
/// detail.
const ENLARGED: f64 = 1.3;
/// Most places read along each side of a pixel.
const MOST_READS: f64 = 16.;

impl Painter<'_> {
    pub(super) fn tilted(&self, canvas: &mut Canvas, index: usize, item: &Item) {
        let Some((region, picture)) = self.projected(canvas, index, item) else {
            return;
        };
        let (opacity, blend) = (item.node.opacity, item.node.appearance.blend);
        canvas.stamp(&picture, region, opacity, blend);
    }

    fn projected(&self, canvas: &Canvas, index: usize, item: &Item) -> Option<(IntRect, Pixmap)> {
        let region = canvas.region(item.reach)?;
        let flat = item.tilted.as_ref()?.flat;
        let lens = item.lens()?;
        let back = lens.invert()?;
        let scale = canvas.map.sx;
        let map = canvas.map_in(region);
        let seen = Rect {
            x: -map.tx / scale,
            y: -map.ty / scale,
            width: region.width() as f32 / scale,
            height: region.height() as f32 / scale,
        };
        let seen = back.cover_back(geometry::grow(seen, ROOM / scale))?;
        let visible = geometry::intersect(flat, seen)?;

        // The same for every part of the layer, so tiles agree.
        let detail = if enlarges(&lens, flat) {
            scale * 2.
        } else {
            scale
        };
        // Keep small curves intact when clipping would change their antialiasing.
        let area = if flat.width.max(flat.height) * detail <= 512. {
            flat
        } else {
            visible
        };
        let (corner, size, detail) = fit(area, detail);
        let pad = reach::padding(&reach::ahead(self.scene, area, detail)) as f32 + ROOM;
        let [left, top] = corner.map(|side| side - pad);
        let [width, height] = size.map(|side| (side + pad * 2.) as u32);
        let place = Transform::from_row(detail, 0., 0., detail, -left, -top);
        let mut page = Canvas::new(place, width, height)?;

        let mut own = item.clone();
        own.tilted = None;
        own.reach = flat;
        own.node.opacity = 1.;
        own.node.appearance.blend = Blend::Normal;
        self.upright(&mut page, index, &own);

        // Invert after widening to f64. Rounding a tile offset at 3× can change the
        // number of sampling points selected for the same pixel in an adjacent tile.
        let onto = Lens::of(map).invert()?;
        let through = Lens::of(place).after(&back).after(&onto);
        let mut picture = Pixmap::new(region.width(), region.height())?;
        project(&page.pixmap, &through, &mut picture);
        Some((region, picture))
    }
}

/// Whether some of a layer comes much closer than the page.
fn enlarges(lens: &Lens, flat: Rect) -> bool {
    let corners = geometry::corners(Transform::identity(), flat);
    let near = corners.map(|corner| lens.raw(corner.x.into(), corner.y.into())[2]);
    near.into_iter().fold(f64::INFINITY, f64::min) < 1. / ENLARGED
}

/// The first whole pixel of an area, its size in pixels, and the detail that leaves room for them.
/// Pixels are counted from the world's origin, so that pictures of two parts have the same ones.
fn fit(area: Rect, mut detail: f32) -> ([f32; 2], [f32; 2], f32) {
    loop {
        let side = |start: f32, length: f32| {
            let first = (start * detail).floor();
            (first, ((start + length) * detail).ceil() - first)
        };
        let (left, width) = side(area.x, area.width);
        let (top, height) = side(area.y, area.height);
        if width * height <= MOST_PIXELS || detail < 1e-3 {
            return ([left, top], [width.max(1.), height.max(1.)], detail);
        }
        detail /= 2.;
    }
}

/// Fills a picture with what each of its pixels sees of another. `through` maps the pixels.
fn project(from: &Pixmap, through: &Lens, picture: &mut Pixmap) {
    let (width, height) = (from.width() as i32, from.height() as i32);
    let source = from.pixels();
    let read = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= width || y >= height {
            return [0.; 4];
        }
        let pixel = source[(y * width + x) as usize];
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()].map(f32::from)
    };
    // Between four pixels, as far as their middles are.
    let blend = |x: f64, y: f64| -> [f32; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        // Projecting near the horizon can put a sample outside even the i32 range.
        if !(-1.0..f64::from(width)).contains(&x) || !(-1.0..f64::from(height)).contains(&y) {
            return [0.; 4];
        }
        let (left, top) = (x.floor(), y.floor());
        let (s, t) = ((x - left) as f32, (y - top) as f32);
        let (left, top) = (left as i32, top as i32);
        let [a, b] = [read(left, top), read(left + 1, top)];
        let [c, d] = [read(left, top + 1), read(left + 1, top + 1)];
        std::array::from_fn(|i| {
            let above = a[i] + (b[i] - a[i]) * s;
            let below = c[i] + (d[i] - c[i]) * s;
            above + (below - above) * t
        })
    };
    let across = picture.width() as usize;
    let [_, _, last] = through.0;
    for (index, pixel) in picture.pixels_mut().iter_mut().enumerate() {
        let x = (index % across) as f64 + 0.5;
        let y = (index / across) as f64 + 0.5;
        let [u, v, near] = through.raw(x, y);
        // This is one over the distance: nothing at the horizon, and large close to the viewer.
        if near <= 0. || near > 1. / NEAREST {
            continue;
        }
        let (u, v) = (u / near, v / near);
        // How far the place that is read moves from one pixel to the next.
        let step = |column: usize| {
            let along = |at: f64, row: [f64; 3]| (row[column] - at * last[column]) / near;
            [along(u, through.0[0]), along(v, through.0[1])]
        };
        let (right, down) = (step(0), step(1));
        let misses = |at: f64, axis: usize, length: i32| {
            let far = (right[axis].abs() + down[axis].abs()) / 2. + 1.;
            !(at >= -far && at <= f64::from(length) + far)
        };
        if misses(u, 0, width) || misses(v, 1, height) {
            continue;
        }
        let reads = |step: [f64; 2]| {
            let length = step[0].hypot(step[1]);
            // Rounding alone doesn't need another one.
            (length - 1e-3).ceil().clamp(1., MOST_READS)
        };
        let counts = [reads(right), reads(down)];
        let mut sum = [0.; 4];
        for row in 0..counts[1] as u32 {
            let b = (f64::from(row) + 0.5) / counts[1] - 0.5;
            for column in 0..counts[0] as u32 {
                let a = (f64::from(column) + 0.5) / counts[0] - 0.5;
                let x = u + right[0] * a + down[0] * b;
                let y = v + right[1] * a + down[1] * b;
                for (sum, value) in sum.iter_mut().zip(blend(x, y)) {
                    *sum += value;
                }
            }
        }
        let count = (counts[0] * counts[1]) as f32;
        let [r, g, b, a] = sum.map(|value| (value / count).round() as u8);
        if a > 0
            && let Some(color) = PremultipliedColorU8::from_rgba(r.min(a), g.min(a), b.min(a), a)
        {
            *pixel = color;
        }
    }
}
