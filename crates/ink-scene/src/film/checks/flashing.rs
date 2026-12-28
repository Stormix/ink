//! Counts flashes in small pictures of each top-level layer, by the definitions in WCAG 2.3.1.
//!
//! A flash is a pair of opposing changes in brightness, or to and from a saturated red. More than
//! three in a second count when they cover over a quarter of any 341 × 256 units, which takes one
//! unit for a CSS pixel at the size the design is shown.

use super::{
    Affected, Finding, Issue, Measured, Report, Role, Work, linear, plays, quoted, seconds, spread,
    upwards, workers,
};
use crate::{
    Scene,
    film::{
        FilmError, area,
        clock::Clock,
        footage::Footage,
        frames::{Reel, Stage},
    },
    geometry, paint,
};
use ink_model::Rect;

/// About how many pixels a picture has.
const PIXELS: f32 = 90_000.;
const SHARPEST: f32 = 0.5;
/// A pixel for more units than this hides small flashes.
const COARSE: f32 = 16.;
const WINDOW: [f32; 2] = [341., 256.];
/// The flashing part of the window that WCAG allows.
const ALLOWED: f32 = 0.25;
/// Less than this is a detail.
const TINY: f32 = 0.005;
/// Seven changes are three flashes and the start of another.
const TURNS: u32 = 7;
/// The least change in relative luminance, and the most the darker side can have.
const CHANGE: f32 = 0.1;
const DARK: f32 = 0.8;
/// The same for red, in the units of its definition.
const RED_CHANGE: f32 = 20.;
const RED_SCALE: f32 = 320.;
const SATURATED: f32 = 0.8;
/// Layers that are left out in turn to find the one that flashes.
const SUSPECTS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Light,
    Red,
}

const KINDS: [Kind; 2] = [Kind::Light, Kind::Red];

/// What one pixel shows.
#[derive(Clone, Copy, Debug)]
struct Cell {
    light: f32,
    red: f32,
    is_red: bool,
}

impl Cell {
    fn of(pixel: &[u8]) -> Self {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(linear);
        let sum = r + g + b;
        Self {
            light: 0.2126 * r + 0.7152 * g + 0.0722 * b,
            red: (r - g - b).max(0.) * RED_SCALE,
            is_red: sum > 0. && r / sum >= SATURATED,
        }
    }
}

impl Kind {
    fn value(self, cell: Cell) -> f32 {
        match self {
            Self::Light => cell.light,
            Self::Red => cell.red,
        }
    }

    /// Whether going from one to the other is half of a flash.
    fn counts(self, high: Cell, low: Cell) -> bool {
        match self {
            Self::Light => high.light - low.light >= CHANGE && low.light < DARK,
            Self::Red => high.red - low.red > RED_CHANGE && (high.is_red || low.is_red),
        }
    }
}

/// The changes of one pixel so far.
#[derive(Clone, Copy, Debug)]
struct Pulse {
    low: Cell,
    high: Cell,
    /// Whether the last change went up. `None` before the first.
    rose: Option<bool>,
    /// One bit for each picture that ended a change, with the newest lowest.
    turns: u64,
}

impl Pulse {
    fn new(cell: Cell) -> Self {
        Self {
            low: cell,
            high: cell,
            rose: None,
            turns: 0,
        }
    }

    fn step(&mut self, kind: Kind, now: Cell) {
        self.turns <<= 1;
        if self.rose != Some(false) && kind.counts(self.high, now) {
            (self.rose, self.low) = (Some(false), now);
            self.turns |= 1;
        } else if self.rose != Some(true) && kind.counts(now, self.low) {
            (self.rose, self.high) = (Some(true), now);
            self.turns |= 1;
        } else {
            if kind.value(now) > kind.value(self.high) {
                self.high = now;
            }
            if kind.value(now) < kind.value(self.low) {
                self.low = now;
            }
        }
    }
}

/// The flashing pixels of a picture in the second before it.
struct Beat {
    /// The largest part of the window, and where that window is in pixels.
    share: f32,
    at: [usize; 4],
    turns: u32,
}

