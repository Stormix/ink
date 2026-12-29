//! Looks at layers over time for text that is hard to read, for flashing, and for motion that
//! people may want to turn off. See `docs/motion.md`.
//!
//! Everything is measured on pictures of the scene at some moments, so what happens between them,
//! or what this renderer can't draw, goes unseen. [`Report::skipped`] says what was left out.

mod contrast;
mod flashing;
mod stillness;

pub use contrast::{ContrastReading, ContrastSample};

use super::{Cancel, FilmError, Guard, area, clock::Clock, ffmpeg, footage::Footage};
use crate::{
    Item, Scene,
    export::{label, selection},
    geometry,
};
use ink_model::{Document, LONGEST_ANIMATION, Rect};
use std::{
    path::Path,
    sync::LazyLock,
    thread,
    time::{Duration, Instant},
};

/// Moments that contrast is measured at when none are given.
const MOMENTS: u32 = 24;
pub const MOST_MOMENTS: usize = 32;
/// The latest moment that can be asked for, as in a capture.
pub const LATEST: f64 = 3_600_000.;
pub const FPS: std::ops::RangeInclusive<u32> = 10..=60;
const MOST_WORKERS: usize = 6;

/// How much contrast text needs, as in WCAG 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Aa,
    Aaa,
}

impl Level {
    pub const ALL: [Self; 2] = [Self::Aa, Self::Aaa];

