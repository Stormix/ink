//! What agents just read or changed, shown on the canvas for a moment.
//!
//! These marks follow a finished read or a commit. They never enter the document or its exports.

mod arrival;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use ink_model::{Document, Point};
use ink_owner::Reading;
use rune::{
    Color, Easing, El, LineCap, LineJoin, LiveShape, Shape, ShapeGradient, StrokeStyle, Tx,
};

use super::{layer_corners, line};
use crate::{
    canvas::beside,
    settings::{self, t},
    state::{HUMAN, Ink},
    theme::{ink, opposite},
};

// Seconds.
const FADE_IN: f64 = 0.14;
const FADE_OUT: f64 = 0.24;
/// How long a read stays visible.
const READ_SHOWN: f64 = 1.7;
/// The band's way across everything one read covers, however much that is.
const SWEEP: f64 = 0.85;
/// Reading the same layers again within this time sends no other band.
const QUIET: f64 = 6.;
/// How long an edit stays marked.
const EDIT_SHOWN: f64 = 3.;
const TRACE: f64 = 0.52;
const STAGGER: f64 = 0.045;
/// Later layers of one edit land together, so a large edit takes no longer than this many.
const STAGGERED: usize = 6;
const WASH: f64 = 0.8;
/// An agent that checks its own edit does so after the edit has landed on screen.
const LANDING: f64 = TRACE + STAGGER * STAGGERED as f64;

const SWEEP_EASE: Easing = Easing::cubic(0.4, 0., 0.4, 1.);

const BAND: f32 = 0.24;
const TINT: f32 = 0.16;
const HALO: f32 = 0.35;

/// How many layers of one edit are marked. Marking hundreds would hide the artwork.
const EDIT_LAYERS: usize = 64;
/// With more layers than this, a read is shown on the top-level layers they are in.
const READ_LAYERS: usize = 24;

/// The latest activity of each agent on the open tab.
#[derive(Default)]
pub struct Activity {
    /// The tab the rest belongs to.
    tab: Option<u64>,
    revision: u64,
    /// How many reads the owner had reported.
    read: u64,
    /// The document before the next change, to tell new layers from edited ones.
    known: Option<Arc<Document>>,
    /// Only creations witnessed on this tab. The slot belongs to that edit.
    pub authors: HashMap<String, (String, String, usize)>,
    looks: Vec<Look>,
    edits: Vec<Edit>,
    /// What the names on the canvas say, by session.
    said: Vec<(String, String)>,
    /// Changes every frame without building the canvas again.
    pub marks: LiveShape,
}

struct Look {
    session: String,
    page: String,
    layers: Vec<String>,
    /// Top and bottom of what the band crosses, in document pixels.
    rows: [f32; 2],
    from: f64,
    swept: f64,
    until: f64,
}

struct Edit {
    session: String,
    label: String,
    page: String,
    /// New layers, in reading order.
    landed: Vec<String>,
    changed: Vec<String>,
    arrivals: Vec<arrival::Arrival>,
    from: f64,
    until: f64,
}

impl Edit {
    fn settled(&self, fallback: f64) -> f64 {
        self.arrivals
            .iter()
            .map(arrival::Arrival::end)
            .reduce(f64::max)
            .unwrap_or(self.from + fallback)
    }
}

/// Fades in after `from` and out before `until`.
fn strength(from: f64, until: f64, now: f64) -> f32 {
    let enter = (now - from) / FADE_IN;
    let leave = (until - now) / FADE_OUT;
    enter.min(leave).clamp(0., 1.) as f32
}

/// Fades out what gives way to something newer.
fn leave(until: &mut f64, from: f64, now: f64) {
    *until = until.min(if from > now { now } else { now + FADE_OUT });
}

fn progress(from: f64, length: f64, now: f64) -> f32 {
    ((now - from) / length).clamp(0., 1.) as f32
}