/// Follows every pixel of a picture.
struct Watch {
    kind: Kind,
    width: usize,
    scale: f32,
    /// The bits of `turns` that are within a second.
    second: u64,
    pulses: Vec<Pulse>,
}

impl Watch {
    fn new(kind: Kind, stage: &Stage, fps: u32) -> Self {
        Self {
            kind,
            width: stage.size[0] as usize,
            scale: stage.scale,
            second: u64::MAX >> (64 - fps.clamp(1, 64)),
            pulses: vec![],
        }
    }

    fn step(&mut self, cells: &[Cell]) -> Option<Beat> {
        if self.pulses.is_empty() {
            self.pulses = cells.iter().map(|cell| Pulse::new(*cell)).collect();
            return None;
        }
        let mut most = 0;
        for (pulse, cell) in self.pulses.iter_mut().zip(cells) {
            pulse.step(self.kind, *cell);
            most = most.max((pulse.turns & self.second).count_ones());
        }
        (most >= TURNS).then(|| {
            let (share, at) = self.densest();
            Beat {
                share,
                at,
                turns: most,
            }
        })
    }

    /// The window with the most flashing pixels.
    fn densest(&self) -> (f32, [usize; 4]) {
        let width = self.width;
        let height = self.pulses.len() / width;
        // How many flash above and to the left of each corner.
        let mut sums = vec![0u32; (width + 1) * (height + 1)];
        for y in 0..height {
            let mut row = 0;
            for x in 0..width {
                let turns = self.pulses[y * width + x].turns & self.second;
                row += u32::from(turns.count_ones() >= TURNS);
                sums[(y + 1) * (width + 1) + x + 1] = sums[y * (width + 1) + x + 1] + row;
            }
        }
        let side = |units: f32, most: usize| ((units * self.scale).round() as usize).clamp(1, most);
        let (wide, tall) = (side(WINDOW[0], width), side(WINDOW[1], height));
        let mut best = (0, [0, 0, wide, tall]);
        for y in 0..=height - tall {
            for x in 0..=width - wide {
                let sum = |x: usize, y: usize| sums[y * (width + 1) + x];
                let count =
                    sum(x + wide, y + tall) + sum(x, y) - sum(x + wide, y) - sum(x, y + tall);
                if count > best.0 {
                    best = (count, [x, y, wide, tall]);
                }
            }
        }
        let units = best.0 as f32 / (self.scale * self.scale);
        (units / (WINDOW[0] * WINDOW[1]), best.1)
    }
}

/// The worst flashing of one kind in one place.
#[derive(Clone, Copy)]
struct Found {
    first: u32,
    last: u32,
    worst: u32,
    share: f32,
    turns: u32,
    area: Rect,
}

impl Found {
    fn add(known: &mut Option<Self>, frame: u32, beat: &Beat, stage: &Stage) {
        let [x, y, width, height] = beat.at.map(|side| side as f32 / stage.scale);
        let now = Self {
            first: frame,
            last: frame,
            worst: frame,
            share: beat.share,
            turns: beat.turns,
            area: Rect {
                x: stage.area.x + x,
                y: stage.area.y + y,
                width,
                height,
            },
        };
        let Some(before) = known else {
            *known = Some(now);
            return;
        };
        let turns = before.turns.max(now.turns);
        if now.share > before.share {
            *before = Self {
                first: before.first,
                ..now
            };
        }
        (before.last, before.turns) = (frame, turns);
    }
}

fn cells(stage: &Stage, scene: &Scene) -> Result<Vec<Cell>, String> {
    let pixels = stage.draw(scene)?;
    Ok(pixels.chunks_exact(4).map(Cell::of).collect())
}