    pub fn name(self) -> &'static str {
        match self {
            Self::Aa => "AA",
            Self::Aaa => "AAA",
        }
    }

    /// The ratio for text that is large or not.
    pub fn needs(self, is_large: bool) -> f32 {
        match (self, is_large) {
            (Self::Aa, true) => 3.,
            (Self::Aa, false) | (Self::Aaa, true) => 4.5,
            (Self::Aaa, false) => 7.,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckOptions {
    pub contrast: bool,
    pub flashing: bool,
    pub reduced_motion: bool,
    pub level: Level,
    pub start_ms: f64,
    /// `None` takes one loop, or until everything has come to rest.
    pub duration_ms: Option<f64>,
    /// The moments to measure contrast at. Empty spreads them over the length.
    pub at_ms: Vec<f64>,
    /// Pictures per second to look for flashing in. `None` takes as many as fit, up to 60.
    pub fps: Option<u32>,
    /// What shows through clear areas.
    pub background: [u8; 3],
}

impl Default for CheckOptions {
    fn default() -> Self {
        Self {
            contrast: true,
            flashing: true,
            reduced_motion: true,
            level: Level::Aa,
            start_ms: 0.,
            duration_ms: None,
            at_ms: vec![],
            fps: None,
            background: [255; 3],
        }
    }
}

/// What one check may use. It leaves out what doesn't fit, and says so.
#[derive(Clone, Copy, Debug)]
pub struct CheckLimits {
    /// Text layers to measure, the largest first.
    pub texts: usize,
    /// Pictures to look for flashing in.
    pub frames: u32,
    /// Top-level layers to look for flashing in.
    pub places: usize,
    pub findings: usize,
    pub time: Duration,
}

impl Default for CheckLimits {
    fn default() -> Self {
        Self {
            texts: 60,
            frames: 3600,
            places: 12,
            findings: 60,
            time: Duration::from_secs(120),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    LowContrast,
    Flashes,
    RedFlashes,
    KeepsMoving,
    LargeMovement,
    HiddenAtRest,
}

impl Issue {
    pub fn name(self) -> &'static str {
        match self {
            Self::LowContrast => "low_contrast",
            Self::Flashes => "flashes",
            Self::RedFlashes => "red_flashes",
            Self::KeepsMoving => "keeps_moving",
            Self::LargeMovement => "large_movement",
            Self::HiddenAtRest => "hidden_at_rest",
        }
    }

    /// The check that finds it.
    pub fn check(self) -> &'static str {
        match self {
            Self::LowContrast => "contrast",
            Self::Flashes | Self::RedFlashes => "flashing",
            Self::KeepsMoving | Self::LargeMovement | Self::HiddenAtRest => "reduced_motion",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The layer the finding is about.
    Subject,
    /// What the text is over or under.
    Around,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Subject => "subject",
            Self::Around => "around",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Affected {
    pub id: String,
    pub name: String,
    pub role: Role,
}

impl Affected {
    fn new(item: &Item, role: Role) -> Self {
        Self {
            id: item.node.id.clone(),
            name: label(item).into(),
            role,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measured {
    Contrast {
        /// 95 percent of the text has at least this.
        ratio: f32,
        needed: f32,
        /// The part of the text with less than it needs, from 0 to 1.
        below: f32,
        text: [u8; 3],
        behind: [u8; 3],
    },
    Flashes {
        /// The most in any second.
        count: u32,
        /// The flashing part of 341 × 256 units, which can be more than 1 only by rounding.
        share: f32,
        /// Where that is on the page.
        area: Rect,
    },
    Motion {
        /// `None` when it never stops.
        ms: Option<f64>,
    },
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub issue: Issue,
    /// Misses what the guideline asks for. Others are worth a look.
    pub is_warning: bool,
    pub title: String,
    pub detail: String,
    pub advice: &'static str,
    pub layers: Vec<Affected>,
    pub from_ms: f64,
    pub to_ms: f64,
    pub worst_ms: f64,
    pub measured: Measured,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Warnings first.
    pub findings: Vec<Finding>,
    pub moves: bool,
    pub start_ms: f64,
    pub end_ms: f64,
    /// Text layers that were measured, and when.
    pub texts: usize,
    pub contrast_at: Vec<f64>,
    /// Includes passes and gaps, even when no finding is produced.
    pub contrast: Vec<ContrastSample>,
    /// Pictures that were compared to find flashing, and how many there are for each second.
    pub flash_frames: u32,
    pub flash_fps: u32,
    /// What the checks could not look at.
    pub skipped: Vec<String>,
}

/// Said with every report.
pub const ABOUT: &str = "These checks look at moments and can miss things. They don’t show that a \
                         design is safe or accessible for everyone.";

/// What the checks share while they run.
struct Work<'a> {
    document: &'a Document,
    scene: &'a Scene,
    /// The top-level layers to draw, back to front.
    roots: &'a [usize],
    /// The layers the check is about, and the top-level layers they are in.
    chosen: &'a [usize],
    places: &'a [usize],
    options: &'a CheckOptions,
    limits: &'a CheckLimits,
    guard: Guard,
    done: u32,
    total: u32,
    progress: &'a (dyn Fn(u32, u32) + Sync),
}

/// Checks layers, or the whole page without any. Blocks until it is done, and tells `progress` how
/// many moments of how many are.
pub fn check_motion(
    document: &Document,
    scene: &Scene,
    ids: &[&str],
    options: &CheckOptions,
    limits: &CheckLimits,
    cancel: &Cancel,
    progress: &(dyn Fn(u32, u32) + Sync),
) -> Result<Report, FilmError> {
    refuse(options)?;
    let picked = selection(scene, ids)?;
    let whole = scene;
    let (mut scene, roots) = area::carve(whole, &with_surroundings(whole, &picked.roots));
    let found = |index: &usize| scene.index.get(&whole.items[*index].node.id).copied();
    let chosen: Vec<_> = picked.roots.iter().filter_map(found).collect();
    let mut places: Vec<_> = chosen.iter().map(|index| top(&scene, *index)).collect();
    places.sort_unstable();
    places.dedup();
    if scene.is_wide() {
        scene = scene.into_srgb();
    }
    let mut report = Report {
        moves: super::clock::moves(&scene),
        start_ms: options.start_ms,
        skipped: picked.warnings,
        ..Report::default()
    };
    let (ms, ends) = length(&scene, options);
    report.end_ms = options.start_ms + ms;
    let moments = moments(options, report.moves, ms, ends);
    let flash = (options.flashing && report.moves)
        .then(|| flash_clock(options, limits, (ms, ends), &mut report.skipped));
    let measures = if options.contrast {
        moments.len() as u32
    } else {
        0
    };
    let mut work = Work {
        document,
        scene: &scene,
        roots: &roots,
        chosen: &chosen,
        places: &places,
        options,
        limits,
        guard: Guard {
            cancel: cancel.clone(),
            end: Instant::now() + limits.time,
            time: limits.time,
        },
        done: 0,
        total: measures + flash.map_or(0, |clock| clock.frames),
        progress,
    };
    work.advance(0);
    unseen(&work, &mut report.skipped);
    if options.reduced_motion && report.moves {
        stillness::find(&work, &mut report)?;
    }
    if options.contrast {
        // Half of the time stays for flashing.
        let end = work.guard.end;
        if flash.is_some() {
            work.guard.end = Instant::now() + limits.time / 2;
        }
        contrast::find(
            &mut work,
            &moments,
            ends && options.at_ms.is_empty(),
            &mut report,
        )?;
        work.guard.end = end;
        work.done = measures;
    }
    if let Some(clock) = flash {
        flashing::find(&mut work, &clock, &mut report)?;
    }
    work.guard.cancelled()?;
    report.findings.sort_by_key(|finding| !finding.is_warning);
    if report.findings.len() > limits.findings {
        let (most, all) = (limits.findings, report.findings.len());
        report.skip(format!("Only {most} of {all} results are listed"));
        report.findings.truncate(most);
    }
    Ok(report)
}

/// The top-level layers that some layers are in, and the ones that touch those. A layer on its own
/// would be measured without what is behind it.
fn with_surroundings(scene: &Scene, picked: &[usize]) -> Vec<usize> {
    let tops: Vec<_> = picked.iter().map(|index| top(scene, *index)).collect();
    let is_near = |index: &usize| {
        let item = &scene.items[*index];
        let touches =
            |at: &usize| geometry::intersect(scene.items[*at].reach, item.reach).is_some();
        item.parent_index.is_none()
            && (tops.contains(index) || (item.visible && tops.iter().any(touches)))
    };
    (0..scene.items.len()).filter(is_near).collect()
}

fn top(scene: &Scene, index: usize) -> usize {
    upwards(scene, index).last().unwrap_or(index)
}

fn refuse(options: &CheckOptions) -> Result<(), FilmError> {
    let fail = |reason: String| Err(FilmError::Failed(reason));
    if !(options.contrast || options.flashing || options.reduced_motion) {
        return fail("Choose at least one check".into());
    }
    let longest = f64::from(LONGEST_ANIMATION);
    if !(0. ..=longest).contains(&options.start_ms) {
        return fail(format!(
            "The start must be from 0 to {longest} milliseconds"
        ));
    }
    if options
        .duration_ms
        .is_some_and(|ms| !(1. ..=longest).contains(&ms))
    {
        return fail(format!(
            "The length must be from 1 to {longest} milliseconds"
        ));
    }
    if options.at_ms.len() > MOST_MOMENTS {
        return fail(format!(
            "Contrast can be measured at up to {MOST_MOMENTS} moments"
        ));
    }
    if options.at_ms.iter().any(|ms| !(0. ..=LATEST).contains(ms)) {
        return fail(format!("Moments must be from 0 to {LATEST} milliseconds"));
    }
    if options.fps.is_some_and(|fps| !FPS.contains(&fps)) {
        return fail(format!(
            "Flashing can be looked for in {} to {} pictures per second",
            FPS.start(),
            FPS.end()
        ));
    }
    Ok(())
}

/// How many milliseconds to look at, and whether everything rests after them.
fn length(scene: &Scene, options: &CheckOptions) -> (f64, bool) {
    let (whole, ends) = super::clock::length(scene).unwrap_or((0., true));
    match options.duration_ms {
        Some(ms) => (ms, ends && options.start_ms + ms >= whole),
        None if ends => ((whole - options.start_ms).max(0.), true),
        None => (whole, false),
    }
}

fn moments(options: &CheckOptions, moves: bool, ms: f64, ends: bool) -> Vec<f64> {
    if !options.at_ms.is_empty() {
        let mut moments = options.at_ms.clone();
        moments.sort_by(f64::total_cmp);
        moments.dedup();
        return moments;
    }
    if !moves || ms <= 0. {
        return vec![options.start_ms];
    }
    // The end of a loop looks like its start.
    let steps = if ends { MOMENTS - 1 } else { MOMENTS };
    let at = |step: u32| options.start_ms + ms * f64::from(step) / f64::from(steps);
    (0..MOMENTS).map(at).collect()
}

/// The pictures to look for flashing in. A loop goes on for another second, so that flashes on both
/// sides of its seam count together.
fn flash_clock(
    options: &CheckOptions,
    limits: &CheckLimits,
    (ms, ends): (f64, bool),
    skipped: &mut Vec<String>,
) -> Clock {
    let ms = if ends || options.duration_ms.is_some() {
        ms
    } else {
        ms + 1000.
    };
    let frames = |fps: u32| (ms * f64::from(fps) / 1000.).ceil() as u32 + 1;
    let fits = |fps: &u32| frames(*fps) <= limits.frames;
    let fps = match options.fps {
        Some(fps) => fps,
        None => {
            let fps = [60, 30, 20].into_iter().find(fits).unwrap_or(20);
            if fps < 60 {
                skipped.push(format!(
                    "Flashing was looked for in {fps} pictures per second, so changes faster than \
                     that can be missed. Check a shorter length for 60"
                ));
            }
            fps
        }
    };
    let clock = Clock {
        start: options.start_ms,
        fps,
        frames: frames(fps).min(limits.frames),
    };
    if frames(fps) > limits.frames {
        skipped.push(format!(
            "Flashing was only looked for until {}",
            seconds(clock.end())
        ));
    }
    clock
}

/// Says which layers the pictures show differently from the design.
fn unseen(work: &Work, skipped: &mut Vec<String>) {
    let areas = work.roots.iter().map(|root| work.scene.items[*root].reach);
    let Some(area) = areas.reduce(geometry::union) else {
        return;
    };
    for warning in crate::export::drawing_warnings(work.scene, work.roots, area) {
        if !skipped.contains(&warning) {
            skipped.push(warning);
        }
    }
    if !work.scene.videos.is_empty() && ffmpeg().is_none() {
        skipped.push("Videos show their first frame, because ffmpeg wasn’t found".into());
    }
}

impl Report {
    fn skip(&mut self, what: String) {
        if !self.skipped.contains(&what) {
            self.skipped.push(what);
        }
    }
}

impl Guard {
    fn cancelled(&self) -> Result<(), FilmError> {
        if self.cancel.is_cancelled() {
            return Err(FilmError::Cancelled);
        }
        Ok(())
    }

    fn is_late(&self) -> bool {
        Instant::now() > self.end
    }
}

impl Work<'_> {
    /// Whether the check is about a layer, or about something around it.
    fn is_chosen(&self, index: usize) -> bool {
        upwards(self.scene, index).any(|at| self.chosen.contains(&at))
    }

    fn advance(&mut self, by: u32) {
        self.done = (self.done + by).min(self.total);
        (self.progress)(self.done, self.total);
    }

    /// Looks at moments on several threads and takes the results in order. False when the time ran
    /// out first.
    fn each<T: Send>(
        &mut self,
        moments: &[f64],
        look: impl Fn(&Scene) -> T + Sync,
        mut take: impl FnMut(f64, T),
    ) -> Result<bool, FilmError> {
        let tool = ffmpeg().filter(|_| !self.scene.videos.is_empty());
        for batch in moments.chunks(workers()) {
            self.guard.cancelled()?;
            if self.guard.is_late() {
                return Ok(false);
            }
            let mut scenes = Vec::with_capacity(batch.len());
            for ms in batch {
                scenes.push(self.at(*ms, tool.as_deref())?);
            }
            for (ms, found) in batch.iter().zip(spread(&scenes, &look)?) {
                take(*ms, found);
            }
            self.advance(batch.len() as u32);
        }
        Ok(true)
    }

    fn at(&self, ms: f64, tool: Option<&Path>) -> Result<Scene, FilmError> {
        let mut scene = self.scene.at(ms);
        if tool.is_some() {
            let clock = Clock {
                start: ms,
                fps: 1,
                frames: 1,
            };
            let (document, guard) = (self.document, &self.guard);
            let mut said = vec![];
            Footage::open(document, self.scene, tool, &clock, 1, guard, &mut said)?
                .show(&mut scene);
        }
        Ok(scene)
    }
}

fn workers() -> usize {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    (cores / 2).clamp(1, MOST_WORKERS)
}

/// Does the same with each of a few things at once.
fn spread<S: Sync, T: Send>(
    from: &[S],
    work: &(impl Fn(&S) -> T + Sync),
) -> Result<Vec<T>, FilmError> {
    thread::scope(|scope| {
        let threads: Vec<_> = from
            .iter()
            .map(|one| scope.spawn(move || work(one)))
            .collect();
        let joined = threads.into_iter().map(|thread| thread.join());
        joined
            .collect::<Result<_, _>>()
            .map_err(|_| FilmError::Failed("Ink stopped drawing after an internal error".into()))
    })
}

/// Whether a layer changes by itself, apart from the layers around it.
fn plays(scene: &Scene, item: &Item) -> bool {
    has_keys(item)
        || scene.shaders.moves(item)
        || item
            .node
            .images()
            .any(|asset| scene.videos.iter().any(|video| video == asset))
}

fn has_keys(item: &Item) -> bool {
    let mut animations = item.node.design.motion.values();
    animations.any(|animation| animation.known().is_some())
}

fn is_painted(item: &Item) -> bool {
    item.node.fill.is_some() || !item.node.appearance.fills.is_empty()
}

/// A layer and what it is in, from the inside out.
fn upwards(scene: &Scene, index: usize) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(index), |at| scene.items[*at].parent_index)
}

fn seconds(ms: f64) -> String {
    format!("{:.2} s", ms / 1000.)
}

fn quoted(item: &Item) -> String {
    let name = label(item);
    if name.chars().count() <= 40 {
        return format!("“{name}”");
    }
    let short: String = name.chars().take(39).collect();
    format!("“{}…”", short.trim_end())
}

/// Relative luminance adds these up, once they are made linear.
fn linear(channel: u8) -> f32 {
    static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|value| {
            let value = value as f32 / 255.;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    LINEAR[usize::from(channel)]
}

fn luminance([r, g, b]: [u8; 3]) -> f32 {
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The contrast ratio of two colors, from 1 to 21, as WCAG 2 has it.
pub fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
