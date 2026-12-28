//! How far shaders read from the pixel they draw. A picture drawn in tiles needs that many pixels
//! around each tile, or the tiles would not meet.

use super::{Canvas, Painter, glass, program::Programs};
use crate::{
    Item, Scene, geometry,
    shader::{self, Frame, Program, TEXTURES, TILE_WORK},
};
use ink_model::{Rect, Shader, ShaderDetail};
use std::cell::Cell;
use tiny_skia::IntRect;

/// Most pixels drawn past each edge of the view for backdrops, and again for layers that shaders
/// read, however deep they are.
const MOST: f32 = 512.;
/// Pixels to try a program on, for each of the three kinds of input it can get.
const TRIES: usize = 64;

/// Pixels the shaders of a layer read around the part of it that shows.
#[derive(Default)]
pub(super) struct Reach {
    /// From the layer itself or from what is behind it, for all of its shaders in turn.
    pub around: f32,
    /// From only what is behind it.
    pub behind: f32,
    /// How much of `around` no later step needs, once each program has run.
    pub spent: Vec<f32>,
}

/// The part of a canvas that has to come out right.
#[derive(Clone)]
pub(super) struct Shown {
    pub area: Rect,
    /// Pixels of `area` that are only there for the backdrops of layers still to come.
    pub spare: f32,
    /// `Reach::spent` of the layer the canvas is for.
    pub spent: Vec<f32>,
}

impl Programs {
    pub(super) fn samples_backdrop(&self, item: &Item) -> bool {
        self.on(item).any(|(_, program)| program.uses_sampler(1))
    }

    /// What the shaders of a layer need to draw the part of it in `area`.
    pub(super) fn reach(&self, scene: &Scene, item: &Item, area: Rect, scale: f32) -> Reach {
        let mut reach = Reach::default();
        // Shaders read inside their own layer, so there is nothing more to draw around all of it.
        if !self.samples_canvas(item) || geometry::covers(area, item.reach) {
            return reach;
        }
        let programs: Vec<_> = self.on(item).collect();
        let mut content = 0f32;
        let mut after = vec![0.; programs.len()];
        for ((shader, program), after) in programs.iter().zip(&mut after).rev() {
            *after = content;
            if !(program.uses_sampler(0) || program.uses_sampler(1)) {
                continue;
            }
            let area = geometry::grow(area, content / scale);
            let spread = spread(program, shader.detail, item, area, scale);
            let [own, behind] = farthest(program, scene, item, area, scale).map(|far| far + spread);
            if program.uses_sampler(1) {
                reach.behind = reach.behind.max(content + behind).min(MOST);
            }
            content = (content + own).min(MOST);
        }
        reach.around = content.max(reach.behind);
        reach.spent = after.iter().map(|after| reach.around - after).collect();
        reach
    }
}

/// Pixels past an area where a lighter shader still works out results, to blend up to its edge.
fn spread(program: &Program, detail: ShaderDetail, item: &Item, area: Rect, scale: f32) -> f32 {
    if detail == ShaderDetail::Full {
        return 0.;
    }
    // A canvas can have a few more pixels than the area, which could make its cells larger.
    let side = |length: f32| (length * scale).ceil().max(1.) as u32 + 4;
    let step = geometry::intersect(area, item.reach)
        .and_then(|part| IntRect::from_xywh(0, 0, side(part.width), side(part.height)))
        .and_then(|part| shader::grid(program, detail, part, [0; 2], TILE_WORK / 2))
        .map_or(detail.step(), |(grid, _)| grid.step);
    // Up to a whole cell away, and one more pixel to read between two.
    step as f32 + 1.
}