/// Takes in what agents read and changed since the last call. True when a name on the canvas has
/// to say something else.
pub fn poll(s: &mut Ink, now: f64) -> bool {
    let (read, readings) = s.owner.readings_since(s.ext.activity.read);
    let (revision, full) = (s.revision(), s.full().clone());
    let activity = &mut s.ext.activity;
    if activity.tab != Some(s.tab_id) {
        // What happened while the tab was in the background is in its history.
        let quiet = activity.said.is_empty();
        *activity = Activity {
            tab: Some(s.tab_id),
            revision,
            read,
            known: Some(full),
            marks: activity.marks.clone(),
            ..Activity::default()
        };
        return !quiet;
    }
    activity.read = read;
    let seen = std::mem::replace(&mut activity.revision, revision);
    let known = activity.known.replace(full);

    let edits = edits(s, seen, known.as_deref(), now);
    if seen != revision {
        let current = s.full().clone();
        let authors = &mut s.ext.activity.authors;
        authors.retain(|id, _| current.nodes.contains_key(id));
        if revision == seen + 1
            && let Some(previous) = known.as_ref()
            && let Some(change) = s.changes.iter().find(|c| c.revision == revision)
            && let Some(slot) = s.colors.slot(&change.author)
            && let Some(name) = s.names.get(&change.author)
        {
            for id in &change.affected {
                if !previous.nodes.contains_key(id)
                    && current
                        .nodes
                        .get(id)
                        .is_some_and(crate::edit::is_open_frame)
                {
                    authors.insert(id.clone(), (change.author.clone(), name.clone(), slot));
                }
            }
        }
        s.renderer.discard(known);
    }
    let looks = looks(s, &readings, seen);
    let wet = ink().wet.is_some();
    let still = wet && settings::reduced_motion();
    let activity = &mut s.ext.activity;
    for edit in edits {
        for old in activity
            .edits
            .iter_mut()
            .filter(|old| old.session == edit.session)
        {
            leave(&mut old.until, old.from, now);
        }
        for look in activity
            .looks
            .iter_mut()
            .filter(|look| look.session == edit.session)
        {
            leave(&mut look.until, look.from, now);
        }
        activity.edits.push(edit);
    }
    for look in looks {
        activity.look(look, now, still);
    }
    activity.edits.retain(|edit| now < edit.until);
    for edit in &mut activity.edits {
        if !wet || still || edit.page != s.page_id {
            edit.arrivals.clear();
        }
    }
    activity
        .looks
        .retain(|look| now < look.until.max(look.swept + QUIET));

    let said = activity.said(now);
    let changed = said != activity.said;
    activity.said = said;
    changed
}

impl Activity {
    pub fn row(&self, id: &str, width: f32, height: f32) -> Option<El> {
        self.edits
            .iter()
            .rev()
            .flat_map(|edit| &edit.arrivals)
            .find(|arrival| arrival.id == id)
            .map(|arrival| arrival.row(width, height))
    }

    fn look(&mut self, mut look: Look, now: f64, still: bool) {
        let edits = self.edits.iter();
        let landed = edits
            .filter(|edit| !still && edit.session == look.session && edit.until > now + FADE_OUT)
            .map(|edit| edit.settled(LANDING));
        let start = landed.fold(now, f64::max);
        let again = self.looks.iter().position(|old| {
            old.session == look.session
                && old.page == look.page
                && old.layers == look.layers
                && now < old.swept + QUIET
        });
        let mut shown = 0.;
        if let Some(index) = again {
            let old = self.looks.remove(index);
            shown = f64::from(strength(old.from, old.until, now));
            look.swept = old.swept;
        } else {
            look.swept = start;
        }
        for old in self
            .looks
            .iter_mut()
            .filter(|old| old.session == look.session)
        {
            leave(&mut old.until, old.from, now);
        }
        // A repeated read keeps its current strength.
        look.from = if shown > 0. {
            now - shown * FADE_IN
        } else {
            start
        };
        look.until = start + READ_SHOWN;
        self.looks.push(look);
    }

    /// What each agent does now. Something it finished does not come back after what followed it.
    fn said(&self, now: f64) -> Vec<(String, String)> {
        let edits = self.edits.iter();
        let edits = edits.map(|edit| (edit.from, edit.until, &edit.session, edit.label.as_str()));
        let looks = self.looks.iter();
        let looks = looks.map(|look| (look.from, look.until, &look.session, "Reading"));
        let mut begun: Vec<_> = edits
            .chain(looks)
            .filter(|(from, ..)| *from <= now)
            .collect();
        begun.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut latest = HashSet::new();
        begun
            .into_iter()
            .filter(|(_, _, session, _)| latest.insert(*session))
            .filter(|(_, until, _, what)| now < until - FADE_OUT && !what.is_empty())
            .map(|(_, _, session, what)| (session.clone(), t(what).to_string()))
            .collect()
    }

    pub fn action(&self, session: &str) -> Option<&str> {
        self.said
            .iter()
            .find(|(who, _)| who == session)
            .map(|(_, what)| what.as_str())
    }

