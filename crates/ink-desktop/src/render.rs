//! Keeps the artwork on the canvas as tiles, drawn off the UI thread.
//!
//! Tiles come in levels, one for each scale the canvas was drawn at. The target level is the one
//! that fits the camera. Where it has no tile yet, the nearest other level fills in, and an
//! overview of the whole page is behind them all, so moving fast shows soft artwork, not gaps.
//!
//! An edit draws only the tiles it changes, and shows them together once all of those in view are
//! ready.

mod pool;
mod tiles;

use std::{collections::HashMap, sync::Arc};

use ink_model::{Camera, Rect};
use ink_scene::Scene;
use rune::{Pixels, Tx};

use crate::{
    geometry::{View, intersects},
    link::Link,
};
use pool::{Drawn, Job, Outcome, Patch, Pool, Work};
use tiles::{Grid, Level, Picture, SIDE, TEXTURE, Tile, area, texels};

/// How long the zoom has to rest before the artwork is drawn at exactly that scale.
/// Layers that are compared within a frame.
const QUICK: usize = 2048;
const REFINE_DELAY: f64 = 0.08;
/// Zooming further than this from the target level starts a new one without waiting.
const STRETCH: std::ops::RangeInclusive<f32> = 0.7..=1.4;
/// How long after an edit the tiles out of view are brought up to date.
const CALM_DELAY: f64 = 0.2;
/// Seconds of movement to stay ahead of.
const AHEAD: f64 = 0.3;
/// The longest side of the overview, in tiles.
const OVERVIEW: f32 = 8.;
/// Finished tiles to take on in one frame, since each has to be copied to the GPU.
const MOST_ARRIVALS: usize = 16;
/// Updates closer together than this, in seconds, are for the same frame.
const SAME_FRAME: f64 = 0.004;
/// Tiles to keep beyond twice what the view holds: 32 MB of pictures.
const RESERVE: usize = 128;
const MOST_LEVELS: usize = 5;

/// A tile's level and its place there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    level: u32,
    at: [i32; 2],
}

/// Part of the canvas and the picture that fills it, in points.
pub struct Piece {
    pub key: String,
    pub pixels: Pixels,
    /// Stops above white, in a picture of the same size.
    pub gain: Option<Pixels>,
    pub place: [f32; 4],
    /// Where the whole picture would go, from the corner of `place`.
    pub picture: [f32; 4],
}

struct Source {
    scene: Arc<Scene>,
    generation: u64,
    /// Counts the scenes that were drawn, to tell which one a finished tile is from.
    step: u64,
    extent: Option<Rect>,
}

impl Source {
    fn new(scene: Arc<Scene>, generation: u64, step: u64) -> Self {
        Self {
            extent: scene.extent(),
            scene,
            generation,
            step,
        }
    }
}

enum Damage {
    Finding,
    Everything,
    Areas(Vec<Rect>),
}

impl Damage {
    fn hits(&self, scale: f32, at: [i32; 2]) -> bool {
        match self {
            Self::Finding => false,
            Self::Everything => true,
            Self::Areas(areas) => {
                let tile = area(scale, at);
                areas
                    .iter()
                    .any(|changed| intersects(softened(*changed, scale), tile))
            }
        }
    }
}

/// A changed area with the pixels its edges are smoothed into.
fn softened(area: Rect, scale: f32) -> Rect {
    let edge = 2. / scale;
    Rect {
        x: area.x - edge,
        y: area.y - edge,
        width: area.width + edge * 2.,
        height: area.height + edge * 2.,
    }
}

/// A newer scene whose tiles are not all ready to show.
struct Edit {
    source: Source,
    damage: Damage,
    ready: HashMap<Key, Option<Picture>>,
}

/// How fast the canvas moves, in pixels per second.
#[derive(Default)]
struct Motion {
    last: Option<(Camera, f64)>,
    speed: [f64; 2],
}

impl Motion {
    fn follow(&mut self, camera: Camera, scale: f32, now: f64) {
        let Some((before, at)) = self.last else {
            self.last = Some((camera, now));
            return;
        };
        let elapsed = now - at;
        if elapsed < SAME_FRAME {
            return;
        }
        self.last = Some((camera, now));
        if before.zoom != camera.zoom || elapsed > 0.1 {
            self.speed = [0.; 2];
            return;
        }
        let moved = [camera.x - before.x, camera.y - before.y];
        for (speed, moved) in self.speed.iter_mut().zip(moved) {
            let latest = f64::from(moved * scale) / elapsed;
            *speed += (latest - *speed) * 0.35;
        }
    }
}

