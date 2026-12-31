//! Matched motion in the player: its pictures are drawn a little ahead by a few threads, and the
//! newest one whose time has come shows.

use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant},
};

use ink_model::{Document, Motion};
use ink_scene::play::{Morph, Move, View};
use rune::Pixels;

use super::{Player, Viewport, trail};
use crate::link::Link;

/// Milliseconds between two pictures when drawing keeps up.
const TICK: f32 = 1000. / 60.;
/// Pictures that have to be ready before the time starts.
const FEW: usize = 3;
/// Progress that nobody can tell apart.
const SAME: f32 = 2e-4;
/// Seconds to wait for them at most.
const PATIENCE: f64 = 0.15;
/// Milliseconds that what showed before takes to fade.
const FADE: f32 = 120.;
const MOST_THREADS: usize = 6;
/// Bytes of pictures kept at a time, and how few of them that can be.
const MOST_BYTES: f32 = 400e6;
const LEAST_KEPT: usize = 12;
/// How long the clock of the window can stand still before a motion ends without it. A capture
/// stops the clock and then waits for the player.
const STILL: Duration = Duration::from_millis(100);

/// A transition and the part of it that plays, as progress from 0 to 1 and in either direction.
#[derive(Clone)]
pub struct Course {
    pub step: Move,
    pub span: [f32; 2],
}

impl Course {
    pub fn new(step: Move) -> Self {
        Self {
            step,
            span: [0., 1.],
        }
    }

    /// Back from this far to where it came from.
    pub fn turned(&self, from: f32) -> Self {
        Self {
            step: self.step.clone(),
            span: [from, 1. - self.span[1]],
        }
    }

    /// Whether it ends where the transition does.
    pub fn is_onward(&self) -> bool {
        self.span[1] >= 0.5
    }

    fn part(&self) -> f32 {
        (self.span[1] - self.span[0]).abs()
    }

    /// Milliseconds it takes.
    pub fn length(&self) -> f32 {
        match self.step.transition.kind {
            Motion::Instant => 0.,
            _ => self.step.transition.ms * self.part(),
        }
    }

    /// The progress after some milliseconds, already eased.
    pub fn at(&self, elapsed: f32) -> f32 {
        let [start, end] = self.span;
        if elapsed >= self.length() {
            return end;
        }
        let u = if self.step.transition.kind == Motion::Ink {
            elapsed / self.length()
        } else {
            self.step.progress(elapsed / self.part())
        };
        start + (end - start) * u
    }
}

/// A finished picture and its size in units of the screen.
#[derive(Clone)]
pub struct Still {
    pub pixels: Pixels,
    pub size: [f32; 2],
    /// Between two screens of different sizes, those sizes and how far it is from the first to the
    /// second. Such a picture has the screen at its top left and is clear around it. Others are a
    /// whole screen and lie in the middle.
    pub between: Option<([[f32; 2]; 2], f32)>,
}

/// Where a picture between two sizes begins on the stage, and the points per unit.
pub(super) fn between(viewport: Viewport, sizes: [[f32; 2]; 2], along: f32) -> ([f32; 2], f32) {
    let mix = |from: f32, to: f32| from + (to - from) * along;
    let [from, to] = sizes.map(|size| viewport.spot(size));
    let [first, last] = sizes.map(|size| viewport.ratio(size));
    let place = [0, 1].map(|axis| mix(from[axis], to[axis]));
    (place, mix(first, last))
}

#[derive(Clone)]
struct Cel {
    at: f32,
    still: Still,
}

/// What the threads and the window share.
struct Desk {
    course: Course,
    /// Milliseconds since it began to move, if it did.
    elapsed: Option<f32>,
    cels: Vec<Cel>,
    /// The progress of what is being drawn.
    drawing: Vec<f32>,
    /// Milliseconds that one picture takes.
    cost: f32,
    /// The most pictures to keep.
    room: usize,
    failed: bool,
    /// Nobody watches any more.
    closed: bool,
}

impl Desk {
    /// The times to have a picture for from now on. There are fewer when drawing can't keep up.
    fn plan(&self) -> impl Iterator<Item = f32> + use<> {
        let count = (self.course.length() / TICK).ceil() as usize;
        let apart = (self.cost / (TICK * threads() as f32)).ceil().max(1.) as usize;
        let soonest = self.elapsed.map_or(1, |elapsed| {
            ((elapsed + self.cost) / TICK).ceil().max(1.) as usize
        });
        let first = soonest.next_multiple_of(apart);
        (first..count).step_by(apart).map(|tick| tick as f32 * TICK)
    }

    /// Whether a picture is close enough to a time to stand for it.
    fn covers(&self, at: f32, time: f32) -> bool {
        let edges = [time - TICK / 2., time + TICK / 2.].map(|time| self.course.at(time.max(0.)));
        let [low, high] = [edges[0].min(edges[1]), edges[0].max(edges[1])];
        (low - SAME..=high + SAME).contains(&at)
    }