    pub fn working_on(&self, s: &Ink, session: &str, frame: &str) -> bool {
        self.action(session).is_some()
            && self.edits.iter().any(|edit| {
                edit.session == session
                    && edit.page == s.page_id
                    && edit
                        .landed
                        .iter()
                        .chain(&edit.changed)
                        .any(|id| s.shown().ancestry(id).last() == Some(frame))
            })
    }

    /// When the marks next look different. `now` while something moves.
    fn next(&self, now: f64) -> f64 {
        if ink().wet.is_some() && settings::reduced_motion() {
            let looks = self.looks.iter().map(|look| (look.from, look.until));
            let edits = self.edits.iter().map(|edit| (edit.from, edit.until));
            return looks
                .chain(edits)
                .flat_map(|(from, until)| [from, until - FADE_OUT, until])
                .filter(|at| *at > now)
                .fold(f64::INFINITY, f64::min);
        }
        let looks = self.looks.iter().flat_map(|look| {
            [
                (look.from, look.from + FADE_IN),
                (look.swept, look.swept + SWEEP),
                (look.until - FADE_OUT, look.until),
            ]
        });
        let edits = self.edits.iter().flat_map(|edit| {
            let end = edit.settled(LANDING.max(WASH + FADE_IN));
            [
                (edit.from, end.min(edit.until)),
                (edit.until - FADE_OUT, edit.until),
            ]
        });
        looks
            .chain(edits)
            .filter(|(_, end)| now < *end)
            .map(|(start, _)| start.max(now))
            .fold(f64::INFINITY, f64::min)
    }
}

/// What agents changed since the revision `seen`, one entry for each of them.
fn edits(s: &Ink, seen: u64, known: Option<&Document>, now: f64) -> Vec<Edit> {
    let mut batches: Vec<(&ink_model::Change, Vec<String>)> = vec![];
    let by_agents = s.changes.iter().filter(|change| {
        change.revision > seen && change.author != HUMAN && s.names.contains_key(&change.author)
    });
    for change in by_agents {
        let earlier = batches
            .iter_mut()
            .find(|(of, _)| of.author == change.author && of.page_id == change.page_id);
        match earlier {
            Some((latest, ids)) => {
                *latest = change;
                ids.extend(change.affected.iter().cloned());
            }
            None => batches.push((change, change.affected.clone())),
        }
    }
    batches
        .into_iter()
        .map(|(change, ids)| {
            let is_new = |id: &String| known.is_some_and(|known| !known.nodes.contains_key(id));
            let (new, old): (Vec<_>, Vec<_>) = ids.into_iter().partition(is_new);
            let shown = s.shown();
            let mut landed = outermost(s, &new);
            landed.truncate(EDIT_LAYERS);
            let place = |id: &String| {
                let bounds = shown.item(id).map(|item| item.bounds);
                bounds.map_or([0.; 2], |bounds| [bounds.y, bounds.x])
            };
            landed.sort_by(|a, b| {
                let ([ay, ax], [by, bx]) = (place(a), place(b));
                ay.total_cmp(&by).then(ax.total_cmp(&bx))
            });
            // A frame that only made room for new content is not what to look at.
            let around: HashSet<&str> = landed.iter().flat_map(|id| shown.ancestry(id)).collect();
            let mut changed = outermost(s, &old);
            changed.retain(|id| !around.contains(id.as_str()));
            changed.truncate(EDIT_LAYERS);
            let arrivals = if !new.is_empty() && ink().wet.is_some() && !settings::reduced_motion()
            {
                arrival::sequence(s, &new, s.colors.pair(&change.author), now)
            } else {
                vec![]
            };
            Edit {
                session: change.author.clone(),
                label: change.label.clone(),
                page: change.page_id.clone(),
                landed,
                changed,
                arrivals,
                from: now,
                until: now + EDIT_SHOWN,
            }
        })
        .collect()
}

