//! What a shader costs: an estimate from its instructions, and the time its draws really took.

use super::{Program, compile};
use crate::Scene;
use ink_model::{Shader, ShaderDetail};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tiny_skia::IntRect;

/// Pixels along each side of the tiles the editor draws its canvas in.
pub const TILE_SIDE: u32 = 256;
/// Shared by the complete render, including shadow passes. A large layer uses fewer samples.
pub(crate) const TILE_WORK: usize = 32_000_000;

/// Time and samples of every draw of a program.
#[derive(Debug, Default)]
pub(super) struct Meter {
    nanos: AtomicU64,
    samples: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderLevel {
    Low,
    Medium,
    /// More than a canvas tile has room for, so Ink draws fewer pixels by itself.
    High,
}

impl ShaderLevel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Worked out from the compiled program alone. The same on every computer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderEstimate {
    pub level: ShaderLevel,
    /// Units for each result the program works out, where a sine is about 15.
    pub work_per_sample: usize,
    /// The same, shared among the pixels that use one result at the chosen detail.
    pub work_per_pixel: f32,
    /// Pixels along each side that share one result on the canvas at 100%. It includes what Ink
    /// leaves out by itself.
    pub canvas_step: u32,
}

/// Taken from real draws on this computer since the program was compiled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderTiming {
    pub samples: u64,
    pub nanos_per_sample: f64,
    /// Processor time to draw the whole layer once on the canvas at 100%. Threads share it.
    pub layer_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderCost {
    pub estimate: ShaderEstimate,
    /// `None` until something has drawn the shader.
    pub measured: Option<ShaderTiming>,
}

/// Where a program is run: at the middle of each cell of `step` pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Grid {
    pub left: i32,
    pub top: i32,
    pub step: u32,
    pub width: u32,
    pub height: u32,
}

impl Grid {
    /// `None` when it reaches past what a picture can have.
    pub fn area(self) -> Option<IntRect> {
        let side = |cells: u32| cells.checked_mul(self.step);
        IntRect::from_xywh(self.left, self.top, side(self.width)?, side(self.height)?)
    }

    fn work(self, program: &Program) -> usize {
        (self.width as usize * self.height as usize)
            .saturating_mul(program.work())
            .saturating_add(program.setup())
    }
}

/// The cells whose middles lie around every pixel from `start` on. They belong to the page rather
/// than to the region, so regions that touch blend between the same results.
fn cells(start: i32, length: u32, origin: i32, step: u32) -> (i32, u32) {
    let (start, step) = (i64::from(start) - i64::from(origin), i64::from(step));
    let before = |pixel: i64| (2 * pixel + 1 - step).div_euclid(2 * step);
    let first = before(start);
    let last = before(start + i64::from(length) - 1) + 1;
    let left = i64::from(origin) + first * step;
    (left as i32, (last - first + 1) as u32)
}

/// The finest grid that stays within `limit`, and its work. `origin` is where the page starts.
pub(crate) fn grid(
    program: &Program,
    detail: ShaderDetail,
    region: IntRect,
    origin: [i32; 2],
    limit: usize,
) -> Option<(Grid, usize)> {
    if limit < program.setup() + program.work() {
        return None;
    }
    let mut step = 1u32;
    loop {
        let full = Grid {
            left: region.x(),
            top: region.y(),
            step,
            width: region.width().div_ceil(step),
            height: region.height().div_ceil(step),
        };
        let work = full.work(program);
        if work <= limit {
            if detail == ShaderDetail::Full {
                return Some((full, work));
            }
            // Lighter than what fits, or it would save nothing where Ink already leaves pixels out.
            let step = step.checked_mul(detail.step())?;
            let (left, width) = cells(region.x(), region.width(), origin[0], step);
            let (top, height) = cells(region.y(), region.height(), origin[1], step);
            let light = Grid {
                left,
                top,
                step,
                width,
                height,
            };
            let work = light.work(program);
            if work <= limit {
                return Some((light, work));
            }
        }
        step = step.checked_mul(2)?;
    }
}

impl Program {
    /// Work for each result in the units that limits are counted in, however it is drawn.
    pub(crate) fn work(&self) -> usize {
        self.batch_cost()
            .map_or_else(|| self.cost(), |units| units.div_ceil(4))
            + 4
    }

    pub(crate) fn record(&self, took: Duration, samples: usize) {
        let nanos = took.as_nanos().min(u128::from(u64::MAX)) as u64;
        self.meter.nanos.fetch_add(nanos, Ordering::Relaxed);
        self.meter
            .samples
            .fetch_add(samples as u64, Ordering::Relaxed);
    }

    /// The cost on a layer of this size, in document units.
    pub fn cost_on(&self, detail: ShaderDetail, [width, height]: [f32; 2]) -> ShaderCost {
        let shared = detail.step() * detail.step();
        let work_per_pixel = self.work() as f32 / shared as f32;
        let most = TILE_WORK as f32 / 2. / (TILE_SIDE * TILE_SIDE) as f32;
        let level = if work_per_pixel > most {
            ShaderLevel::High
        } else if work_per_pixel > most / 4. {
            ShaderLevel::Medium
        } else {
            ShaderLevel::Low
        };
        let tile = [width, height].map(|side| (side.ceil() as u32).clamp(1, TILE_SIDE));
        let canvas_step = IntRect::from_xywh(0, 0, tile[0], tile[1])
            .and_then(|tile| grid(self, detail, tile, [0; 2], TILE_WORK / 2))
            .map_or(detail.step(), |(grid, _)| grid.step);
        let samples = self.meter.samples.load(Ordering::Relaxed);
        let nanos = self.meter.nanos.load(Ordering::Relaxed);
        let measured = (samples > 0).then(|| {
            let nanos_per_sample = nanos as f64 / samples as f64;
            let shared = f64::from(canvas_step) * f64::from(canvas_step);
            let pixels = f64::from(width.max(0.)) * f64::from(height.max(0.));
            ShaderTiming {
                samples,
                nanos_per_sample,
                layer_ms: nanos_per_sample * pixels / shared / 1e6,
            }
        });
        ShaderCost {
            estimate: ShaderEstimate {
                level,
                work_per_sample: self.work(),
                work_per_pixel,
                canvas_step,
            },
            measured,
        }
    }
}

impl Scene {
    /// What a shader costs on a layer that has it. `None` when Ink can't run the shader.
    pub fn shader_cost(&self, id: &str, shader: &Shader) -> Option<ShaderCost> {
        let item = self.get(id)?;
        let size = [item.local.width, item.local.height];
        // A hidden one has no program in the scene, and nothing has drawn it.
        match self.shaders.get(item, shader) {
            Some(program) => Some(program.cost_on(shader.detail, size)),
            None => Some(compile(shader)?.cost_on(shader.detail, size)),
        }
    }
}
