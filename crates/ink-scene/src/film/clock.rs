//! Which moments an export shows.

use super::{FilmError, FilmOptions};
use crate::Scene;
use ink_model::{Animation, Open, Playback, Repeat};

/// How long shaders and videos play when nothing else has a length.
const ENDLESS_MS: f64 = 5_000.;
/// The longest that loops of different lengths may take to meet again.
const MEETING_MS: f64 = 60_000.;

#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    pub start: f64,
    pub fps: u32,
    pub frames: u32,
}

impl Clock {
    pub fn new(scene: &Scene, options: &FilmOptions) -> Result<Self, FilmError> {
        let failed = |error: &str| FilmError::Failed(error.into());
        let fps = f64::from(options.fps);
        let frames = match options.duration_ms {
            Some(ms) if ms.is_finite() && ms >= 1. => (ms * fps / 1000.).round().max(1.),
            Some(_) => return Err(failed("The length must be at least 1 millisecond")),
            None => {
                let (ms, ends) = length(scene)
                    .ok_or_else(|| failed("Nothing here moves. Add motion or choose a length"))?;
                let left = if ends { ms - options.start_ms } else { ms };
                // Motion that ends gets one more frame, which shows where it came to rest. A loop
                // leaves it out, because the first frame looks the same.
                (left.max(0.) * fps / 1000.).round() + f64::from(u8::from(ends))
            }
        };
        Ok(Self {
            start: options.start_ms,
            fps: options.fps,
            frames: frames.clamp(1., f64::from(u32::MAX)) as u32,
        })
    }

    pub fn ms(&self, frame: u32) -> f64 {
        self.start + f64::from(frame) * 1000. / f64::from(self.fps)
    }

    /// Where a moment is among the frames.
    pub fn frame(&self, ms: f64) -> f64 {
        (ms - self.start) * f64::from(self.fps) / 1000.
    }

    pub fn end(&self) -> f64 {
        self.ms(self.frames)
    }

    /// Up to `most` frames spread over all of them, with the first and the last.
    pub fn some(&self, most: u32) -> impl Iterator<Item = u32> + use<> {
        let (last, steps) = (self.frames - 1, most.min(self.frames).max(2) - 1);
        let at = move |step: u32| (u64::from(last) * u64::from(step) / u64::from(steps)) as u32;
        let count = if last == 0 { 1 } else { steps + 1 };
        (0..count).map(at)
    }
}

pub(super) fn animations(scene: &Scene) -> impl Iterator<Item = &Animation> {
    let items = scene.items.iter().filter(|item| item.visible);
    items.flat_map(|item| item.node.design.motion.values().filter_map(Open::known))
}

/// Whether a shader or video plays, which has no length of its own here.
fn plays(scene: &Scene) -> bool {
    !scene.videos.is_empty() || {
        let mut items = scene.items.iter().filter(|item| item.visible);
        items.any(|item| scene.shaders.moves(item))
    }
}

pub(super) fn moves(scene: &Scene) -> bool {
    plays(scene) || animations(scene).next().is_some()
}

/// How long everything takes, and whether it then rests.
pub(super) fn length(scene: &Scene) -> Option<(f64, bool)> {
    let mut end: f64 = 0.;
    let mut loops = Vec::new();
    for animation in animations(scene) {
        let ms = f64::from(animation.ms);
        match animation.repeat {
            Repeat::Times(times) => {
                end = end.max(f64::from(animation.delay_ms) + ms * f64::from(times));
            }
            Repeat::Endless(_) if animation.direction == Playback::Alternate => loops.push(ms * 2.),
            Repeat::Endless(_) => loops.push(ms),
        }
    }
    if !loops.is_empty() {
        let round = meet(&loops);
        return Some((round * (end / round).ceil().max(1.), false));
    }
    if plays(scene) {
        return Some((end.max(ENDLESS_MS), false));
    }
    (end > 0.).then_some((end, true))
}

/// When loops that began together are all back at their start, or the longest if that takes too long.
fn meet(loops: &[f64]) -> f64 {
    let longest = loops.iter().copied().fold(1., f64::max);
    let mut all = 1u64;
    for round in loops {
        let whole = round.round().max(1.);
        if (whole - round).abs() > 0.01 {
            return longest;
        }
        let whole = whole as u64;
        all = all / divisor(all, whole) * whole;
        if all as f64 > MEETING_MS.max(longest) {
            return longest;
        }
    }
    all as f64
}

fn divisor(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { divisor(b, a % b) }
}
