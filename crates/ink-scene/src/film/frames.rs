//! Draws moments, a few at a time.

use super::{FilmError, Guard, clock::Clock, footage::Footage};
use crate::{Scene, export::fill_behind, paint};
use ink_model::Rect;
use std::thread;

const MOST_WORKERS: usize = 6;
/// Pixels that may be drawn at once. Effects need a few copies of theirs.
const MOST_PIXELS: u64 = 48_000_000;

/// How every frame of an export is drawn.
pub(super) struct Stage {
    pub roots: Vec<usize>,
    pub area: Rect,
    pub scale: f32,
    pub size: [u32; 2],
    pub background: Option<[u8; 3]>,
}

impl Stage {
    /// Straight RGBA rows.
    pub fn draw(&self, scene: &Scene) -> Result<Vec<u8>, String> {
        let [width, height] = self.size;
        let mut pixels = paint::render(scene, &self.roots, self.area, self.scale, width, height)?;
        if let Some(color) = self.background {
            fill_behind(&mut pixels, color);
        }
        Ok(pixels.take_demultiplied())
    }
}

/// The moments of a scene in order, with its videos.
pub(super) struct Reel<'a> {
    pub scene: &'a Scene,
    pub footage: &'a mut Footage,
    pub clock: &'a Clock,
    pub guard: &'a Guard,
    /// About how many pixels one frame draws.
    pub pixels: u64,
}

impl Reel<'_> {
    /// Draws every `step`th frame on several threads and takes the results in order. Videos move on
    /// by one picture for each.
    pub fn run<T: Send>(
        &mut self,
        step: u32,
        draw: impl Fn(&Scene) -> Result<T, String> + Sync,
        mut take: impl FnMut(u32, T) -> Result<(), FilmError>,
    ) -> Result<(), FilmError> {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        let room = (MOST_PIXELS / self.pixels.max(1)).max(1) as usize;
        let workers = (cores / 2).clamp(1, MOST_WORKERS).min(room);
        let frames: Vec<u32> = (0..self.clock.frames)
            .step_by(step.max(1) as usize)
            .collect();
        for batch in frames.chunks(workers) {
            self.guard.check()?;
            let mut scenes = Vec::with_capacity(batch.len());
            for frame in batch {
                let mut scene = self.scene.at(self.clock.ms(*frame));
                self.footage.show(&mut scene);
                scenes.push(scene);
            }
            let drawn = thread::scope(|scope| {
                let draw = &draw;
                let threads: Vec<_> = scenes
                    .iter()
                    .map(|scene| scope.spawn(move || draw(scene)))
                    .collect();
                let joined = threads.into_iter().map(|thread| {
                    let stopped = || Err("Ink stopped drawing after an internal error".into());
                    thread.join().unwrap_or_else(|_| stopped())
                });
                joined.collect::<Vec<Result<T, String>>>()
            });
            for (frame, picture) in batch.iter().zip(drawn) {
                take(*frame, picture?)?;
            }
        }
        Ok(())
    }
}
