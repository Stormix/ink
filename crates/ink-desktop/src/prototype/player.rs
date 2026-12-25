//! Plays a prototype in a small window over the canvas, while everyone keeps editing.

use std::sync::Arc;

use ink_model::{CLICK, Document, Point, TRIGGERS};
use ink_scene::{
    Scene,
    deck::{Picture, Slide},
    play::{self, Move, Problem, Session, Shot, Stage, View},
};
use rune::{
    Cursor, Drag, El, Icon, Key, KeyEvent, Live, Phase, Pixels, Shape, Tx, col, el, icon, row, text,
};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{BACK, LOCATE, MOTION, RESTART, SHRINK};
use crate::{
    chrome::{TITLEBAR, panel_top},
    icons,
    settings::{self, ready::Ready, t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::{mini, surface},
};

const HEADER: f32 = 42.;
/// The smallest and the first size of the part that shows the design.
const LEAST: [f32; 2] = [220., 180.];
const FIRST: [f32; 2] = [420., 560.];
/// Space around the screen while the player fills the window.
const MARGIN: f32 = 24.;
/// Seconds that a missed click shows what can be clicked.
const HINT: f64 = 0.9;
/// Seconds that a message stays.
const MESSAGE: f64 = 3.5;
/// Screens drawn ahead of a click.
const AHEAD: usize = 5;
/// Bytes of pictures kept for coming back to, such as a button without the pointer over it.
const KEPT: f32 = 128e6;
const STAGE: &str = "player-stage";

/// A screen as it was drawn.
struct Drawn {
    shot: Shot,
    revision: u64,
    scale: f32,
    stamp: u64,
    pixels: Pixels,
    size: [f32; 2],
}

/// A move on its way, with where both screens are.
struct Running {
    step: Move,
    from: Shot,
    to: Shot,
    since: Option<f64>,
}

pub struct Player {
    tab: u64,
    document: Arc<Document>,
    scene: Arc<Scene>,
    session: Session,
    /// The current screen as it is laid out, until it or the document changes.
    view: Option<Arc<View>>,
    /// Screens it leads to, which are drawn ahead.
    next: Vec<String>,
    drawn: Vec<Drawn>,
    /// The last picture on the stage, which stays until the next one is drawn.
    shown: Shot,
    failed: Vec<(Shot, u64, String)>,
    /// What is being drawn: a picture to show now, and one ahead of time.
    drawing: [Option<Shot>; 2],
    running: Option<Running>,
    /// Where the pointer is on the stage.
    pointer: Option<[f32; 2]>,
    /// The screen came to the pointer instead of the other way around.
    arrived: bool,
    shifts: [Live<[f32; 2]>; 2],
    fade: Live<f32>,
    place: [f32; 2],
    size: [f32; 2],
    /// The place and size when a drag began.
    held: [f32; 4],
    expanded: bool,
    /// The room for the screen while expanded.
    room: [f32; 2],
    display: f32,
    hint: Option<f64>,
    message: Option<(String, f64)>,
    clickable: bool,
    /// Plays transitions although the system asks for less motion.
    moves: bool,
}

pub fn ready(s: &Ink) -> Ready {
    settings::ready::document(s)?;
    let doc = s.full();
    if !doc.roots.iter().any(|id| doc.is_screen(id)) {
        return Err("Draw a frame first");
    }
    Ok(())
}

/// The screen with the selection, or the first one here that leads somewhere.
fn first_screen(s: &Ink, scene: &Scene) -> Option<String> {
    let chosen = s.selection.first();
    if let Some(screen) = chosen.and_then(|id| play::screen_of(scene, id)) {
        return Some(screen);
    }
    let doc = s.full();
    let here = |id: &&String| doc.nodes.get(*id).is_some_and(|n| n.page_id == s.page_id);
    let mut screens = doc
        .roots
        .iter()
        .filter(here)
        .chain(doc.roots.iter())
        .filter(|id| play::shows(scene, id));
    let linked = |id: &&String| Slide::new(scene, id).is_ok_and(|slide| slide.is_linked(&[CLICK]));
    // Links on a component are there for its instances.
    let drawn = |id: &&String| doc.nodes.get(*id).is_some_and(|node| !node.component);
    let first = screens.clone().filter(drawn).find(linked);
    let first = first.or_else(|| screens.clone().find(drawn));
    first.or_else(|| screens.next()).cloned()
}

pub fn start(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    s.cancel_preview();
    let snapshot = s.owner.snapshot();
    let Some(first) = first_screen(s, &snapshot.scene) else {
        s.say(
            t("Nothing to play"),
            t("Draw a frame, or show a hidden one"),
        );
        return;
    };
    s.open = None;
    let session = Session::new(&first);
    let shown = session.shot();
    if let Some(player) = s
        .ext
        .prototype
        .player
        .as_mut()
        .filter(|p| p.tab == s.tab_id)
    {
        player.document = snapshot.document;
        player.scene = snapshot.scene;
        player.session = session;
        player.forget();
        keep_focus(tx);
        return;
    }
    let screen = snapshot.scene.get(&first).map(|item| item.local);
    let screen = screen.map_or(FIRST, |local| [local.width, local.height]);
    let (place, size, fits) = first_place(s, screen);
    s.ext.prototype.player = Some(Player {
        tab: s.tab_id,
        document: snapshot.document,
        scene: snapshot.scene,
        session,
        view: None,
        next: vec![],
        drawn: vec![],
        shown,
        failed: vec![],
        drawing: [None, None],
        running: None,
        pointer: None,
        arrived: false,
        shifts: [Live::new([0.; 2]), Live::new([0.; 2])],
        fade: Live::new(1.),
        place,
        size,
        held: [0.; 4],
        expanded: !fits,
        room: [0.; 2],
        display: tx.scale(),
        hint: None,
        message: None,
        clickable: false,
        moves: false,
    });
    keep_focus(tx);
}

/// Beside the right panel, as large as the free part of the canvas allows, and whether that is
/// enough. A small window has no room between its panels.
fn first_place(s: &Ink, screen: [f32; 2]) -> ([f32; 2], [f32; 2], bool) {
    let gutter = ink().gutter;
    let [left, _, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let free = [width - left - right, height - panel_top() - bottom - HEADER];
    let most = [
        FIRST[0].max(free[0] * 0.55).min(free[0]),
        FIRST[1].min(free[1]),
    ];
    let ratio = (most[0] / screen[0]).min(most[1] / screen[1]).min(1.);
    let size = [0, 1].map(|axis| (screen[axis] * ratio).max(LEAST[axis]).round());
    let x = (width - right - size[0]).max(gutter);
    let fits = free[0] >= LEAST[0] && free[1] >= LEAST[1];
    ([x, panel_top()], size, fits)
}

pub fn close(s: &mut Ink, tx: &mut Tx) {
    s.ext.prototype.player = None;
    tx.blur();
}

impl Player {
    /// Drops what belongs to the screen that was open.
    fn forget(&mut self) {
        self.view = None;
        self.running = None;
        self.hint = None;
        self.message = None;
        self.clickable = false;
        self.arrived = true;
    }

    /// The current screen was deleted or hidden while it was open.
    fn is_lost(&self) -> bool {
        !play::shows(&self.scene, self.session.screen())
    }

    fn revision(&self) -> u64 {
        self.document.revision
    }

    /// The room a screen has.
    fn stage(&self) -> [f32; 2] {
        if self.expanded { self.room } else { self.size }
    }

    /// The size a screen has when it looks this way.
    fn size_of(&self, shot: &Shot) -> Option<[f32; 2]> {
        if let Some(view) = self.view.as_ref().filter(|view| view.shot() == shot) {
            let slide = view.slide();
            return Some([slide.width, slide.height]);
        }
        if let Some(drawn) = self.picture(shot) {
            return Some(drawn.size);
        }
        let local = self.scene.get(&shot.screen)?.local;
        Some([local.width, local.height])
    }

    /// Points per unit of a screen.
    fn ratio(&self, [width, height]: [f32; 2]) -> f32 {
        let stage = self.stage();
        (stage[0] / width).min(stage[1] / height).min(1.)
    }

    /// Where a screen goes on the stage, on whole pixels so it stays sharp.
    fn spot(&self, screen: [f32; 2]) -> [f32; 4] {
        let ratio = self.ratio(screen);
        let stage = self.stage();
        let snap = |value: f32| (value * self.display).round() / self.display;
        let [width, height] = screen.map(|side| snap(side * ratio));
        [
            snap((stage[0] - width) / 2.),
            snap((stage[1] - height) / 2.),
            width,
            height,
        ]
    }

    /// A place on the stage as a point of the current screen.
    fn point(&self, at: [f32; 2]) -> Option<Point> {
        let slide = self.view.as_ref()?.slide();
        let screen = [slide.width, slide.height];
        let [x, y, ..] = self.spot(screen);
        let ratio = self.ratio(screen);
        Some(Point {
            x: (at[0] - x) / ratio,
            y: (at[1] - y) / ratio,
        })
    }

    /// Keeps the current screen laid out for hit testing, and what the pointer does to it.
    fn settle(&mut self, now: f64) {
        while self.lay_out(now) {
            let Some(view) = self.view.clone() else {
                return;
            };
            let step = self.session.settle(&Stage {
                document: &self.document,
                scene: &self.scene,
                view: &view,
            });
            if let Some(problem) = step.problem {
                self.tell(problem, now);
            }
        }
    }

    /// Lays out the current screen unless it is. True when it did.
    fn lay_out(&mut self, now: f64) -> bool {
        let shot = self.session.shot();
        if self.view.as_ref().is_some_and(|view| *view.shot() == shot) {
            return false;
        }
        // The variants on it come back with the screen, but the pointer may be elsewhere by then.
        if self.is_lost() {
            self.view = None;
            self.session.lift();
            self.arrived = true;
            return false;
        }
        let plain = shot.looks.is_empty();
        let mut view = View::new(&self.document, &self.scene, shot);
        if view.is_err() && !plain {
            self.session.reset_screen();
            self.say(t("This screen went back to how it was designed"), now);
            view = View::new(&self.document, &self.scene, self.session.shot());
        }
        self.view = view.ok().map(Arc::new);
        let next = self
            .view
            .iter()
            .flat_map(|view| play::next_screens(&self.document, view.slide()));
        self.next = next.take(AHEAD).collect();
        true
    }

    /// Lets something happen to the current screen. `at` is a place on the stage.
    fn act(
        &mut self,
        at: [f32; 2],
        now: f64,
        event: impl FnOnce(&mut Session, &Stage, Point) -> play::Step,
    ) -> Option<play::Step> {
        self.settle(now);
        let (point, view) = (self.point(at)?, self.view.clone()?);
        let stage = Stage {
            document: &self.document,
            scene: &self.scene,
            view: &view,
        };
        let step = event(&mut self.session, &stage, point);
        self.settle(now);
        Some(step)
    }

    /// Follows the pointer over the stage, or off it. True when that shows.
    fn track(&mut self, at: Option<[f32; 2]>, now: f64) -> bool {
        self.pointer = at;
        if self.running.is_some() {
            return false;
        }
        self.arrived = false;
        let before = self.session.shot();
        let step = self.act(at.unwrap_or_default(), now, |session, stage, point| {
            session.point(stage, at.map(|_| point))
        });
        let problem = step.and_then(|step| step.problem);
        let told = problem.is_some();
        if let Some(problem) = problem {
            self.tell(problem, now);
        }
        let point = at.and_then(|at| self.point(at));
        let over = self.view.as_ref().zip(point);
        let over = over.is_some_and(|(view, point)| view.slide().reacts(point));
        let turned = std::mem::replace(&mut self.clickable, over) != over;
        turned || told || self.session.shot() != before
    }

    fn picture(&self, shot: &Shot) -> Option<&Drawn> {
        self.drawn.iter().find(|drawn| drawn.shot == *shot)
    }

    /// Pictures to show now and to have ready, the most urgent first.
    fn wanted(&self) -> [Vec<Shot>; 2] {
        let mut now = vec![];
        if let Some(running) = &self.running {
            now.extend([running.to.clone(), running.from.clone()]);
        }
        now.push(self.session.shot());
        let last = self.session.history().next_back();
        let near = self.next.iter().map(String::as_str).chain(last);
        let near = near.map(|screen| self.session.shot_of(screen));
        [now, near.collect()]
    }

    /// Drops the pictures that are out of date or too many.
    fn tidy(&mut self, wanted: &[Vec<Shot>; 2]) {
        let revision = self.revision();
        let mut room = KEPT;
        // The latest come last.
        let mut kept: Vec<_> = std::mem::take(&mut self.drawn).into_iter().rev().collect();
        kept.retain(|drawn| {
            let needed =
                drawn.shot == self.shown || wanted.iter().any(|shots| shots.contains(&drawn.shot));
            let [width, height] = drawn.size.map(|side| side * drawn.scale);
            room -= width * height * 4.;
            needed || drawn.revision == revision && room > 0.
        });
        kept.reverse();
        self.drawn = kept;
    }

    /// Clears what was said about the step before.
    fn hush(&mut self) {
        self.message = None;
        self.hint = None;
    }

    /// Ends a move at the screen it leads to.
    fn land(&mut self) {
        if let Some(running) = self.running.take()
            && self.picture(&running.to).is_some()
        {
            self.shown = running.to;
        }
    }

    fn say(&mut self, message: impl Into<String>, now: f64) {
        self.message = Some((message.into(), now + MESSAGE));
    }

    fn tell(&mut self, problem: Problem, now: f64) {
        let message = match problem {
            Problem::NoInteraction => {
                self.hint = Some(now + HINT);
                return;
            }
            Problem::NothingBefore => "There is no earlier screen",
            Problem::MissingScreen { .. } => "The screen this leads to was deleted",
            Problem::HiddenScreen { .. } => "The screen this leads to is hidden",
            Problem::NoVariant { .. } => "There is no such variant to change to here",
            Problem::NewerInk => "This step needs a newer Ink",
            Problem::Restless => "This keeps changing under the pointer, so it stopped",
            // Only a run that looks for a layer has the others.
            _ => return,
        };
        self.say(t(message), now);
    }

    /// Shows what a step of the prototype did. `from` is what was on screen before it.
    fn follow(&mut self, step: play::Step, from: Shot, now: f64) {
        if let Some(problem) = step.problem {
            self.tell(problem, now);
        }
        if let Some(step) = step.moved {
            self.clickable = false;
            self.arrived = true;
            // A change just before the move may not have been drawn.
            let from = if self.picture(&from).is_some() {
                from
            } else {
                self.shown.clone()
            };
            self.running = Some(Running {
                step,
                from,
                to: self.session.shot(),
                since: None,
            });
        }
    }

    /// Puts both screens where they are when a move is this far along.
    fn pose(&self, step: &Move, progress: f32) {
        let stage = self.stage();
        let (shifts, opacity) = step.pose(progress);
        for (live, shift) in self.shifts.iter().zip(shifts) {
            live.set([shift[0] * stage[0], shift[1] * stage[1]]);
        }
        self.fade.set(opacity);
    }

    /// Whether transitions play, going by the system's setting and the player's own switch.
    fn animates(&self) -> bool {
        self.moves || !settings::reduced_motion()
    }
}

fn with(s: &mut Ink, change: impl FnOnce(&mut Player)) {
    if let Some(player) = &mut s.ext.prototype.player {
        change(player);
    }
}

fn back(s: &mut Ink, tx: &mut Tx) {
    let now = tx.clock();
    with(s, |player| {
        let scene = player.scene.clone();
        player.hush();
        let from = player.session.shot();
        let step = player.session.back(&scene);
        player.follow(step, from, now);
    });
    keep_focus(tx);
}

fn restart(s: &mut Ink, tx: &mut Tx) {
    with(s, |player| {
        player.session.restart();
        player.forget();
    });
    keep_focus(tx);
}

fn press(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    let now = tx.clock();
    let at = [d.x, d.y];
    match d.phase {
        Phase::Down => {
            keep_focus(tx);
            with(s, |player| {
                player.pointer = Some(at);
                // A press while the next screen is still arriving belongs to neither of them.
                if player.running.as_ref().is_some_and(|r| r.since.is_none()) {
                    return;
                }
                player.land();
                player.hush();
                // It meets what the layer shows under the pointer.
                player.track(Some(at), now);
                let from = player.session.shot();
                if let Some(step) = player.act(at, now, Session::press) {
                    player.follow(step, from, now);
                }
            });
        }
        Phase::Up if d.cancelled() => with(s, |player| player.session.cancel()),
        Phase::Up => release(s, at, tx),
        _ => {
            let mut shows = false;
            with(s, |player| shows = player.track(Some(at), now));
            if !shows {
                tx.live_only();
            }
        }
    }
}

fn release(s: &mut Ink, at: [f32; 2], tx: &mut Tx) {
    let now = tx.clock();
    let mut address = None;
    with(s, |player| {
        if !player.session.is_pressed() {
            return;
        }
        player.hush();
        let from = player.session.shot();
        if let Some(mut step) = player.act(at, now, Session::release) {
            address = step.address.take();
            player.follow(step, from, now);
        }
    });
    if let Some(address) = address
        && tx.open_url(&address).is_err()
    {
        with(s, |player| {
            player.say(t("That address can’t be opened"), now)
        });
    }
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some(player) = &mut s.ext.prototype.player else {
        return false;
    };
    if player.tab != s.tab_id || s.at_home {
        s.ext.prototype.player = None;
        return true;
    }
    let mut changed = false;
    player.display = tx.scale();
    if s.owner.revision() != player.revision() {
        let snapshot = s.owner.snapshot();
        let previous = (
            std::mem::replace(&mut player.document, snapshot.document),
            std::mem::replace(&mut player.scene, snapshot.scene),
            player.view.take(),
        );
        s.renderer.discard(previous);
        player.failed.clear();
        // The screen can have another size, so the pointer is elsewhere on it.
        player.arrived = true;
        changed = true;
    }
    player.settle(now);
    changed |= advance(player, now, tx);
    if player.arrived && player.running.is_none() {
        changed |= player.track(player.pointer, now);
    }
    let current = player.session.shot();
    if player.running.is_none() && player.shown != current && player.picture(&current).is_some() {
        player.shown = current;
        changed = true;
    }
    if player.hint.is_some_and(|until| now >= until) {
        player.hint = None;
        changed = true;
    }
    if player
        .message
        .as_ref()
        .is_some_and(|(_, until)| now >= *until)
    {
        player.message = None;
        changed = true;
    }
    let until = player.message.as_ref().map(|(_, until)| *until);
    for due in [player.hint, until].into_iter().flatten() {
        tx.wake_at(due);
    }
    draw(s);
    changed
}

/// Moves a transition on by one frame. True when it began or ended.
fn advance(player: &mut Player, now: f64, tx: &mut Tx) -> bool {
    let animates = player.animates();
    let Some(running) = &player.running else {
        return false;
    };
    let step = running.step.clone();
    let Some(since) = running.since else {
        // Wait on the old screen until the next one is drawn, or can't be.
        let failed = player.failed.iter().any(|(shot, ..)| *shot == running.to);
        if player.picture(&running.to).is_none() && !failed {
            return false;
        }
        player.pose(&step, 0.);
        if !animates || step.progress(0.) >= 1. {
            player.land();
        } else {
            if let Some(running) = &mut player.running {
                running.since = Some(now);
            }
            tx.wake_at(now);
        }
        return true;
    };
    let progress = step.progress(((now - since) * 1000.) as f32);
    player.pose(&step, progress);
    if progress >= 1. {
        player.land();
        return true;
    }
    tx.wake_at(now);
    false
}

/// Draws away from the window's thread, so that a picture to show now never waits for one ahead.
fn draw(s: &mut Ink) {
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    if player.stage().iter().any(|side| *side <= 0.) {
        return;
    }
    let wanted = player.wanted();
    player.tidy(&wanted);
    for (lane, shots) in wanted.into_iter().enumerate() {
        draw_one(s, lane, shots);
    }
}

fn draw_one(s: &mut Ink, lane: usize, wanted: Vec<Shot>) {
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    if player.drawing[lane].is_some() {
        return;
    }
    let revision = player.revision();
    let next = wanted.into_iter().find_map(|shot| {
        if player.drawing.iter().flatten().any(|other| *other == shot) {
            return None;
        }
        let scale = player.ratio(player.size_of(&shot)?) * player.display;
        let fresh = |drawn: &Drawn| drawn.revision == revision && drawn.scale == scale;
        let failed = player
            .failed
            .iter()
            .any(|(failed, at, _)| *failed == shot && *at == revision);
        (!failed && !player.picture(&shot).is_some_and(fresh)).then_some((shot, scale))
    });
    let Some((shot, scale)) = next else { return };
    // The same look at the same scale needs no new picture.
    let known = player
        .picture(&shot)
        .filter(|drawn| drawn.scale == scale)
        .map(|drawn| drawn.stamp);
    player.drawing[lane] = Some(shot.clone());
    let tab = player.tab;
    let laid_out = player.view.clone().filter(|view| *view.shot() == shot);
    let (document, scene) = (player.document.clone(), player.scene.clone());
    s.link.run(
        move || {
            let work = || -> Result<_, String> {
                let view = match laid_out {
                    Some(view) => view,
                    None => Arc::new(View::new(&document, &scene, shot.clone())?),
                };
                let slide = view.slide();
                let stamp = slide.stamp();
                let picture = (known != Some(stamp))
                    .then(|| slide.picture(&document, scale))
                    .transpose()?;
                Ok((stamp, picture, [slide.width, slide.height]))
            };
            let outcome = work();
            (shot, outcome)
        },
        move |s, (shot, outcome), _| {
            let player = s.ext.prototype.player.as_mut();
            let Some(player) = player.filter(|player| player.tab == tab) else {
                return;
            };
            player.drawing[lane] = None;
            match outcome {
                Ok((_, None, _)) => {
                    if let Some(drawn) = player.drawn.iter_mut().find(|drawn| drawn.shot == shot) {
                        drawn.revision = revision;
                    }
                }
                Ok((stamp, Some(picture), size)) => {
                    let Picture {
                        width,
                        height,
                        rgba,
                    } = picture;
                    player.drawn.retain(|drawn| drawn.shot != shot);
                    player.drawn.push(Drawn {
                        shot,
                        revision,
                        scale,
                        stamp,
                        pixels: Pixels::from_shared(width, height, rgba),
                        size,
                    });
                }
                Err(error) => player.failed.push((shot, revision, error)),
            }
        },
    );
}

/// Whether the current screen is on show, for captures that wait for the window to settle.
pub fn is_drawn(s: &Ink) -> bool {
    s.ext.prototype.player.as_ref().is_none_or(|player| {
        let shot = player.session.shot();
        let fresh = |drawn: &Drawn| drawn.revision == player.revision();
        let arrived = |running: &Running| running.since.is_some();
        player.running.as_ref().is_none_or(arrived)
            && (player.is_lost()
                || player.picture(&shot).is_some_and(fresh)
                || player.failed.iter().any(|(failed, ..)| *failed == shot))
    })
}

/// Keys while the stage has focus. The rest of the editor gets every other key.
fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.mods.cmd || e.mods.alt {
        return false;
    }
    match &e.key {
        Key::Escape => {
            let expanded = s.ext.prototype.player.as_ref().is_some_and(|p| p.expanded);
            if expanded {
                toggle_expanded(s, tx);
            } else {
                close(s, tx);
            }
        }
        Key::Backspace | Key::Left => back(s, tx),
        Key::Text(text) if e.mods.shift && text.eq_ignore_ascii_case("e") => {
            if s.ext.prototype.player.as_ref().is_some_and(|p| p.expanded) {
                toggle_expanded(s, tx);
            }
            super::toggle_links(s);
        }
        Key::Text(text) if text.eq_ignore_ascii_case("r") => restart(s, tx),
        // Tab leaves the player, and other keys must not edit the design behind it.
        Key::Tab => return false,
        _ => {}
    }
    true
}

/// Presses anywhere in the player leave its keys working. Without focus they would edit the design
/// behind it.
fn keep_focus(tx: &mut Tx) {
    tx.focus(STAGE, false);
}

/// Runs before the editor's shortcuts. While the player hides the editor, only a few of them may
/// act on it.
pub fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let expanded = s.ext.prototype.player.as_ref().is_some_and(|p| p.expanded);
    if !expanded {
        return false;
    }
    if e.mods.cmd || e.mods.alt {
        let kept = match &e.key {
            // Undo, redo and save.
            Key::Command(letter) => matches!(letter.to_ascii_lowercase(), 'z' | 'y' | 's'),
            Key::Enter | Key::Function(_) | Key::Modifier { .. } | Key::Tab => true,
            _ => false,
        };
        return !kept;
    }
    // Focus on a button of the player keeps Enter and Space for it.
    tx.focused().is_none() && key(s, e, tx)
}