pub(super) fn find(work: &mut Work, clock: &Clock, report: &mut Report) -> Result<(), FilmError> {
    let scene = work.scene;
    let stages = stages(work, clock, report);
    if stages.is_empty() {
        return Ok(());
    }
    let mut watches: Vec<_> = stages
        .iter()
        .map(|stage| KINDS.map(|kind| (Watch::new(kind, stage, clock.fps), None::<Found>)))
        .collect();
    let tool = crate::film::ffmpeg();
    let mut said = vec![];
    let guard = work.guard.clone();
    let mut footage = Footage::open(
        work.document,
        scene,
        tool.as_deref(),
        clock,
        1,
        &guard,
        &mut said,
    )?;
    let sizes = stages.iter().map(|stage| stage.size);
    let mut reel = Reel {
        scene,
        footage: &mut footage,
        clock,
        guard: &guard,
        pixels: sizes.map(|[w, h]| u64::from(w) * u64::from(h)).sum(),
    };
    let mut seen = 0;
    let drawn = reel.run(
        1,
        |now| {
            stages
                .iter()
                .map(|stage| cells(stage, now))
                .collect::<Result<Vec<_>, _>>()
        },
        |frame, pictures| {
            for ((stage, watches), cells) in stages.iter().zip(&mut watches).zip(&pictures) {
                for (watch, found) in watches {
                    if let Some(beat) = watch.step(cells) {
                        Found::add(found, frame, &beat, stage);
                    }
                }
            }
            seen = frame + 1;
            work.advance(1);
            Ok(())
        },
    );
    footage.report(&mut said);
    for warning in said {
        report.skip(warning);
    }
    match drawn {
        Ok(()) => {}
        Err(FilmError::Cancelled) => return Err(FilmError::Cancelled),
        Err(FilmError::TooLarge(_)) => report.skip(format!(
            "Flashing was only looked for until {}, because it took too long",
            seconds(clock.ms(seen))
        )),
        Err(FilmError::Failed(error)) => {
            report.skip(format!("Flashing could not be looked for: {error}"));
        }
    }
    (report.flash_frames, report.flash_fps) = (seen, clock.fps);
    for (stage, watches) in stages.iter().zip(&watches) {
        for (watch, found) in watches {
            let Some(found) = found.filter(|found| found.share >= TINY) else {
                continue;
            };
            let (layers, is_sure) = causes(work, stage, clock, watch.kind, &found)?;
            let told = finding(work, stage, clock, watch.kind, &found, &layers, is_sure);
            report.findings.push(told);
        }
    }
    Ok(())
}

/// A small picture for each top-level layer that something plays in.
fn stages(work: &Work, clock: &Clock, report: &mut Report) -> Vec<Stage> {
    let scene = work.scene;
    let mut roots: Vec<_> = work.places.to_vec();
    roots.retain(|root| {
        let mut items = 0..scene.items.len();
        items.any(|index| {
            let item = &scene.items[index];
            item.visible && plays(scene, item) && upwards(scene, index).any(|at| at == *root)
        }) || upwards(scene, *root).any(|at| plays(scene, &scene.items[at]))
    });
    let most = work.limits.places;
    if roots.len() > most {
        report.skip(format!(
            "Flashing was only looked for in {most} of {} places that move",
            roots.len()
        ));
        roots.truncate(most);
    }
    let mut out = vec![];
    for root in roots {
        let item = &scene.items[root];
        let rest = if item.node.kind == ink_model::Kind::Frame {
            item.bounds
        } else {
            item.reach
        };
        let area = area::over_time(scene, &[root], rest, clock);
        let scale = (PIXELS / (area.width * area.height).max(1.))
            .sqrt()
            .min(SHARPEST);
        let Ok((width, height)) = paint::pixels(area, scale, |side| side.ceil().max(1.)) else {
            report.skip(format!(
                "{} is too large to look for flashing",
                quoted(item)
            ));
            continue;
        };
        if scale * COARSE < 1. {
            report.skip(format!(
                "{} is large, so small flashes in it can be missed. Check a smaller frame",
                quoted(item)
            ));
        }
        out.push(Stage {
            roots: vec![root],
            area,
            scale,
            size: [width, height],
            background: Some(work.options.background),
        });
    }
    out
}