    fn is_drawn(&self, time: f32) -> bool {
        self.cels.iter().any(|cel| self.covers(cel.at, time))
    }

    /// Takes on the next picture that nobody draws yet, as its progress.
    fn next(&mut self) -> Option<f32> {
        let full = self.cels.len() + self.drawing.len() >= self.room;
        if full || self.failed || self.closed {
            return None;
        }
        let is_taken = |time: f32| self.drawing.iter().any(|at| self.covers(*at, time));
        let mut plan = self.plan();
        let time = plan.find(|time| !self.is_drawn(*time) && !is_taken(*time))?;
        let at = self.course.at(time);
        self.drawing.push(at);
        Some(at)
    }

    /// How far a progress is from another in the direction of the course.
    fn ahead(&self, at: f32, of: f32) -> f32 {
        if self.course.is_onward() {
            at - of
        } else {
            of - at
        }
    }

    /// Drops the oldest pictures that were shown, while the next ones need their place.
    fn trim(&mut self, showing: f32) {
        while self.cels.len() + self.drawing.len() + threads() > self.room {
            let behind = |cel: &Cel| self.ahead(showing, cel.at);
            let mut cels = self.cels.iter().enumerate();
            let first = cels.next().map(|(index, cel)| (index, behind(cel)));
            let oldest = cels.fold(first, |oldest, (index, cel)| {
                oldest
                    .filter(|(_, most)| *most >= behind(cel))
                    .or(Some((index, behind(cel))))
            });
            let Some((index, _)) = oldest.filter(|(_, behind)| *behind > 0.) else {
                return;
            };
            self.cels.swap_remove(index);
        }
    }
}

struct Film {
    document: Arc<Document>,
    /// The views at the start and the end of the transition. One that runs backwards leaves the
    /// second for the first.
    views: [Arc<View>; 2],
    /// Finding the pairs takes a moment, so the first thread does it.
    morph: OnceLock<Morph>,
    sweeps: Option<OnceLock<Vec<trail::Sweep>>>,
    backwards: bool,
    viewport: Viewport,
    desk: Mutex<Desk>,
}

impl Film {
    fn lock(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn picture(&self, morph: &Morph, at: f32) -> Result<Still, String> {
        let along = if self.backwards { 1. - at } else { at };
        let [from, to] = &self.views;
        let sizes = self.views.each_ref().map(|view| size(view));
        // As large as it shows, so that it is as sharp as the screens at both ends.
        let (_, ratio) = between(self.viewport, sizes, along);
        let picture = morph.frame(
            &self.document,
            from,
            to,
            along,
            ratio * self.viewport.display,
        )?;
        Ok(Still {
            pixels: Pixels::from_shared(picture.width, picture.height, picture.rgba),
            size: Morph::size(from, to, along),
            between: (sizes[0] != sizes[1]).then_some((sizes, along)),
        })
    }

    /// Draws one picture, and takes on the next.
    fn draw(&self, at: f32) -> Option<f32> {
        let [from, to] = &self.views;
        let morph = self
            .morph
            .get_or_init(|| Morph::new(&self.document, from, to));
        if let Some(sweeps) = &self.sweeps {
            sweeps.get_or_init(|| trail::prepare(morph, from, to));
        }
        let began = Instant::now();
        let still = self.picture(morph, at);
        let took = began.elapsed().as_secs_f32() * 1000.;
        let mut desk = self.lock();
        desk.drawing.retain(|other| *other != at);
        if desk.closed {
            return None;
        }
        match still {
            Ok(still) => desk.cels.push(Cel { at, still }),
            Err(_) => desk.failed = true,
        }
        desk.cost = if desk.cost > 0. {
            (desk.cost + took) / 2.
        } else {
            took
        };
        desk.next()
    }
}

fn size(view: &View) -> [f32; 2] {
    [view.slide().width, view.slide().height]
}

/// About half of the cores, so the rest of Ink keeps going.
fn threads() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| {
        let cores = thread::available_parallelism().map_or(2, |count| count.get());
        (cores / 2).clamp(1, MOST_THREADS)
    })
}

/// A matched motion on the stage. Dropping it frees its pictures.
pub struct Reel {
    film: Arc<Film>,
    showing: Option<Cel>,
    behind: f32,
    /// The time of the window when it last changed, and when that was.
    clock: (f64, Instant),
}