pub struct Renderer {
    pool: Pool,
    source: Option<Source>,
    edit: Option<Edit>,
    levels: Vec<Level>,
    target: u32,
    overview: Option<u32>,
    next_level: u32,
    refine: Option<(f32, f64)>,
    calm: f64,
    motion: Motion,
    /// When a frame last took on tiles, and how many.
    arrivals: (f64, usize),
    clock: u64,
}

impl Renderer {
    pub fn new(link: Arc<Link>) -> Self {
        Self {
            pool: Pool::new(link),
            source: None,
            edit: None,
            levels: vec![],
            target: 0,
            overview: None,
            next_level: 1,
            refine: None,
            calm: 0.,
            motion: Motion::default(),
            arrivals: (0., 0),
            clock: 0,
        }
    }

    pub fn active(&self) -> bool {
        self.source.is_some()
    }

    /// Whether it still draws a newer scene, so that another one would have to wait.
    pub fn is_busy(&self) -> bool {
        self.edit.is_some()
    }

    /// Old revisions can own entire document trees.
    pub fn discard(&self, previous: impl Send + 'static) {
        self.pool.discard(previous);
    }

    /// Whether what is on screen is the newest artwork at the camera's own scale.
    pub fn ready(&self, view: View, generation: u64) -> bool {
        self.refine.is_none()
            && self.edit.is_none()
            && self
                .source
                .as_ref()
                .is_some_and(|source| source.generation == generation)
            && self
                .target()
                .zip(self.source.as_ref())
                .is_some_and(|(level, source)| {
                    Grid::new(view, level.scale).in_view().all(|at| {
                        level.tiles.contains_key(&at) || is_outside(source, level.scale, at)
                    })
                })
    }

    fn level(&self, id: u32) -> Option<&Level> {
        self.levels.iter().find(|level| level.id == id)
    }

    fn target(&self) -> Option<&Level> {
        self.level(self.target)
    }

    /// Takes in finished tiles and asks for the ones the camera needs. True when the canvas has to
    /// be put together again.
    pub fn update(
        &mut self,
        view: &mut View,
        scene: &Arc<Scene>,
        generation: u64,
        now: f64,
        tx: &mut Tx,
    ) -> Result<bool, String> {
        if view.size.iter().any(|side| *side <= 0.) {
            return Ok(false);
        }
        self.clock += 1;
        view.density = tx.scale();
        let mut changed = self.adopt(scene, generation, now);
        let arrived = self.collect(*view, now, tx);
        self.aim(view.camera.zoom * view.density, now, tx);
        let exact = self.refine.is_none();
        changed |= view.snapped != exact;
        view.snapped = exact;
        self.motion
            .follow(view.camera, view.camera.zoom * view.density, now);
        if self.commit(*view, now) {
            changed = true;
            // One that came in meanwhile has waited for this.
            self.adopt(scene, generation, now);
        }
        self.touch(*view);
        self.evict(*view);
        self.plan(*view, now, tx);
        arrived.map(|arrived| changed | arrived)
    }

    /// Notices a newer scene. One edit is finished before the next begins, so that a steady stream
    /// of them still shows.
    fn adopt(&mut self, scene: &Arc<Scene>, generation: u64, now: f64) -> bool {
        let Some(source) = &mut self.source else {
            self.source = Some(Source::new(scene.clone(), generation, 1));
            self.measure();
            return true;
        };
        if self.edit.is_some() || source.generation == generation {
            return false;
        }
        if Arc::ptr_eq(&source.scene, scene) {
            source.generation = generation;
            return false;
        }
        let next = Source::new(scene.clone(), generation, source.step + 1);
        // While a model is turned, waiting a frame for another thread shows more than comparing here.
        let is_quick = scene.items.len() <= QUICK;
        let damage = if is_quick && scene.is_hurried() {
            scene
                .damage(&source.scene)
                .map_or(Damage::Everything, Damage::Areas)
        } else {
            self.pool
                .compare(source.scene.clone(), scene.clone(), next.step);
            Damage::Finding
        };
        self.edit = Some(Edit {
            source: next,
            damage,
            ready: HashMap::new(),
        });
        self.calm = now + CALM_DELAY;
        false
    }