/// The layers that flash, and whether leaving out any one of them ends it.
fn causes(
    work: &Work,
    stage: &Stage,
    clock: &Clock,
    kind: Kind,
    found: &Found,
) -> Result<(Vec<usize>, bool), FilmError> {
    let base = work.scene;
    let now = base.at(clock.ms(found.worst));
    let overlap = |index: usize| {
        let both = geometry::intersect(now.items[index].reach, found.area);
        both.map_or(0., |both| both.width * both.height)
    };
    let mut suspects: Vec<_> = (0..base.items.len())
        .filter(|index| {
            let item = &base.items[*index];
            let is_on = upwards(base, *index).any(|at| stage.roots.contains(&at));
            item.visible && plays(base, item) && is_on && overlap(*index) > 0.
        })
        .collect();
    suspects.sort_by(|a, b| overlap(*b).total_cmp(&overlap(*a)));
    suspects.truncate(SUSPECTS);
    // Frames of a video only come in order, so nothing is drawn again with one.
    if suspects.len() < 2 || !base.videos.is_empty() {
        let is_sure = suspects.len() == 1;
        return Ok((suspects, is_sure));
    }
    let Ok((width, height)) = paint::pixels(found.area, stage.scale, |side| side.round().max(1.))
    else {
        return Ok((suspects, false));
    };
    let near = Stage {
        roots: stage.roots.clone(),
        area: found.area,
        scale: stage.scale,
        size: [width, height],
        background: stage.background,
    };
    let frames: Vec<_> = (found.worst.saturating_sub(clock.fps)..=found.worst).collect();
    let mut guilty = vec![];
    for suspect in &suspects {
        let without = |frame: &u32| {
            let mut scene = base.at(clock.ms(*frame));
            scene.items[*suspect].node.visible = false;
            cells(&near, &scene)
        };
        let mut watch = Watch::new(kind, &near, clock.fps);
        let mut share: f32 = 0.;
        for batch in frames.chunks(workers()) {
            work.guard.cancelled()?;
            if work.guard.is_late() {
                return Ok((suspects, false));
            }
            for picture in spread(batch, &without)? {
                let Ok(picture) = picture else {
                    return Ok((suspects, false));
                };
                share = share.max(watch.step(&picture).map_or(0., |beat| beat.share));
            }
        }
        if share < found.share / 4. {
            guilty.push(*suspect);
        }
    }
    if guilty.is_empty() {
        return Ok((suspects, false));
    }
    Ok((guilty, true))
}

fn finding(
    work: &Work,
    stage: &Stage,
    clock: &Clock,
    kind: Kind,
    found: &Found,
    layers: &[usize],
    is_sure: bool,
) -> Finding {
    let scene = work.scene;
    let item = |index: usize| &scene.items[index];
    let count = found.turns.div_ceil(2);
    let is_warning = found.share > ALLOWED;
    let from_ms = (clock.ms(found.first) - 1000.).max(clock.start);
    let (to_ms, worst_ms) = (clock.ms(found.last), clock.ms(found.worst));
    let share = (found.share * 100.).clamp(1., 100.);
    let red = if kind == Kind::Red { "red " } else { "" };
    let mut detail = format!(
        "Between {} and {}, up to {share:.0}% of 341 × 256 units in {} flashes {red}more than 3 \
         times in one second. WCAG 2.3.1 allows that for up to 25%.",
        seconds(from_ms),
        seconds(to_ms),
        quoted(item(stage.roots[0])),
    );
    if !is_warning {
        detail.push_str(" It could be more where the design is shown larger.");
    }
    detail.push_str(match (is_sure, layers.len()) {
        (_, 0) => "",
        (true, 1) => " It comes from the layer below.",
        (true, _) => " Without any one of these layers it stops.",
        (false, _) => " These layers move there.",
    });
    Finding {
        issue: match kind {
            Kind::Light => Issue::Flashes,
            Kind::Red => Issue::RedFlashes,
        },
        is_warning,
        title: format!("{count} {red}flashes in one second"),
        detail,
        advice: "Slow it to 3 flashes in a second or fewer, make the change in brightness \
                 smaller, or make the flashing area smaller.",
        layers: layers
            .iter()
            .map(|index| Affected::new(item(*index), Role::Subject))
            .collect(),
        from_ms,
        to_ms,
        worst_ms,
        measured: Measured::Flashes {
            count,
            share: found.share,
            area: found.area,
        },
    }
}