/// What agents read on this page, one entry for each of them.
fn looks(s: &Ink, readings: &[Reading], seen: u64) -> Vec<Look> {
    let edited = |reading: &Reading| {
        let mut later = s.changes.iter().filter(|change| change.revision > seen);
        later.any(|change| change.author == reading.session && change.revision > reading.revision)
    };
    let mut read: Vec<(&str, Vec<String>)> = vec![];
    for reading in readings {
        if reading.page_id != s.page_id || edited(reading) {
            continue;
        }
        match read.iter_mut().find(|(who, _)| *who == reading.session) {
            Some((_, ids)) => ids.extend(reading.layers.iter().cloned()),
            None => read.push((&reading.session, reading.layers.clone())),
        }
    }
    read.into_iter()
        .filter_map(|(session, ids)| {
            let layers = gather(s, &ids);
            Some(Look {
                session: session.to_owned(),
                page: s.page_id.clone(),
                rows: rows(s, &layers)?,
                layers,
                from: 0.,
                swept: 0.,
                until: 0.,
            })
        })
        .collect()
}

/// The visible layers that no other layer in `ids` contains.
fn outermost(s: &Ink, ids: &[String]) -> Vec<String> {
    let shown = s.shown();
    let all: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut kept = HashSet::new();
    ids.iter()
        .filter(|id| shown.item(id).is_some_and(|item| item.visible))
        .filter(|id| !shown.ancestry(id).skip(1).any(|above| all.contains(above)))
        .filter(|id| kept.insert(id.as_str()))
        .cloned()
        .collect()
}

/// The layers a read is shown on.
fn gather(s: &Ink, ids: &[String]) -> Vec<String> {
    let layers = outermost(s, ids);
    if layers.len() <= READ_LAYERS {
        return layers;
    }
    let shown = s.shown();
    let tops = layers.iter().filter_map(|id| shown.ancestry(id).last());
    let mut layers = outermost(s, &tops.map(str::to_owned).collect::<Vec<_>>());
    layers.truncate(READ_LAYERS);
    layers
}

/// Top and bottom of the layers, or of the part in view when there is one.
fn rows(s: &Ink, layers: &[String]) -> Option<[f32; 2]> {
    let area = s.bounds(layers)?;
    let rows = [area.y, area.y + area.height];
    let [width, height] = s.view.size;
    let (first, last) = (s.view.to_world([0., 0.]), s.view.to_world([width, height]));
    let seen = [rows[0].max(first.y), rows[1].min(last.y)];
    Some(if seen[0] < seen[1] { seen } else { rows })
}

/// Draws the marks for this frame and asks for the next one while something moves.
pub fn paint(s: &Ink, now: f64, tx: &mut Tx) {
    s.ext.activity.marks.set(marks(s, now));
    let next = s.ext.activity.next(now);
    if next <= now {
        tx.wake_after(Duration::ZERO);
    } else {
        tx.wake_at(next);
    }
}

fn marks(s: &Ink, now: f64) -> Shape {
    let still = settings::reduced_motion();
    let wet = ink().wet.is_some();
    let activity = &s.ext.activity;
    let mut shape = Shape::new();

    let mut occupied = HashMap::new();
    for other in beside(s) {
        let pair = s.colors.pair(&other.session);
        let shown = s.shown();
        let root = other
            .selection
            .first()
            .map(String::as_str)
            .or_else(|| {
                shown
                    .scene
                    .hit(other.cursor?)
                    .map(|item| item.node.id.as_str())
            })
            .and_then(|id| shown.ancestry(id).last());
        if let Some(id) = root
            && shown
                .node(id)
                .is_some_and(|node| node.visible && crate::edit::is_open_frame(node))
            && let Some(points) = on_screen(s, id)
        {
            let gap = occupied
                .entry(id)
                .or_insert(if s.selection.iter().any(|own| own == id) {
                    10.
                } else {
                    5.
                });
            let [a, b, c, d] = brackets(points, *gap);
            *gap += 5.;
            shape = sides(shape, [a.to_vec(), b.to_vec()], 2., pair, 1.);
            shape = sides(shape, [d.to_vec(), c.to_vec()], 2., pair, 1.);
        }
        let landing = activity.edits.iter().any(|edit| {
            edit.session == other.session && edit.page == s.page_id && now < edit.from + LANDING
        });
        if wet || !landing {
            for id in outermost(s, &other.selection) {
                if wet
                    && root == Some(id.as_str())
                    && shown.node(&id).is_some_and(crate::edit::is_open_frame)
                {
                    continue;
                }
                if let Some(points) = on_screen(s, &id) {
                    if wet {
                        let [a, b, c, d] = brackets(points, 4.);
                        shape = sides(shape, [a.to_vec(), b.to_vec()], 2., pair, 1.);
                        shape = sides(shape, [d.to_vec(), c.to_vec()], 2., pair, 1.);
                    } else {
                        shape = frame(shape, points, 1.5, pair, 1.);
                    }
                }
            }
        }
    }

    for look in activity
        .looks
        .iter()
        .filter(|look| look.page == s.page_id && look.from <= now && now < look.until)
    {
        shape = read(s, shape, look, now, still, wet);
    }

    for edit in activity.edits.iter().filter(|edit| edit.page == s.page_id) {
        let pair = s.colors.pair(&edit.session);
        let shown = if wet && still {
            1.
        } else {
            strength(edit.from, edit.until, now)
        };
        for id in &edit.changed {
            if let Some(points) = on_screen(s, id) {
                shape = shape.stroke_styled(points, true, 6., style(), pair[0].alpha(HALO * shown));
                shape = if wet {
                    arrival::outline(shape, points, pair, shown)
                } else {
                    frame(shape, points, 1.5, pair, shown)
                };
            }
        }
        if !edit.arrivals.is_empty() && wet && !still {
            shape = arrival::paint(s, shape, edit, now);
            continue;
        }
        for (index, id) in edit.landed.iter().enumerate() {
            let Some(points) = on_screen(s, id) else {
                continue;
            };
            if wet && still {
                shape = arrival::outline(shape, points, pair, 1.);
                continue;
            }
            let step = if still { 0 } else { index.min(STAGGERED) };
            let from = edit.from + STAGGER * step as f64;
            shape = land(shape, points, pair, [from, edit.until, now], still);
        }
    }
    shape
}