    /// Picks the overview's scale, unless the one there still suits the page.
    fn measure(&mut self) {
        let extent = self.source.as_ref().and_then(|source| source.extent);
        let Some(extent) = extent else { return };
        let longest = extent.width.max(extent.height).max(1.);
        let scale = (OVERVIEW * SIDE as f32 / longest).min(1.);
        if let Some(level) = self.overview.and_then(|id| self.level(id)) {
            if (0.6..=1.5).contains(&(level.scale / scale)) {
                return;
            }
            let id = level.id;
            if id != self.target {
                self.levels.retain(|level| level.id != id);
            }
        }
        self.overview = Some(self.add_level(scale));
    }

    fn add_level(&mut self, scale: f32) -> u32 {
        if let Some(level) = self.levels.iter().find(|level| level.scale == scale) {
            return level.id;
        }
        let id = self.next_level;
        self.next_level += 1;
        self.levels.push(Level::new(id, scale, self.clock));
        id
    }

    fn collect(&mut self, view: View, now: f64, tx: &mut Tx) -> Result<bool, String> {
        if now - self.arrivals.0 >= SAME_FRAME {
            self.arrivals = (now, 0);
        }
        let (done, more) = self.pool.take(MOST_ARRIVALS - self.arrivals.1);
        self.arrivals.1 += done.len();
        if more {
            tx.wake_at(self.arrivals.0 + SAME_FRAME);
        }
        let mut changed = false;
        let mut failure = None;
        for Drawn { step, outcome } in done {
            let (key, picture) = match outcome {
                Outcome::Damage(areas) => {
                    if let Some(edit) = self.edit.as_mut().filter(|edit| edit.source.step == step) {
                        edit.damage = areas.map_or(Damage::Everything, Damage::Areas);
                    }
                    continue;
                }
                Outcome::Tile(key, picture) => (key, picture),
            };
            let picture = picture.unwrap_or_else(|error| {
                failure = Some(error);
                None
            });
            let Some(level) = self.levels.iter_mut().find(|level| level.id == key.level) else {
                continue;
            };
            let editing = self.edit.as_mut().filter(|edit| edit.source.step == step);
            if let Some(edit) = editing {
                if edit.damage.hits(level.scale, key.at) {
                    edit.ready.insert(key, picture);
                    continue;
                }
            } else if self
                .source
                .as_ref()
                .is_none_or(|source| source.step != step)
            {
                continue;
            }
            changed |= Grid::new(view, level.scale).shows(key.at);
            level.tiles.insert(key.at, Tile::new(picture, self.clock));
        }
        failure.map_or(Ok(changed), Err)
    }

    /// Chooses the level to draw. While the zoom changes, a level that is near enough is stretched.
    fn aim(&mut self, scale: f32, now: f64, tx: &mut Tx) {
        let current = self.target().map(|level| level.scale);
        if current == Some(scale) {
            self.refine = None;
            return;
        }
        if current.is_some_and(|current| STRETCH.contains(&(scale / current))) {
            let due = match self.refine {
                Some((pending, due)) if pending == scale => due,
                _ => now + REFINE_DELAY,
            };
            if now < due {
                self.refine = Some((scale, due));
                tx.wake_at(due);
                return;
            }
        }
        self.refine = None;
        self.target = self.add_level(scale);
        while self.levels.len() > MOST_LEVELS {
            let kept = [Some(self.target), self.overview];
            let oldest = (0..self.levels.len())
                .filter(|index| !kept.contains(&Some(self.levels[*index].id)))
                .min_by_key(|index| {
                    let level = &self.levels[*index];
                    (!level.tiles.is_empty(), level.used)
                });
            let Some(oldest) = oldest else { break };
            let level = self.levels.swap_remove(oldest);
            self.pool.discard(level.tiles);
        }
    }