/// The most pixels between where a program draws and where it reads the layer and the backdrop.
/// Programs can work positions out in any way, so this runs one on a few pixels to see.
fn farthest(program: &Program, scene: &Scene, item: &Item, area: Rect, scale: f32) -> [f32; 2] {
    let (w, h) = (item.local.width, item.local.height);
    let whole = Rect {
        x: 0.,
        y: 0.,
        width: w,
        height: h,
    };
    let part = item
        .world
        .invert()
        .and_then(|inverse| geometry::intersect(geometry::cover(inverse, area), whole));
    let Some(part) = part.filter(|_| w > 0. && h > 0.) else {
        return [0.; 2];
    };
    let pointer = scene.pointer.map_or([0.; 2], |point| {
        let point = item.to_local(point);
        [point.x, h - point.y]
    });
    let mut run = program.start(Frame {
        size: [w, h],
        pointer,
        time: scene.seconds,
        textures: [[w, h]; TEXTURES],
    });
    let far = [Cell::new(0f32), Cell::new(0f32)];
    let deepest = w.min(h) / 2.;
    for index in 0..TRIES * 3 {
        let kind = index % 3;
        // Steps by these fractions spread points evenly without lining up with a pattern.
        let spread = |step: f32| (0.5 + index as f32 * step).fract();
        let x = part.x + spread(0.754_877_7) * part.width;
        let y = part.y + spread(0.569_840_3) * part.height;
        let read = |slot: u8, [u, v]: [f32; 2]| {
            if let Some(far) = far.get(usize::from(slot)) {
                let (dx, dy) = (u.clamp(0., 1.) * w - x, (1. - v.clamp(0., 1.)) * h - y);
                let t = item.world;
                let away = (t.sx * dx + t.kx * dy).hypot(t.ky * dx + t.sy * dy) * scale;
                far.set(far.get().max(away));
            }
            // Offsets can depend on what is read, so try clear, white and mixed pixels.
            let mixed = |by: f32| (u * by + v * (by + 31.)).rem_euclid(1.);
            match (slot, kind) {
                (6, _) => {
                    let (sin, cos) = (mixed(97.) * std::f32::consts::TAU).sin_cos();
                    [mixed(53.) * deepest, cos, sin, 1.]
                }
                (_, 0) => [0.; 4],
                (_, 1) => [1.; 4],
                _ => [mixed(97.), mixed(193.), mixed(389.), 1.],
            }
        };
        let edge = [deepest, deepest / 4., 0.][kind];
        run.pixel([x, h - y], edge, &read);
    }
    far.map(|far| match far.get() {
        // Rounding alone.
        away if away < 0.5 => 0.,
        // Some room for pixels that read further than the ones tried, and to read between pixels.
        away => (away * 1.25 + 2.).ceil().min(MOST),
    })
}

/// Layers in an area that show what is behind them, in paint order, and the pixels around the area
/// each needs for that.
pub(super) fn ahead(scene: &Scene, area: Rect, scale: f32) -> Vec<(usize, f32)> {
    let mut found = Vec::new();
    for (index, item) in scene.items.iter().enumerate() {
        if !item.visible || geometry::intersect(item.reach, area).is_none() {
            continue;
        }
        let mut far = 0.;
        if glass::is_frosted(&item.node) {
            far += glass::margin(&item.node.effects(), scale);
        }
        if scene.shaders.samples_backdrop(item) {
            far += scene.shaders.reach(scene, item, area, scale).behind;
        }
        // Keep the same outline on both sides of a tile seam. Clipping a curve
        // before rasterization can change coverage even away from the seam.
        let stroke = &item.node.appearance.stroke;
        let outlined = stroke.width_profile.is_some()
            || stroke.brush.is_some()
            || stroke.wiggle.is_some()
            || stroke.start_arrow.is_some()
            || stroke.end_arrow.is_some();
        if (outlined || item.tilted.is_some())
            && !item.is_tilted()
            && !geometry::covers(area, item.reach)
        {
            let bounds = item.reach;
            let outside = (area.x - bounds.x)
                .max(area.y - bounds.y)
                .max(bounds.x + bounds.width - area.x - area.width)
                .max(bounds.y + bounds.height - area.y - area.height);
            far = far.max((outside * scale).ceil().min(128.));
        }
        if far > 0. {
            found.push((index, far.min(MOST)));
        }
    }
    found
}

/// Pixels to draw around an area for the layers `ahead` found.
pub(super) fn padding(ahead: &[(usize, f32)]) -> u32 {
    ahead.iter().map(|(_, far)| *far).fold(0., f32::max) as u32
}

impl Painter<'_> {
    /// What has to come out right of a layer on this canvas. `None` when that is nothing.
    pub(super) fn shown(&self, canvas: &Canvas, index: usize) -> Option<Shown> {
        let Some(shown) = &canvas.shown else {
            return Some(Shown {
                area: canvas.view,
                spare: 0.,
                spent: vec![],
            });
        };
        let later = self.ahead.iter().filter(|(at, _)| *at > index);
        let spare = later
            .map(|(_, far)| *far)
            .fold(0., f32::max)
            .min(shown.spare);
        let area = geometry::grow(shown.area, (spare - shown.spare) / canvas.map.sx);
        Some(Shown {
            // A clip or a mask can leave less of the canvas.
            area: geometry::intersect(area, canvas.view)?,
            spare,
            spent: vec![],
        })
    }

    /// The pixels a shader has to fill, leaving out those only earlier shaders were needed for.
    pub(super) fn shaded(&self, canvas: &Canvas, item: &Item, shader: &Shader) -> Option<IntRect> {
        let spent = canvas.shown.as_ref().and_then(|shown| {
            // Only these layers have a canvas of their own that `spent` is about.
            let at = self
                .scene
                .shaders
                .samples_canvas(item)
                .then(|| self.scene.shaders.position(item, shader))??;
            Some((shown.area, *shown.spent.get(at)?))
        });
        let Some((area, spent)) = spent else {
            return canvas.region(item.reach);
        };
        let area = geometry::grow(area, -spent / canvas.map.sx);
        canvas.region(geometry::intersect(item.reach, area)?)
    }
}

/// How much further a canvas can grow past the view.
pub(super) fn room(canvas: &Canvas) -> f32 {
    (MOST - canvas.grown).max(0.)
}