fn style() -> StrokeStyle {
    StrokeStyle::new()
        .with_cap(LineCap::Square)
        .with_join(LineJoin::Miter)
}

fn frame(
    shape: Shape,
    [a, b, c, d]: [[f32; 2]; 4],
    width: f32,
    pair: [Color; 2],
    shown: f32,
) -> Shape {
    sides(
        shape,
        [[d, a, b].to_vec(), [b, c, d].to_vec()],
        width,
        pair,
        shown,
    )
}

// Draw both casings first, so an edge never cuts across the adjoining color.
fn sides(
    mut shape: Shape,
    strokes: [Vec<[f32; 2]>; 2],
    width: f32,
    pair: [Color; 2],
    shown: f32,
) -> Shape {
    for (stroke, color) in strokes.iter().zip(pair) {
        shape = shape.stroke_styled(
            stroke.clone(),
            false,
            width + 2.,
            style(),
            opposite(color).alpha(shown),
        );
    }
    for (stroke, color) in strokes.into_iter().zip(pair) {
        shape = shape.stroke_styled(stroke, false, width, style(), color.alpha(shown));
    }
    shape
}

fn read(s: &Ink, mut shape: Shape, look: &Look, now: f64, still: bool, wet: bool) -> Shape {
    let [color, end] = s.colors.pair(&look.session);
    let shown = if wet && still {
        1.
    } else {
        strength(look.from, look.until, now)
    };
    let quads: Vec<_> = look
        .layers
        .iter()
        .filter_map(|id| on_screen(s, id))
        .collect();

    if still {
        for quad in &quads {
            shape = shape.fill(quad.to_vec(), color.alpha(TINT / 2. * shown));
        }
    } else if (look.swept..look.swept + SWEEP).contains(&now) {
        let [top, bottom] = look.rows.map(|y| s.view.to_screen(Point { x: 0., y })[1]);
        let depth = ((bottom - top) * 0.4).clamp(32., 180.);
        let along = SWEEP_EASE.eval(progress(look.swept, SWEEP, now));
        let head = top + (bottom - top + depth) * along;
        let tail = head - depth;
        // The two ends are stops of their own because the layers cut the band anywhere.
        let stops = [
            (0., color.alpha(0.)),
            (0.7, color.alpha(BAND * 0.45 * shown)),
            (1., end.alpha(BAND * shown)),
        ];
        for quad in &quads {
            let part = between(quad, tail, head);
            if part.len() > 2 {
                let band = ShapeGradient::linear([0., tail], [0., head], stops);
                shape = shape.fill_gradient(part, band);
            }
            if let Some([a, b]) = crossing(quad, head) {
                shape = line(shape, a, b, 1., end.alpha(0.8 * shown));
            }
        }
    }

    for quad in quads {
        shape = shape.fill(quad.to_vec(), color.alpha(TINT * 0.3 * shown));
        if wet {
            let dotted = style().with_dash_array([2., 6.]);
            shape = shape.stroke_styled(quad, true, 1.5, dotted, color.alpha(shown));
        }
    }
    shape
}