impl Reel {
    /// `views` are what the course leaves and where it goes.
    pub(super) fn new(
        document: Arc<Document>,
        views: [Arc<View>; 2],
        course: Course,
        viewport: Viewport,
        now: f64,
    ) -> Self {
        let backwards = course.step.reversed;
        let trails = course.step.from != course.step.to
            && crate::theme::ink().wet.is_some()
            && !crate::settings::reduced_motion();
        let mut views = views;
        if backwards {
            views.reverse();
        }
        let [first, last] = views.each_ref().map(|view| size(view));
        let scale = viewport.ratio(first).max(viewport.ratio(last)) * viewport.display;
        let area = first[0].max(last[0]) * first[1].max(last[1]);
        let bytes = area * scale * scale * 4.;
        let room = (MOST_BYTES / bytes.max(1.)) as usize;
        Self {
            film: Arc::new(Film {
                document,
                views,
                morph: OnceLock::new(),
                sweeps: trails.then(OnceLock::new),
                backwards,
                viewport,
                desk: Mutex::new(Desk {
                    course,
                    elapsed: None,
                    cels: vec![],
                    drawing: vec![],
                    cost: 0.,
                    room: room.max(LEAST_KEPT),
                    failed: false,
                    closed: false,
                }),
            }),
            showing: None,
            behind: 0.,
            clock: (now, Instant::now()),
        }
    }

    pub fn showing(&self) -> Option<&Still> {
        self.showing.as_ref().map(|cel| &cel.still)
    }

    /// The progress of the picture on show.
    pub fn progress(&self) -> Option<f32> {
        self.showing.as_ref().map(|cel| cel.at)
    }

    pub(super) fn trail(&self, player: &Player) -> Option<rune::El> {
        let sweeps = self.film.sweeps.as_ref()?.get()?;
        let phase = |at| if self.film.backwards { 1. - at } else { at };
        let at = phase(self.progress()?);
        let sizes = self.film.views.each_ref().map(|view| size(view));
        let (origin, scale) = between(player.viewport(), sizes, at);
        trail::draw(sweeps, origin, scale, at, phase(self.behind))
    }

    /// Plays another part of the same transition with the pictures that are there.
    pub fn turn(&mut self, course: Course) {
        let mut desk = self.film.lock();
        desk.course = course;
        desk.elapsed = Some(0.);
    }

    /// When to begin at the latest, for one that was asked for at some time.
    pub fn latest(asked: f64) -> f64 {
        asked + PATIENCE
    }

    /// Whether the first pictures are there.
    pub fn is_ready(&self) -> bool {
        let desk = self.film.lock();
        desk.plan().take(FEW).all(|time| desk.is_drawn(time))
    }

    /// Whether to go to the end at once, because a picture failed or the clock stands still.
    pub fn is_stuck(&mut self, now: f64) -> bool {
        if self.clock.0 != now {
            self.clock = (now, Instant::now());
        }
        self.clock.1.elapsed() > STILL || self.film.lock().failed
    }

    /// Shows the newest picture whose time has come. True when that is another one.
    pub fn show(&mut self, elapsed: f32) -> bool {
        let mut desk = self.film.lock();
        desk.elapsed = Some(elapsed);
        let now = desk.course.at(elapsed);
        let start = desk.course.span[0];
        let due = desk
            .cels
            .iter()
            .filter(|cel| desk.ahead(cel.at, start) >= 0. && desk.ahead(now, cel.at) >= 0.);
        let newest = due.max_by(|one, other| desk.ahead(one.at, other.at).total_cmp(&0.));
        let newer = newest.filter(|cel| {
            let showing = self.showing.as_ref();
            showing.is_none_or(|showing| desk.ahead(cel.at, showing.at) > 0.)
        });
        let newer = newer.cloned();
        let changed = newer.is_some();
        if changed && self.film.sweeps.is_some() {
            self.behind = desk
                .course
                .at((elapsed - 0.13 * desk.course.length()).max(0.));
        }
        self.showing = newer.or(self.showing.take());
        if let Some(showing) = &self.showing {
            desk.trim(showing.at);
        }
        changed
    }

    /// How much what showed before it still covers it.
    pub fn cover(&self, elapsed: f32) -> f32 {
        if self.showing.is_none() {
            return 1.;
        }
        let length = self.film.lock().course.length();
        (1. - elapsed / FADE.min(length / 2.).max(1.)).clamp(0., 1.)
    }

    /// Starts the threads that are missing. `crew` counts those of every reel, because the ones
    /// before can still be finishing a picture.
    pub fn hire(&self, crew: &Arc<()>, link: &Arc<Link>) {
        for _ in Arc::strong_count(crew) - 1..threads() {
            let Some(first) = self.film.lock().next() else {
                return;
            };
            let (film, crew, waker) = (self.film.clone(), crew.clone(), link.clone());
            let work = move || {
                let _crew = crew;
                let mut next = Some(first);
                while let Some(at) = next {
                    next = film.draw(at);
                    waker.wake();
                }
            };
            link.run(work, |_, (), _| {});
        }
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        let mut desk = self.film.lock();
        desk.closed = true;
        desk.cels.clear();
    }
}