fn toggle_expanded(s: &mut Ink, tx: &mut Tx) {
    with(s, |player| {
        player.expanded = !player.expanded;
        player.land();
    });
    keep_focus(tx);
}

/// Keeps the player reachable in the window.
fn within(s: &Ink, [x, y]: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let [width, height] = s.view.size;
    [
        x.clamp(0., (width - size[0]).max(0.)),
        y.clamp(TITLEBAR, (height - HEADER).max(TITLEBAR)),
    ]
}

fn carry(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    tx.instant();
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    match d.phase {
        Phase::Down => {
            player.held = [player.place[0], player.place[1], 0., 0.];
            keep_focus(tx);
        }
        phase => {
            let [x, y, ..] = player.held;
            let moved = if phase == Phase::Up && d.cancelled() {
                [x, y]
            } else {
                [x + d.dx, y + d.dy]
            };
            let size = player.size;
            let place = within(s, moved, size);
            with(s, |player| player.place = place);
        }
    }
}

fn resize(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    tx.instant();
    if d.phase == Phase::Down {
        keep_focus(tx);
    }
    let [width, height] = s.view.size;
    with(s, |player| match d.phase {
        Phase::Down => {
            let ([x, y], [w, h]) = (player.place, player.size);
            player.held = [x, y, w, h];
        }
        phase => {
            let [x, y, w, h] = player.held;
            let by = if phase == Phase::Up && d.cancelled() {
                [0.; 2]
            } else {
                [d.dx, d.dy]
            };
            let most = [width - x, height - y - HEADER];
            player.size = [
                (w + by[0]).min(most[0]).max(LEAST[0]),
                (h + by[1]).min(most[1]).max(LEAST[1]),
            ];
        }
    });
}