fn land(
    mut shape: Shape,
    points: [[f32; 2]; 4],
    pair: [Color; 2],
    [from, until, now]: [f64; 3],
    still: bool,
) -> Shape {
    if now < from {
        return shape;
    }
    let shown = strength(from, until, now);
    let tint = TINT * shown * (1. - progress(from + FADE_IN, WASH, now));
    if tint > 0. {
        shape = shape.fill(points.to_vec(), pair[0].alpha(tint));
    }
    let drawn = if still {
        1.
    } else {
        Easing::DRAW_ON.eval(progress(from, TRACE, now))
    };
    if drawn >= 1. {
        return frame(shape, points, 2., pair, shown);
    }
    // Both strokes start at the same corner and keep the colors of the finished frame.
    let [a, b, c, d] = points;
    let strokes = [[d, a, b], [d, c, b]].map(|points| start_of(&points, drawn));
    sides(shape, strokes, 2., pair, shown)
}

/// The layer's corners, when any of it can be in view.
fn on_screen(s: &Ink, id: &str) -> Option<[[f32; 2]; 4]> {
    let points = layer_corners(s, id)?;
    let inside = |axis: usize| {
        let side = points.map(|point| point[axis]);
        side.iter().any(|at| *at > 0.) && side.iter().any(|at| *at < s.view.size[axis])
    };
    (inside(0) && inside(1)).then_some(points)
}

fn toward(from: [f32; 2], to: [f32; 2]) -> ([f32; 2], f32) {
    let (x, y) = (to[0] - from[0], to[1] - from[1]);
    let length = x.hypot(y).max(0.001);
    ([x / length, y / length], length)
}

/// The four corners of a frame `gap` outside `quad`. Small layers, such as lines of text, often sit
/// close together and get tighter ones.
fn brackets(quad: [[f32; 2]; 4], gap: f32) -> [[[f32; 2]; 3]; 4] {
    std::array::from_fn(|i| {
        let ([px, py], before) = toward(quad[i], quad[(i + 3) % 4]);
        let ([nx, ny], after) = toward(quad[i], quad[(i + 1) % 4]);
        let [x, y] = quad[i];
        let corner = [x - (px + nx) * gap, y - (py + ny) * gap];
        let arm = |side: f32| 14_f32.min(side / 2. + gap - 2.);
        let (p, n) = (arm(before), arm(after));
        [
            [corner[0] + px * p, corner[1] + py * p],
            corner,
            [corner[0] + nx * n, corner[1] + ny * n],
        ]
    })
}

/// The part of a convex shape between two heights.
fn between(points: &[[f32; 2]], top: f32, bottom: f32) -> Vec<[f32; 2]> {
    let below = clip(points, |y| y - top);
    clip(&below, |y| bottom - y)
}

/// Keeps the part of a convex shape where `inside` is not negative.
fn clip(points: &[[f32; 2]], inside: impl Fn(f32) -> f32) -> Vec<[f32; 2]> {
    let mut kept = vec![];
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (da, db) = (inside(a[1]), inside(b[1]));
        if da >= 0. {
            kept.push(a);
        }
        if (da < 0.) != (db < 0.) {
            let t = da / (da - db);
            kept.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    kept
}

/// Where a horizontal line at `y` enters and leaves a convex shape.
fn crossing(points: &[[f32; 2]], y: f32) -> Option<[[f32; 2]; 2]> {
    let cut = clip(points, |at| at - y);
    let on_line = cut.iter().filter(|point| (point[1] - y).abs() < 0.01);
    let across = on_line.map(|point| point[0]);
    let left = across.clone().reduce(f32::min)?;
    let right = across.reduce(f32::max)?;
    (cut.len() > 2 && right - left > 0.5).then_some([[left, y], [right, y]])
}

/// The first part of a line, `share` of its length.
fn start_of(points: &[[f32; 2]], share: f32) -> Vec<[f32; 2]> {
    let length = |pair: &[[f32; 2]]| toward(pair[0], pair[1]).1;
    let mut left = points.windows(2).map(length).sum::<f32>() * share;
    let mut start = vec![points[0]];
    for pair in points.windows(2) {
        let ([x, y], side) = toward(pair[0], pair[1]);
        let step = left.min(side);
        start.push([pair[0][0] + x * step, pair[0][1] + y * step]);
        left -= step;
        if left <= 0. {
            break;
        }
    }
    start
}