    /// Shows an edit once everything it changes in view is drawn.
    fn commit(&mut self, view: View, now: f64) -> bool {
        let Some(edit) = &self.edit else { return false };
        let waiting = match &edit.damage {
            Damage::Finding => true,
            damage => self.target().is_none_or(|level| {
                Grid::new(view, level.scale).in_view().any(|at| {
                    let key = Key {
                        level: level.id,
                        at,
                    };
                    damage.hits(level.scale, at)
                        && !edit.ready.contains_key(&key)
                        && !is_outside(&edit.source, level.scale, at)
                })
            }),
        };
        if waiting {
            return false;
        }
        let Some(edit) = self.edit.take() else {
            return false;
        };
        for level in &mut self.levels {
            let scale = level.scale;
            level.tiles.retain(|at, _| !edit.damage.hits(scale, *at));
        }
        for (key, picture) in edit.ready {
            if let Some(level) = self.levels.iter_mut().find(|level| level.id == key.level) {
                level.tiles.insert(key.at, Tile::new(picture, self.clock));
            }
        }
        let old = self.source.replace(edit.source);
        self.pool.discard(old.map(|source| source.scene));
        self.calm = now + CALM_DELAY;
        self.measure();
        true
    }

    /// Remembers which tiles are on screen.
    fn touch(&mut self, view: View) {
        let mut shown = vec![];
        self.walk(view, &mut |found| {
            if let Found::Tile { level, at, .. } = found {
                shown.push((level.id, at));
            }
        });
        for (id, at) in shown {
            if let Some(level) = self.levels.iter_mut().find(|level| level.id == id) {
                level.used = self.clock;
                if let Some(tile) = level.tiles.get_mut(&at) {
                    tile.used = self.clock;
                }
            }
        }
    }

    /// Drops the pictures that were on screen longest ago when there are too many.
    fn evict(&mut self, view: View) {
        let Some(target) = self.target() else { return };
        let limit = Grid::new(view, target.scale).in_view().count() * 2 + RESERVE;
        let held = |level: &Level| {
            level
                .tiles
                .values()
                .filter(|tile| tile.picture.is_some())
                .count()
        };
        let count: usize = self.levels.iter().map(held).sum();
        if count <= limit {
            return;
        }
        let mut old: Vec<(u64, Key)> = self
            .levels
            .iter()
            .filter(|level| Some(level.id) != self.overview)
            .flat_map(|level| {
                level
                    .tiles
                    .iter()
                    .filter(|(_, tile)| tile.picture.is_some() && tile.used != self.clock)
                    .map(|(at, tile)| {
                        (
                            tile.used,
                            Key {
                                level: level.id,
                                at: *at,
                            },
                        )
                    })
            })
            .collect();
        old.sort_unstable_by_key(|(used, key)| (*used, key.level, key.at));
        let mut dropped = vec![];
        for (_, key) in old.into_iter().take(count - limit) {
            if let Some(level) = self.levels.iter_mut().find(|level| level.id == key.level) {
                dropped.extend(level.tiles.remove(&key.at));
            }
        }
        self.pool.discard(dropped);
    }

    /// Replaces the list of tiles to draw with what this view needs, most urgent first.
    fn plan(&mut self, view: View, now: f64, tx: &mut Tx) {
        let (Some(shown), Some(target)) = (&self.source, self.target()) else {
            return;
        };
        let edit = self
            .edit
            .as_ref()
            .filter(|edit| !matches!(edit.damage, Damage::Finding));
        let source = edit.map_or(shown, |edit| &edit.source);
        let mut jobs: Vec<Job> = vec![];
        let mut ask = |level: &Level, places: &mut dyn Iterator<Item = [i32; 2]>| {
            for at in places {
                let key = Key {
                    level: level.id,
                    at,
                };
                let damaged = edit.filter(|edit| edit.damage.hits(level.scale, at));
                let has = match damaged {
                    Some(edit) => edit.ready.contains_key(&key),
                    None => level.tiles.contains_key(&at),
                };
                if has
                    || is_outside(source, level.scale, at)
                    || jobs.iter().any(|job| job.is_for(key))
                {
                    continue;
                }
                jobs.push(Job {
                    scene: source.scene.clone(),
                    step: source.step,
                    work: Work::Tile {
                        key,
                        scale: level.scale,
                        patch: damaged.and_then(|edit| patch(edit, level, at)),
                    },
                });
            }
        };

        let grid = Grid::new(view, target.scale);
        ask(
            target,
            &mut grid.from_middle(grid.range([0.; 4])).into_iter(),
        );
        let calm = now >= self.calm && self.edit.is_none();
        if !calm && self.edit.is_none() {
            tx.wake_at(self.calm);
        }
        if calm
            && let Some(level) = self.overview.and_then(|id| self.level(id))
            && level.scale < target.scale * STRETCH.start()
            && let Some(extent) = source.extent
        {
            let all = tiles::covering(level.scale, extent);
            ask(level, &mut all.into_iter());
        }
        if self.refine.is_none() {
            let [x, y] = self.motion.speed.map(|speed| speed * AHEAD);
            let ahead = [(-x).max(0.), (-y).max(0.), x.max(0.), y.max(0.)];
            ask(target, &mut grid.from_middle(grid.range(ahead)).into_iter());
            if calm {
                let ring = ahead.map(|side| side.max(f64::from(SIDE)));
                ask(target, &mut grid.from_middle(grid.range(ring)).into_iter());
            }
        }
        self.pool.replace(jobs);
    }

