//! Moving pictures: MP4, WebM, GIF and Lottie files of layers with motion. See `docs/export.md`.
//!
//! Every frame is the scene at one moment, worked out from its number, so a slow computer makes the
//! same file as a fast one. Frames are drawn a few at a time and go straight into a file.

mod area;
pub mod checks;
mod clock;
mod footage;
mod frames;
mod gif;
mod lottie;
mod process;
mod scratch;
mod video;

pub use process::ffmpeg;
pub use scratch::Scratch;

use crate::{
    Scene, color_space,
    export::{Selected, drawing_warnings, selection},
    paint,
};
use clock::Clock;
use footage::Footage;
use frames::{Reel, Stage};
use ink_model::{Document, Rect};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub const MOST_FPS: u32 = 60;
/// GIF counts in hundredths of a second, and browsers slow down anything under two of them.
pub const MOST_GIF_FPS: u32 = 50;
/// The longest side that encoders and players agree on.
const VIDEO_SIDE: u32 = 8192;
const GIF_SIDE: u32 = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilmFormat {
    #[default]
    Mp4,
    WebM,
    Gif,
    Lottie,
}

impl FilmFormat {
    pub const ALL: [Self; 4] = [Self::Mp4, Self::WebM, Self::Gif, Self::Lottie];

