//! Threads that draw tiles, most urgent first.

use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::Instant,
};

use ink_model::{ColorSpace, Rect};
use ink_scene::Scene;
use rune::{ColorGamut, Pixels};

use super::{
    Key,
    tiles::{Picture, TEXTURE, corner},
};
use crate::link::Link;

const PIXEL: usize = 4;

/// Changes to draw over a picture. `None` is an empty one.
pub struct Patch {
    pub onto: Option<Picture>,
    /// Left, top, right and bottom, in the picture's pixels.
    pub part: [u32; 4],
}

pub enum Work {
    Tile {
        key: Key,
        scale: f32,
        patch: Option<Patch>,
    },
    /// Finds what changed since an older scene.
    Compare(Arc<Scene>),
}

pub struct Job {
    pub scene: Arc<Scene>,
    pub step: u64,
    pub work: Work,
}

impl Job {
    pub fn is_for(&self, wanted: Key) -> bool {
        matches!(&self.work, Work::Tile { key, .. } if *key == wanted)
    }
}

pub enum Outcome {
    /// `None` when all of it changed.
    Damage(Option<Vec<Rect>>),
    Tile(Key, Result<Option<Picture>, String>),
}

pub struct Drawn {
    pub step: u64,
    pub outcome: Outcome,
}

#[derive(Default)]
struct Queue {
    urgent: Option<Job>,
    /// The next one is last.
    jobs: Vec<Job>,
    running: Vec<(Key, u64)>,
    done: Vec<Drawn>,
    waste: Vec<Box<dyn Send>>,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    waiting: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Pool {
    shared: Arc<Shared>,
    link: Arc<Link>,
    started: bool,
}

impl Pool {
    pub fn new(link: Arc<Link>) -> Self {
        Self {
            shared: Arc::default(),
            link,
            started: false,
        }
    }

    /// Threads only start for a tab that is shown.
    fn start(&mut self) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        // Drawing keeps a core busy, and the second thread of one adds little.
        let cores = thread::available_parallelism().map_or(2, |count| count.get() / 2);
        for index in 0..cores.saturating_sub(1).clamp(1, 8) {
            let (shared, link) = (self.shared.clone(), self.link.clone());
            thread::Builder::new()
                .name(format!("ink canvas {index}"))
                .spawn(move || work(&shared, &link))
                .expect("the canvas threads start");
        }
    }

    pub fn compare(&mut self, old: Arc<Scene>, scene: Arc<Scene>, step: u64) {
        self.start();
        self.shared.lock().urgent = Some(Job {
            scene,
            step,
            work: Work::Compare(old),
        });
        self.shared.waiting.notify_one();
    }

    /// Forgets the tiles nobody has started on and lines up these instead.
    pub fn replace(&mut self, mut jobs: Vec<Job>) {
        let mut queue = self.shared.lock();
        jobs.retain(|job| {
            !queue
                .running
                .iter()
                .any(|(key, step)| job.is_for(*key) && job.step == *step)
                && !queue.done.iter().any(|drawn| {
                    matches!(&drawn.outcome, Outcome::Tile(key, _) if job.is_for(*key))
                        && drawn.step == job.step
                })
        });
        jobs.reverse();
        let idle = jobs.is_empty();
        queue.jobs = jobs;
        drop(queue);
        if !idle {
            self.start();
            self.shared.waiting.notify_all();
        }
    }

    /// Frees something large away from the UI thread, where it would hold up a frame.
    pub fn discard(&self, waste: impl Send + 'static) {
        if !self.started {
            return;
        }
        self.shared.lock().waste.push(Box::new(waste));
        self.shared.waiting.notify_one();
    }

    /// Up to `most` finished jobs, and whether there are more.
    pub fn take(&self, most: usize) -> (Vec<Drawn>, bool) {
        let mut queue = self.shared.lock();
        let count = queue.done.len().min(most);
        let out = queue.done.drain(..count).collect();
        (out, !queue.done.is_empty())
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        let mut queue = self.shared.lock();
        queue.closed = true;
        queue.jobs.clear();
        drop(queue);
        self.shared.waiting.notify_all();
    }
}

/// Lets the window go first when every core is busy.
fn yield_to_window() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: the handle always means the calling thread and needs no closing.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
}