    /// The artwork for a view.
    pub fn pieces(&self, view: View) -> Vec<Piece> {
        let mut out = vec![];
        self.walk(view, &mut |found| {
            let Found::Tile {
                level,
                at,
                picture: Some(picture),
                place: [left, top, right, bottom],
            } = found
            else {
                return;
            };
            let grid = Grid::new(view, level.scale);
            let points = |pixels: f64| (pixels / f64::from(view.density)) as f32;
            let [x, y, side] = grid.picture(at);
            out.push(Piece {
                key: format!("{}/{}/{}/{left}/{top}", level.id, at[0], at[1]),
                pixels: picture.pixels.clone(),
                gain: picture.gain.clone(),
                place: [left, top, right - left, bottom - top].map(|side| points(side as f64)),
                picture: [x - left as f64, y - top as f64, side, side].map(points),
            });
        });
        out
    }

    /// Visits what fills each part of the view.
    fn walk<'a>(&'a self, view: View, visit: &mut dyn FnMut(Found<'a>)) {
        let Some(target) = self.target() else { return };
        let apart = |level: &Level| (level.scale / target.scale).log2().abs();
        let mut levels: Vec<&Level> = self.levels.iter().collect();
        levels.sort_by(|a, b| apart(a).total_cmp(&apart(b)));
        let whole = [view.size[0], view.size[1]]
            .map(|side| (f64::from(side) * f64::from(view.density)).ceil() as i64);
        self.fill(view, [0, 0, whole[0], whole[1]], &levels, visit);
    }

    fn fill<'a>(
        &'a self,
        view: View,
        part: [i64; 4],
        levels: &[&'a Level],
        visit: &mut dyn FnMut(Found<'a>),
    ) {
        let Some((level, rest)) = levels.split_first() else {
            return visit(Found::Gap);
        };
        let grid = Grid::new(view, level.scale);
        // Tiny tiles of a much finer level would take too many to fill anything.
        if level.tiles.is_empty()
            || (level.id != self.target && grid.step() < f64::from(SIDE) * 0.4)
        {
            return self.fill(view, part, rest, visit);
        }
        for at in grid.touching(part) {
            let Some(place) = grid.within(at, part) else {
                continue;
            };
            match level.tiles.get(&at) {
                Some(tile) => visit(Found::Tile {
                    level,
                    at,
                    picture: tile.picture.as_ref(),
                    place,
                }),
                None => self.fill(view, place, rest, visit),
            }
        }
    }
}

enum Found<'a> {
    Tile {
        level: &'a Level,
        at: [i32; 2],
        picture: Option<&'a Picture>,
        /// Left, top, right and bottom in device pixels.
        place: [i64; 4],
    },
    Gap,
}

fn is_outside(source: &Source, scale: f32, at: [i32; 2]) -> bool {
    source
        .extent
        .is_none_or(|extent| !intersects(softened(extent, scale), area(scale, at)))
}

/// The part of a tile an edit changes, when the rest can be kept.
fn patch(edit: &Edit, level: &Level, at: [i32; 2]) -> Option<Patch> {
    let Damage::Areas(areas) = &edit.damage else {
        return None;
    };
    let tile = level.tiles.get(&at)?;
    let part = areas
        .iter()
        .filter_map(|area| texels(level.scale, at, softened(*area, level.scale)))
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })?;
    let covered = (part[2] - part[0]) * (part[3] - part[1]);
    (covered < TEXTURE * TEXTURE * 3 / 4).then(|| Patch {
        onto: tile.picture.clone(),
        part,
    })
}