    pub fn name(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::WebM => "WebM",
            Self::Gif => "GIF",
            Self::Lottie => "Lottie",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::WebM => "webm",
            Self::Gif => "gif",
            Self::Lottie => "json",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::WebM => "video/webm",
            Self::Gif => "image/gif",
            Self::Lottie => "application/json",
        }
    }

    /// Whether another program encodes it.
    pub fn needs_ffmpeg(self) -> bool {
        matches!(self, Self::Mp4 | Self::WebM)
    }

    pub fn most_fps(self) -> u32 {
        if self == Self::Gif {
            MOST_GIF_FPS
        } else {
            MOST_FPS
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilmOptions {
    pub format: FilmFormat,
    /// Pixels per unit.
    pub scale: f32,
    pub fps: u32,
    /// The moment of the first frame, in milliseconds since everything began.
    pub start_ms: f64,
    /// `None` takes one loop, or until everything has come to rest.
    pub duration_ms: Option<f64>,
    /// A color behind everything. MP4 is white without one, and the others are clear.
    pub background: Option<[u8; 3]>,
}

impl Default for FilmOptions {
    fn default() -> Self {
        Self {
            format: FilmFormat::Mp4,
            scale: 1.,
            fps: 30,
            start_ms: 0.,
            duration_ms: None,
            background: None,
        }
    }
}

/// What one export may use.
#[derive(Clone, Copy, Debug)]
pub struct FilmLimits {
    pub frames: u32,
    /// In all frames together.
    pub pixels: u64,
    /// Of the finished file.
    pub bytes: u64,
    pub time: Duration,
}

impl Default for FilmLimits {
    fn default() -> Self {
        Self {
            frames: 3600,
            pixels: 16_000_000_000,
            bytes: 1024 * 1024 * 1024,
            time: Duration::from_secs(60 * 60),
        }
    }
}

/// Stops an export from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilmError {
    Cancelled,
    /// More than the limits allow, which other options can fix.
    TooLarge(String),
    Failed(String),
}

impl From<String> for FilmError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl std::fmt::Display for FilmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("The export was cancelled"),
            Self::TooLarge(error) | Self::Failed(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for FilmError {}

/// The size and length an export will have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilmPlan {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u32,
    /// The part of the page it shows.
    pub area: Rect,
}

impl FilmPlan {
    pub fn seconds(&self) -> f64 {
        f64::from(self.frames) / f64::from(self.fps)
    }
}

/// A finished file, which is deleted with this unless it was saved.
#[derive(Debug)]
pub struct Film {
    pub file: Scratch,
    pub plan: FilmPlan,
    /// What the format could not keep.
    pub warnings: Vec<String>,
}

/// When to give up.
#[derive(Clone)]
struct Guard {
    cancel: Cancel,
    end: Instant,
    time: Duration,
}

impl Guard {
    fn check(&self) -> Result<(), FilmError> {
        if self.cancel.is_cancelled() {
            return Err(FilmError::Cancelled);
        }
        if Instant::now() > self.end {
            let minutes = self.time.as_secs().div_ceil(60);
            return Err(FilmError::TooLarge(format!(
                "The export took longer than {minutes} minutes. Choose a smaller scale, fewer \
                 frames per second or a shorter length"
            )));
        }
        Ok(())
    }
}

/// Whether anything in these layers moves. An empty list means the whole page.
pub fn film_moves(scene: &Scene, ids: &[&str]) -> bool {
    selection(scene, ids).is_ok_and(|picked| {
        let (scene, _) = area::carve(scene, &picked.roots);
        clock::moves(&scene)
    })
}

/// What [`film`] would make, or why it can't.
pub fn film_plan(
    scene: &Scene,
    ids: &[&str],
    options: &FilmOptions,
    limits: &FilmLimits,
) -> Result<FilmPlan, FilmError> {
    let picked = selection(scene, ids)?;
    let (scene, roots) = area::carve(scene, &picked.roots);
    plan(&scene, &roots, picked.area, options, limits)
}

fn plan(
    scene: &Scene,
    roots: &[usize],
    rest: Rect,
    options: &FilmOptions,
    limits: &FilmLimits,
) -> Result<FilmPlan, FilmError> {
    let (format, name) = (options.format, options.format.name());
    if !(1..=format.most_fps()).contains(&options.fps) {
        return Err(FilmError::Failed(format!(
            "{name} can have 1 to {} frames per second",
            format.most_fps()
        )));
    }
    let longest = f64::from(ink_model::LONGEST_ANIMATION);
    if !(0. ..=longest).contains(&options.start_ms) {
        return Err(FilmError::Failed(format!(
            "The start must be from 0 to {longest} milliseconds"
        )));
    }
    let clock = Clock::new(scene, options)?;
    if clock.frames > limits.frames {
        return Err(FilmError::TooLarge(format!(
            "It would have {} frames, and one export can have {}. Choose a shorter length or \
             fewer frames per second",
            clock.frames, limits.frames
        )));
    }
    let area = area::over_time(scene, roots, rest, &clock);
    let (width, height) = paint::pixels(area, options.scale, |side| (side - 1e-3).ceil().max(1.))?;
    // Lottie only draws the parts it can't describe, and counts those itself.
    if format != FilmFormat::Lottie {
        let most = if format == FilmFormat::Gif {
            GIF_SIDE
        } else {
            VIDEO_SIDE
        };
        if width.max(height) > most {
            return Err(FilmError::TooLarge(format!(
                "{name} can be at most {most} pixels wide or tall, and this would be \
                 {width} × {height}. Choose a smaller scale"
            )));
        }
        let pixels = u64::from(width) * u64::from(height) * u64::from(clock.frames);
        if pixels > limits.pixels {
            return Err(FilmError::TooLarge(format!(
                "{} frames of {width} × {height} pixels are too much for one export. Choose a \
                 smaller scale, fewer frames per second or a shorter length",
                clock.frames
            )));
        }
    }
    Ok(FilmPlan {
        width,
        height,
        fps: options.fps,
        frames: clock.frames,
        area,
    })
}

/// Makes a moving picture of layers, or of the whole page without any. Blocks until it is done,
/// and tells `progress` how many frames of how many are.
pub fn film(
    document: &Document,
    scene: &Scene,
    ids: &[&str],
    options: &FilmOptions,
    limits: &FilmLimits,
    cancel: &Cancel,
    progress: &(dyn Fn(u32, u32) + Sync),
) -> Result<Film, FilmError> {
    let guard = Guard {
        cancel: cancel.clone(),
        end: Instant::now() + limits.time,
        time: limits.time,
    };
    let Selected {
        area,
        roots,
        mut warnings,
    } = selection(scene, ids)?;
    let (mut scene, roots) = area::carve(scene, &roots);
    if scene.is_wide() {
        warnings.push(color_space::BECAME_SRGB.into());
        scene = scene.into_srgb();
    }
    let plan = plan(&scene, &roots, area, options, limits)?;
    let clock = Clock::new(&scene, options)?;
    warnings.extend(drawing_warnings(&scene, &roots, plan.area));
    let tool = ffmpeg();
    let background = match options.format {
        FilmFormat::Mp4 => {
            if options.background.is_none() {
                warnings.push("MP4 has no transparency, so clear areas are white".into());
            }
            Some(options.background.unwrap_or([255; 3]))
        }
        _ => options.background,
    };
    let file = Scratch::new(options.format.extension())?;
    let stage = Stage {
        roots,
        area: plan.area,
        scale: options.scale,
        size: [plan.width, plan.height],
        background,
    };
    if options.format == FilmFormat::Lottie {
        let job = lottie::Job {
            document,
            scene: &scene,
            stage: &stage,
            clock: &clock,
            limits,
            guard: &guard,
            tool: tool.as_deref(),
            progress,
        };
        lottie::write(&job, &file, &mut warnings)?;
    } else {
        let mut footage = Footage::open(
            document,
            &scene,
            tool.as_deref(),
            &clock,
            1,
            &guard,
            &mut warnings,
        )?;
        let mut reel = Reel {
            scene: &scene,
            footage: &mut footage,
            clock: &clock,
            guard: &guard,
            pixels: u64::from(plan.width) * u64::from(plan.height),
        };
        if options.format == FilmFormat::Gif {
            gif::write(&stage, &mut reel, limits, progress, &file, &mut warnings)?;
        } else {
            let tool = tool.ok_or_else(|| FilmError::Failed(video::MISSING.into()))?;
            video::write(
                &tool,
                options.format,
                &stage,
                &mut reel,
                limits,
                progress,
                &file,
            )?;
        }
        footage.report(&mut warnings);
    }
    guard.check()?;
    file.check_size(limits.bytes)?;
    Ok(Film {
        file,
        plan,
        warnings,
    })
}