fn work(shared: &Shared, link: &Link) {
    yield_to_window();
    loop {
        let job = {
            let mut queue = shared.lock();
            loop {
                if queue.closed {
                    return;
                }
                if let Some(job) = queue.urgent.take() {
                    break job;
                }
                if !queue.waste.is_empty() {
                    let waste = std::mem::take(&mut queue.waste);
                    drop(queue);
                    drop(waste);
                    queue = shared.lock();
                    continue;
                }
                if let Some(job) = queue.jobs.pop() {
                    if let Work::Tile { key, .. } = &job.work {
                        queue.running.push((*key, job.step));
                    }
                    break job;
                }
                queue = shared
                    .waiting
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Job { scene, step, work } = job;
        let start = crate::frame_timings().then(Instant::now);
        let outcome = match work {
            Work::Compare(old) => Outcome::Damage(scene.damage(&old)),
            Work::Tile { key, scale, patch } => Outcome::Tile(key, draw(&scene, key, scale, patch)),
        };
        if let Some(start) = start {
            let what = match &outcome {
                Outcome::Damage(_) => "compare",
                Outcome::Tile(..) => "tile",
            };
            let took = start.elapsed().as_secs_f64() * 1000.;
            eprintln!("ink canvas  {what} {took:.2} ms");
        }
        let mut queue = shared.lock();
        if let Outcome::Tile(key, _) = &outcome {
            let ended = (*key, step);
            queue.running.retain(|running| *running != ended);
        }
        queue.done.push(Drawn { step, outcome });
        drop(queue);
        link.wake();
    }
}

fn draw(
    scene: &Scene,
    key: Key,
    scale: f32,
    patch: Option<Patch>,
) -> Result<Option<Picture>, String> {
    // Rune brings P3 pictures into sRGB by itself where the window turns out to have no more.
    let space = (crate::appearance::is_wide_window() && scene.is_wide())
        .then_some(ColorSpace::DisplayP3);
    let picture = |rgba: Vec<u8>| {
        if space.is_none() {
            return Pixels::from_rgba(TEXTURE, TEXTURE, rgba);
        }
        let pixels = Pixels::new();
        pixels.set_gamut(TEXTURE, TEXTURE, rgba, ColorGamut::DisplayP3);
        pixels
    };
    let light = |at, size| {
        if crate::appearance::has_room() {
            ink_scene::gain_tile(scene, scale, at, size)
        } else {
            Ok(None)
        }
    };
    let [x, y] = corner(key.at);
    let Some(Patch { onto, part }) = patch else {
        let size = [TEXTURE; 2];
        let Some(drawn) = ink_scene::tile_in(scene, scale, [x, y], size, space)? else {
            return Ok(None);
        };
        let gain = light([x, y], size)?.map(|rgba| Pixels::from_rgba(TEXTURE, TEXTURE, rgba));
        return Ok(Some(Picture {
            pixels: picture(drawn),
            gain,
        }));
    };
    let from = [x + part[0] as i32, y + part[1] as i32];
    let size = [part[2] - part[0], part[3] - part[1]];
    let drawn = ink_scene::tile_in(scene, scale, from, size, space)?;
    let gain = light(from, size)?;
    let (old, old_gain) = onto.map_or((None, None), |onto| (Some(onto.pixels), onto.gain));
    let rgba = cover(old, part, drawn);
    if rgba.iter().all(|byte| *byte == 0) {
        return Ok(None);
    }
    let gain = (gain.is_some() || old_gain.is_some())
        .then(|| cover(old_gain, part, gain))
        .filter(|rgba| rgba.chunks_exact(PIXEL).any(|pixel| pixel[0] > 0))
        .map(|rgba| Pixels::from_rgba(TEXTURE, TEXTURE, rgba));
    Ok(Some(Picture {
        pixels: picture(rgba),
        gain,
    }))
}

/// A picture's rows with part of them replaced. `None` is empty.
fn cover(onto: Option<Pixels>, part: [u32; 4], drawn: Option<Vec<u8>>) -> Vec<u8> {
    let [left, top, right, bottom] = part.map(|pixel| pixel as usize);
    let side = TEXTURE as usize;
    let mut rgba = onto
        .and_then(|onto| onto.with_rgba(|_, _, bytes| bytes.to_vec()))
        .unwrap_or_else(|| vec![0; side * side * PIXEL]);
    let width = (right - left) * PIXEL;
    for row in 0..bottom - top {
        let start = ((top + row) * side + left) * PIXEL;
        let line = &mut rgba[start..start + width];
        match &drawn {
            Some(drawn) => line.copy_from_slice(&drawn[row * width..(row + 1) * width]),
            None => line.fill(0),
        }
    }
    rgba
}