fn tool(
    id: &str,
    glyph: &'static Icon,
    label: &'static str,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    mini(id.into(), glyph, label, press).size(28., 28.)
}

fn header(player: &Player) -> El {
    let k = kit();
    let screen = player.session.screen();
    let name = player.scene.get(screen).map(|item| item.node.name.clone());
    let name = name.unwrap_or_else(|| t("Deleted screen").into());
    let (glyph, label) = if player.expanded {
        (&SHRINK, "Shrink the player")
    } else {
        (&icons::FIT, "Fill the window")
    };
    let back_button = if player.session.can_go_back() {
        tool("player-back", &BACK, "Back", back)
    } else {
        // Keeps its place, so the other buttons never move.
        row()
            .key("player-back")
            .size(28., 28.)
            .center()
            .role("button")
            .label(t("Back"))
            .disabled(true)
            .on_background_press(|_: &mut Ink, tx: &mut Tx| keep_focus(tx))
            .child(icon(&BACK, 16.).color(k.c.text_faint.alpha(0.5)))
    };
    let mut head = row()
        .key("player-header")
        .w_full()
        .h(HEADER)
        .shrink_by(0.)
        .pl(7.)
        .pr(7.)
        .gap(2.)
        .items_center()
        .child(back_button)
        .child(tool("player-restart", &RESTART, "Restart", restart))
        .child(
            text(name)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .px(6.)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
    if settings::reduced_motion() {
        let label = if player.moves {
            "Stop playing motion"
        } else {
            "Play motion"
        };
        head = head.child(
            tool("player-motion", &MOTION, label, |s, tx| {
                with(s, |player| player.moves = !player.moves);
                keep_focus(tx);
            })
            .a11y_selected(player.moves),
        );
    }
    let mut head = head
        .child(tool("player-locate", &LOCATE, "Show on canvas", locate))
        .child(tool("player-expand", glyph, label, toggle_expanded))
        .child(tool("player-close", &icons::CLOSE, "Close player", close));
    if !player.expanded {
        head = head.cursor(Cursor::Grab).on_drag(carry);
    }
    head
}

/// Selects the current screen where it is drawn.
fn locate(s: &mut Ink, tx: &mut Tx) {
    keep_focus(tx);
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    player.expanded = false;
    let screen = player.session.screen().to_owned();
    if s.reveal_layer(&screen) {
        clear_view(s);
    }
}

/// Brings the selection into the part of the canvas that the player leaves free, if there is one.
fn clear_view(s: &mut Ink) {
    let Some(player) = &s.ext.prototype.player else {
        return;
    };
    let [left, top, right, bottom] = s.insets();
    let taken = s.view.size[0] - player.place[0] + ink().gutter;
    if s.view.size[0] - left - taken < LEAST[0] {
        return;
    }
    if let Some(area) = s.bounds(&s.selection) {
        let insets = [left, top, right.max(taken), bottom];
        s.set_camera(s.view.fit(area, insets, 1.));
    }
}

/// Whether the player is over a point of the canvas.
pub(super) fn covers(s: &Ink, [x, y]: [f32; 2]) -> bool {
    s.ext.prototype.player.as_ref().is_some_and(|player| {
        let ([left, top], [width, height]) = (player.place, player.size);
        (left..=left + width).contains(&x) && (top..=top + height + HEADER).contains(&y)
    })
}

/// A screen on the stage. During a move, `side` is 0 for the lower and 1 for the upper one.
fn paper(player: &Player, shot: &Shot, side: Option<usize>) -> Option<El> {
    let drawn = player.picture(shot);
    let size = player.size_of(shot)?;
    let [x, y, width, height] = player.spot(size);
    let mut paper = el()
        .key(format!("screen/{}", shot.screen))
        .absolute(x, y)
        .size(width, height)
        .pixel_snap(false)
        .instant_changes()
        .fill(kit().c.white);
    if let Some(drawn) = drawn {
        paper = paper.pixels(&drawn.pixels);
    }
    if let Some(side) = side {
        paper = paper.live_offset(&player.shifts[side]);
        if side == 1 {
            paper = paper.live_opacity(&player.fade);
        }
    }
    Some(paper)
}

fn hints(player: &Player) -> Option<El> {
    player.hint?;
    let view = player.view.as_ref()?;
    let size = player.size_of(view.shot())?;
    let [x, y, width, height] = player.spot(size);
    let ratio = player.ratio(size);
    let ink = ink();
    let mut shape = Shape::new();
    for area in view.slide().hotspots() {
        let [x, y, w, h] = [area.x, area.y, area.width, area.height].map(|side| side * ratio);
        let filled = shape.rect([x, y, w, h], ink.selection.alpha(0.16));
        let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        shape = crate::overlay::outline(filled, corners, 1.5, ink.selection);
    }
    Some(
        el().key("player-hints")
            .absolute(x, y)
            .size(width, height)
            .shape(shape),
    )
}

/// A line at the bottom of the stage: what went wrong, or that nothing is linked yet.
fn caption(player: &Player) -> Option<El> {
    let k = kit();
    let screen = player.session.screen();
    let failed = player
        .failed
        .iter()
        .find(|(shot, ..)| shot.screen == screen);
    let linked = || {
        let view = player.view.as_ref();
        view.is_some_and(|view| view.slide().is_linked(TRIGGERS))
    };
    let mut action = None;
    let message = if player.is_lost() {
        let hidden = player.scene.get(screen).is_some();
        t(if hidden {
            "This screen is hidden"
        } else {
            "This screen was deleted"
        })
        .to_owned()
    } else if let Some((_, _, error)) = failed {
        tf("This screen couldn’t be drawn. {0}", &[error])
    } else if let Some((message, _)) = &player.message {
        message.clone()
    } else if !player.session.can_go_back() && player.running.is_none() && !linked() {
        action = Some(
            Button::new(t("Show links"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    locate(s, tx);
                    s.ext.prototype.shown = true;
                    super::links::shown(s);
                })
                .build(&k)
                .key("player-links"),
        );
        t("Nothing on this screen is linked yet").to_owned()
    } else {
        return None;
    };
    let note = surface(row().key("player-note"))
        .max_w((player.stage()[0] - 16.).max(80.))
        .px(10.)
        .py(6.)
        .gap(8.)
        .items_center()
        .child(
            text(message)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .shrink()
                .min_w(0.)
                .wrap(),
        )
        .children(action);
    Some(
        row()
            .key("player-caption")
            .pin(Some(0.), None, Some(0.), Some(10.))
            .justify_center()
            .child(note),
    )
}

fn stage(player: &Player) -> El {
    let k = kit();
    let mut stage = el()
        .key(STAGE)
        .clip_soft(0.)
        .fill(ink().canvas)
        .cursor(if player.clickable {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .role("application")
        .label(tf(
            "Playing {0}",
            &[&player
                .scene
                .get(player.session.screen())
                .map_or(String::new(), |item| item.node.name.clone())],
        ))
        .on_key(key)
        .on_drag(press)
        .on_pointer_move_local(|s: &mut Ink, e, tx| {
            let now = tx.clock();
            let mut shows = false;
            with(s, |player| shows = player.track(Some([e.x, e.y]), now));
            if !shows {
                tx.live_only();
            }
        })
        .on_hover_change(|s: &mut Ink, inside, tx| {
            if !inside {
                let now = tx.clock();
                with(s, |player| {
                    player.track(None, now);
                });
            }
        });
    match &player.running {
        Some(Running {
            step,
            from,
            to,
            since: Some(_),
        }) => {
            let (under, over) = if step.reversed {
                (to, from)
            } else {
                (from, to)
            };
            stage = stage
                .children(paper(player, under, Some(0)))
                .children(paper(player, over, Some(1)));
        }
        Some(Running { from, .. }) => {
            stage = stage.children(paper(player, from, None));
        }
        None => stage = stage.children(paper(player, &player.shown, None)),
    }
    stage.children(hints(player)).children(caption(player))
}

/// The player floating over the canvas.
pub fn panel(s: &Ink) -> Option<El> {
    let player = s.ext.prototype.player.as_ref()?;
    let k = kit();
    let [x, y] = within(s, player.place, player.size);
    let [width, height] = player.size;
    let corner = el()
        .key("player-resize")
        .pin(None, None, Some(-4.), Some(-4.))
        .size(18., 18.)
        .cursor(Cursor::ResizeNwse)
        .role("separator")
        .label(t("Resize player"))
        .on_drag(resize);
    let panel = surface(col().key("player"))
        .on_background_press(|_: &mut Ink, tx: &mut Tx| keep_focus(tx))
        .w(width + 2.)
        .clip_rounded(k.radius.xl)
        .role("group")
        .label(t("Prototype player"))
        .child(header(player).border_sides([0., 0., 1., 0.], k.c.border_base))
        .child(stage(player).size(width, height));
    Some(
        el().key("player-window")
            .absolute(x, y)
            .instant_changes()
            .child(panel)
            .child(corner),
    )
}

/// The player over the whole window.
pub fn full(s: &Ink) -> Option<El> {
    let player = s.ext.prototype.player.as_ref()?;
    if !player.expanded || s.confirm.is_some() {
        return None;
    }
    let k = kit();
    Some(
        col()
            .key("player-full")
            .hit()
            .on_background_press(|_: &mut Ink, tx: &mut Tx| keep_focus(tx))
            .w_full()
            .h_full()
            .fill(ink().canvas)
            .color(k.c.text_base)
            .font(k.ty.ui)
            .child(el().w_full().h(TITLEBAR).shrink_by(0.))
            .child(
                row().w_full().justify_center().child(
                    surface(row().key("player-bar"))
                        .on_background_press(|_: &mut Ink, tx: &mut Tx| keep_focus(tx))
                        .w(420.)
                        .child(header(player)),
                ),
            )
            .child(
                el().key("player-room")
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .px(MARGIN)
                    .py(MARGIN)
                    .child(stage(player).w_full().h_full().on_layout(
                        |s: &mut Ink, [_, _, width, height]| {
                            with(s, |player| player.room = [width, height]);
                        },
                    )),
            ),
    )
}
