//! Plays a prototype in a small window over the canvas, while everyone keeps editing.

mod flight;
mod motion;
mod scroll;
mod trail;

use crate::wet::Pours;
use std::sync::Arc;

use crate::widgets::Button;
use ink_model::{Document, Edge, Motion, Point, Transition};
use ink_scene::{
    Scene,
    deck::Picture,
    play::{self, Move, Problem, Room, Session, Shot, Stage, View},
};
use rune::{
    Cursor, Drag, El, Icon, Key, KeyEvent, Live, Phase, Pixels, Shape, TextEdit, Tx, WheelEvent,
    col, el, row, text, text_input,
};
use rune_kit::{ButtonVariant, ControlSize, Menu, MenuItem, Placement};

use self::motion::{Course, Reel, Still};
use super::{BACK, LOCATE, OPTIONS, RESTART, SHRINK, recording};
use crate::{
    chat::place,
    icons,
    icons::icon,
    settings::{self, ready::Ready, t, tf, tn},
    state::{Ink, Open},
    theme::{ink, kit, menu_kit},
    typography,
    widgets::{bar, keyboard_button, mini, surface},
};

fn header_height() -> f32 {
    if ink().wet.is_some() { 34. } else { 42. }
}

fn show_room(size: [f32; 2]) -> place::Rect {
    if ink().wet.is_none() {
        return place::show_room(size);
    }
    place::Rect {
        x: 48.,
        y: 74.,
        w: (size[0] - 96.).max(1.),
        h: (size[1] - 148.).max(1.),
    }
}
/// The smallest and the first size of the part that shows the design.
const LEAST: [f32; 2] = [250., 180.];
const FIRST: [f32; 2] = [420., 560.];
/// Seconds that a missed click shows what can be clicked.
const HINT: f64 = 0.7;
/// Seconds that a message stays.
const MESSAGE: f64 = 3.5;
/// Screens drawn ahead of a click.
const AHEAD: usize = 5;
/// Bytes of pictures kept for coming back to, such as a button without the pointer over it.
const KEPT: f32 = 128e6;
const STAGE: &str = "player-stage";
const FIELD: &str = "player-field";
const MENU: &str = "player-options";
/// Widths to try a screen at.
const WIDTHS: [f32; 3] = [390., 768., 1440.];
/// How tall the list of values can get.
const VALUES: f32 = 168.;
/// Steps listed under the values.
const STEPS: usize = 4;

/// How wide a screen is laid out.
#[derive(Clone, Copy, PartialEq)]
enum Width {
    Drawn,
    /// As wide as the player.
    Player,
    Fixed(f32),
}

/// What someone types into the design.
struct Typing {
    layer: String,
    edit: TextEdit,
    /// What the design makes of the text, to notice when it changes that by itself.
    value: String,
}

/// A screen as it was drawn.
struct Drawn {
    shot: Shot,
    revision: u64,
    scale: f32,
    stamp: u64,
    still: Still,
}

/// A move on its way, with where both screens are.
pub(super) struct Running {
    course: Course,
    from: Shot,
    to: Shot,
    /// When it was asked for, and when it began to move.
    asked: f64,
    since: Option<f64>,
    /// How far it is, from 0 at `from` to 1 at `to`.
    progress: f32,
    /// The screen stays and keeps working meanwhile, and this is how it looked before.
    stays: Option<Arc<View>>,
    /// What showed when it began, if that is not the picture of `from`.
    left: Option<Still>,
    /// The pictures of a matched motion, which show instead of both screens.
    reel: Option<Reel>,
}

impl Running {
    fn new(step: Move, from: Shot, to: Shot, left: Option<Still>, now: f64) -> Self {
        Self {
            course: Course::new(step),
            from,
            to,
            asked: now,
            since: None,
            progress: 0.,
            stays: None,
            left,
            reel: None,
        }
    }

    /// Where it ends, and where it came from.
    fn ends(&self) -> [&Shot; 2] {
        if self.course.is_onward() {
            [&self.to, &self.from]
        } else {
            [&self.from, &self.to]
        }
    }

    /// The whole screen that a frame on its way ends up on.
    fn whole(&self) -> Option<Shot> {
        self.to.top_only.then(|| Shot {
            top_only: false,
            ..self.to.clone()
        })
    }
}

/// A transition that begins once the view it leads to is laid out.
struct Cue {
    from: Arc<View>,
    transition: Transition,
}

pub struct Player {
    tab: u64,
    pub(super) document: Arc<Document>,
    pub(super) scene: Arc<Scene>,
    pub(super) session: Session,
    /// The current screen as it is laid out, until it or the document changes.
    pub(super) view: Option<Arc<View>>,
    /// Screens it leads to, which are drawn ahead.
    next: Vec<String>,
    drawn: Vec<Drawn>,
    /// The last picture on the stage, which stays until the next one is drawn.
    shown: Shot,
    failed: Vec<(Shot, u64, String)>,
    /// What is being drawn: a picture to show now, and one ahead of time.
    drawing: [Option<Shot>; 2],
    pub(super) running: Option<Running>,
    cue: Option<Cue>,
    /// One more for each thread that draws a matched motion.
    crew: Arc<()>,
    /// Where the pointer is on the stage.
    pub(super) pointer: Option<[f32; 2]>,
    scroll: scroll::Gesture,
    drop_at: Option<([f32; 2], f64)>,
    drop_age: Live<f32>,
    flight: Option<flight::Flight>,
    /// The screen came to the pointer instead of the other way around.
    arrived: bool,
    /// Until when delays on the screen have run.
    passed: f64,
    width: Width,
    typing: Option<Typing>,
    spare: TextEdit,
    /// Lists the values and what happened under the screen.
    lists_values: bool,
    steps: Vec<String>,
    shifts: [Live<[f32; 2]>; 2],
    fade: Live<f32>,
    /// How dark the screen is under a frame on its way.
    shade: Live<f32>,
    place: [f32; 2],
    size: [f32; 2],
    /// The place and size when a drag began.
    held: [f32; 4],
    expanded: bool,
    /// The room for the screen while expanded.
    room: [f32; 2],
    display: f32,
    hint: Option<f64>,
    pub(super) message: Option<(String, f64)>,
    /// What the last event did.
    pub(super) outcome: play::Step,
    pub(super) tape: Option<recording::Tape>,
    pub(super) watch: Option<recording::Watch>,
    clickable: bool,
    /// The pointer is on a layer that can be dragged.
    draggable: bool,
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

/// Plays from a screen.
pub(super) fn open(s: &mut Ink, first: &str, tx: &mut Tx, snapshot: ink_owner::Snapshot) {
    s.cancel_preview();
    recording::discard(s);
    s.open = None;
    let session = Session::new(first);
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
    let screen = snapshot.scene.get(first).map_or(FIRST, |item| {
        let mut height = item.local.height;
        if ink().wet.is_some()
            && item
                .node
                .design
                .scroll()
                .is_some_and(|scroll| scroll.axes()[1])
            && let Some(fold) = item.node.design.fold()
        {
            height = height.min(fold);
        }
        [item.local.width, height]
    });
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
        cue: None,
        crew: Arc::new(()),
        pointer: None,
        scroll: scroll::Gesture::default(),
        drop_at: None,
        drop_age: Live::new(0.),
        flight: None,
        arrived: false,
        passed: tx.clock(),
        width: Width::Drawn,
        typing: None,
        spare: TextEdit::default(),
        lists_values: false,
        steps: vec![],
        shifts: [Live::new([0.; 2]), Live::new([0.; 2])],
        fade: Live::new(1.),
        shade: Live::new(0.),
        place,
        size,
        held: [0.; 4],
        expanded: !fits,
        room: [0.; 2],
        display: tx.scale(),
        hint: None,
        message: None,
        outcome: play::Step::default(),
        tape: None,
        watch: None,
        clickable: false,
        draggable: false,
        moves: false,
    });
    flight::begin(s, tx, flight::Route::Open);
    keep_focus(tx);
}

/// Beside the right panel, as large as the free part of the canvas allows, and whether that is
/// enough. A small window has no room between its panels.
fn first_place(s: &Ink, screen: [f32; 2]) -> ([f32; 2], [f32; 2], bool) {
    let gutter = ink().gutter;
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    if ink().wet.is_some() {
        let available = width - left - right;
        let h = (height - 150.).clamp(240., 600.) - header_height();
        let w = (h * screen[0] / screen[1].max(1.))
            .round()
            .clamp(260., 460.)
            .min(available.max(240.));
        return (
            [(width - right - w).max(gutter), top.max(70.)],
            [w - 2., h],
            available >= 240. && height >= 310.,
        );
    }
    let free = [
        width - left - right,
        height - top - bottom - header_height(),
    ];
    let most = [
        FIRST[0].max(free[0] * 0.55).min(free[0]),
        FIRST[1].min(free[1]),
    ];
    let ratio = (most[0] / screen[0]).min(most[1] / screen[1]).min(1.);
    let size = [0, 1].map(|axis| (screen[axis] * ratio).max(LEAST[axis]).round());
    let x = (width - right - size[0]).max(gutter);
    let fits = free[0] >= LEAST[0] && free[1] >= LEAST[1];
    ([x, top], size, fits)
}

pub fn close(s: &mut Ink, tx: &mut Tx) {
    recording::discard(s);
    if !flight::begin(s, tx, flight::Route::Close) {
        s.ext.prototype.player = None;
    }
    tx.blur();
}

impl Player {
    /// Drops what belongs to the screen that was open.
    pub(super) fn forget(&mut self) {
        self.tape = None;
        self.watch = None;
        self.view = None;
        self.running = None;
        self.cue = None;
        self.hint = None;
        self.drop_at = None;
        self.flight = None;
        self.scroll = scroll::Gesture::default();
        self.message = None;
        self.clickable = false;
        self.draggable = false;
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
        let still = self.picture(shot).map(|drawn| &drawn.still);
        if let Some(still) = still.filter(|still| still.between.is_none()) {
            return Some(still.size);
        }
        let local = self.scene.get(&shot.screen)?.local;
        Some([local.width, local.height])
    }

    /// Lays screens out as designed, which is how tests see them.
    pub(super) fn as_drawn(&mut self) {
        self.width = Width::Drawn;
    }

    fn viewport(&self) -> Viewport {
        Viewport::new(self.stage(), self.display)
    }

    /// Points per unit of a screen.
    pub(super) fn ratio(&self, screen: [f32; 2]) -> f32 {
        self.viewport().ratio(screen)
    }

    /// Where a screen goes on the stage, on whole pixels so it stays sharp.
    pub(super) fn spot(&self, screen: [f32; 2]) -> [f32; 4] {
        let mut area = self.viewport().spot(screen);
        area[1] += self.scroll.over;
        area
    }

    /// A place on the stage as a point of the current screen.
    pub(super) fn point(&self, at: [f32; 2]) -> Option<Point> {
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
    pub(super) fn settle(&mut self, now: f64) {
        while self.lay_out(now) {
            let Some(view) = self.view.clone() else {
                break;
            };
            let from = self.session.shot();
            let step = self.session.settle(&Stage {
                document: &self.document,
                scene: &self.scene,
                view: &view,
            });
            self.follow(step, from, now);
        }
        self.take_cue(now);
    }

    /// Begins the transition that waited for this view.
    fn take_cue(&mut self, now: f64) {
        let Some((cue, view)) = self.cue.take().zip(self.view.clone()) else {
            return;
        };
        if !self.animates() {
            return;
        }
        if !self.is_moving() {
            self.ease(cue, view, now);
            return;
        }
        let viewport = self.viewport();
        if let Some(running) = &mut self.running
            && running.since.is_none()
        {
            running.to = view.shot().clone();
            running.reel = Some(Reel::new(
                self.document.clone(),
                [cue.from, view],
                running.course.clone(),
                viewport,
                now,
            ));
        }
    }

    /// Moves the layers of a screen that stays to how they look now.
    fn ease(&mut self, cue: Cue, view: Arc<View>, now: f64) {
        let Cue {
            mut from,
            mut transition,
        } = cue;
        let goal = view.shot().clone();
        if *from.shot() == goal || transition.kind == Motion::Instant || transition.ms <= 0. {
            return;
        }
        // After an edit, what the pointer holds begins again although it already shows.
        if self.running.is_none() && self.shown == goal {
            return;
        }
        let mut asked = now;
        let mut left = self.left(from.shot());
        if let Some(running) = &mut self.running {
            let [to, start] = running.ends();
            if *to == goal {
                return;
            }
            let turns = *start == goal;
            let moved = running.since.is_some()
                && match &running.reel {
                    Some(reel) => reel.showing().is_some(),
                    None => true,
                };
            match (turns, moved) {
                (true, true) => {
                    turn_back(running, now);
                    return;
                }
                (true, false) => {
                    self.rest(goal, left);
                    return;
                }
                // Nobody saw it begin, so the next one takes its place.
                (false, false) if running.since.is_none() => {
                    if let Some(before) = running.stays.take() {
                        from = before;
                    }
                    left = running.left.take();
                    asked = running.asked;
                }
                (false, _) => {}
            }
        }
        let matches = transition.kind == Motion::Morph;
        if !matches {
            transition.kind = Motion::Dissolve;
        }
        let screen = goal.screen.clone();
        let step = Move {
            from: screen.clone(),
            to: screen,
            transition,
            reversed: false,
        };
        let mut running = Running::new(step, from.shot().clone(), goal, left, asked);
        running.stays = Some(from.clone());
        running.reel = matches.then(|| {
            Reel::new(
                self.document.clone(),
                [from, view],
                running.course.clone(),
                self.viewport(),
                now,
            )
        });
        self.running = Some(running);
    }

    /// What is on show, unless that is simply the picture of `from`.
    fn left(&self, from: &Shot) -> Option<Still> {
        let picture = |shot: &Shot| self.picture(shot).map(|drawn| drawn.still.clone());
        let other = |shot: &Shot| (shot != from).then(|| picture(shot)).flatten();
        let Some(running) = &self.running else {
            return other(&self.shown);
        };
        if let Some(still) = running.reel.as_ref().and_then(Reel::showing) {
            return Some(still.clone());
        }
        let arrives = running.reel.is_none() && running.progress >= 0.5;
        if (arrives || running.from.top_only) && !running.to.top_only {
            return other(&running.to);
        }
        running.left.clone().or_else(|| other(&running.from))
    }

    /// Whether another screen or a frame is arriving, which takes no input until it has.
    fn is_moving(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| running.stays.is_none())
    }

    /// Ends what is running at a picture. Until that is drawn, what is on show stays.
    fn rest(&mut self, shot: Shot, still: Option<Still>) {
        self.running = None;
        if self.picture(&shot).is_some() {
            self.shown = shot;
        } else if let Some(still) = still {
            self.shown = shot.clone();
            self.drawn.push(Drawn {
                shot,
                revision: u64::MAX,
                scale: 0.,
                stamp: 0,
                still,
            });
        }
    }

    /// Lays out the current screen unless it is. True when it did.
    fn lay_out(&mut self, now: f64) -> bool {
        self.fit();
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
            .flat_map(|view| play::next_screens(&self.document, view));
        self.next = next.take(AHEAD).collect();
        true
    }

    /// Gives the screen the room it has, when it scrolls or follows the width of the player.
    fn fit(&mut self) {
        if self.stage().iter().all(|side| *side > 0.) {
            let room = self.room_for(self.session.screen());
            self.session.resize(room);
        }
    }

    fn room_for(&self, screen: &str) -> Option<Room> {
        let [across, down] = self.stage();
        let item = self.scene.get(screen)?;
        let scrolls = item.node.design.scroll();
        let width = match self.width {
            Width::Drawn => None,
            Width::Player => Some(across),
            Width::Fixed(width) => Some(width),
        };
        let ratio = (across / width.unwrap_or(item.local.width)).min(1.);
        let needed = width.is_some() || scrolls.is_some_and(|scroll| scroll.axes()[1]);
        needed.then(|| Room {
            width,
            height: (down / ratio).round(),
        })
    }

    /// Keeps the text field on the layer that takes typing.
    fn follow_focus(&mut self) {
        if let Some((view, layer)) = self.view.as_ref().zip(self.session.focus())
            && view.text_of(layer).is_none()
        {
            self.session.set_focus(None);
        }
        let focus = self.session.focus().map(str::to_owned);
        if self.typing.as_ref().map(|typing| &typing.layer) == focus.as_ref() {
            if let (Some(view), Some(typing)) = (&self.view, &mut self.typing)
                && let Some(value) = view.typed(&self.document, &typing.layer)
                && value != typing.value
                && !typing.edit.is_composing()
            {
                typing.edit.replace_text(value.clone());
                typing.value = value;
            }
            return;
        }
        self.typing = focus.zip(self.view.clone()).map(|(layer, view)| {
            let mut edit = TextEdit::default();
            let value = view.typed(&self.document, &layer).unwrap_or_default();
            edit.replace_text(value.clone());
            Typing { layer, edit, value }
        });
    }

    /// Lets something happen to the current screen, and shows it. `at` is a place on the stage.
    /// Returns a web address to open.
    pub(super) fn act(
        &mut self,
        at: [f32; 2],
        now: f64,
        event: impl FnOnce(&mut Session, &Stage, Point) -> play::Step,
    ) -> Option<String> {
        self.outcome = play::Step::default();
        self.settle(now);
        let (point, view) = (self.point(at)?, self.view.clone()?);
        let from = self.session.shot();
        let stage = Stage {
            document: &self.document,
            scene: &self.scene,
            view: &view,
        };
        let mut step = event(&mut self.session, &stage, point);
        let address = step.address.take();
        self.outcome = step.clone();
        self.follow(step, from, now);
        self.settle(now);
        address
    }

    /// Lets the delays on the screen run, which wait while it moves. True when one ended.
    fn wait(&mut self, now: f64) -> bool {
        let ms = ((now - std::mem::replace(&mut self.passed, now)) * 1000.) as f32;
        if self.flight.is_some() {
            return false;
        }
        if self.running.is_none() {
            self.session.advance(ms);
        }
        let ms = recording::time(self, ms);
        let screen = self.session.screen().to_owned();
        let mut left = ms;
        let mut ended = false;
        while self.running.is_none() && self.session.due().is_some_and(|due| due <= left) {
            self.act([0.; 2], now, |session, stage, _| {
                let (step, rest) = session.pass(stage, left);
                left = rest;
                step
            });
            ended = true;
        }
        if let (None, Some(view)) = (&self.running, self.view.clone()) {
            let stage = Stage {
                document: &self.document,
                scene: &self.scene,
                view: &view,
            };
            self.session.pass(&stage, left);
        }
        if self.running.is_none() {
            left = 0.;
        }
        recording::passed(self, &screen, ms, left, ended);
        ended
    }

    /// Follows the pointer over the stage, or off it. True when that shows.
    pub(super) fn track(&mut self, at: Option<[f32; 2]>, now: f64) -> bool {
        // A test that plays has the pointer.
        if self.watch.is_some() {
            return false;
        }
        self.pointer = at;
        if self.is_moving() {
            return false;
        }
        self.arrived = false;
        let before = self.session.shot();
        let told = self.message.is_some();
        self.act(at.unwrap_or_default(), now, |session, stage, point| {
            session.point(stage, at.map(|_| point))
        });
        let told = self.message.is_some() != told;
        let point = at.and_then(|at| self.point(at));
        let over = self.view.as_ref().zip(point);
        let over = over.is_some_and(|(view, point)| view.reacts(point));
        let drags = self.view.as_ref().zip(point);
        let drags = drags.is_some_and(|(view, point)| view.drags(point));
        let grabs = std::mem::replace(&mut self.draggable, drags) != drags;
        let turned = std::mem::replace(&mut self.clickable, over) != over || grabs;
        turned || told || self.session.shot() != before
    }

    fn picture(&self, shot: &Shot) -> Option<&Drawn> {
        self.drawn.iter().find(|drawn| drawn.shot == *shot)
    }

    /// Pictures to show now and to have ready, the most urgent first.
    fn wanted(&self) -> [Vec<Shot>; 2] {
        let mut now = vec![];
        if let Some(running) = &self.running {
            now.extend(running.ends().into_iter().cloned());
            if running.reel.is_some() {
                now.truncate(1);
            }
        }
        now.push(self.session.shot());
        // The pointer can leave again, which goes back to how it looked before.
        let before = self.running.as_ref().filter(|r| r.stays.is_some());
        now.extend(before.map(|running| running.ends()[1].clone()));
        // A frame that slides in needs what comes after it as well.
        if let Some(whole) = self.running.as_ref().and_then(Running::whole) {
            now.push(whole);
        }
        let last = self.session.history().next_back();
        let near = self.next.iter().map(String::as_str).chain(last);
        let near = near.map(|screen| Shot {
            room: self.room_for(screen),
            ..self.session.shot_of(screen)
        });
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
            let [width, height] = drawn.still.size.map(|side| side * drawn.scale);
            room -= width * height * 4.;
            needed || drawn.revision == revision && room > 0.
        });
        kept.reverse();
        self.drawn = kept;
    }

    /// Clears what was said about the step before.
    pub(super) fn hush(&mut self) {
        self.message = None;
        self.hint = None;
    }

    /// Ends a move at the screen it leads to.
    fn land(&mut self) {
        if let Some(running) = &self.running {
            let to = running.whole().unwrap_or_else(|| running.ends()[0].clone());
            let still = running.reel.as_ref().and_then(Reel::showing).cloned();
            self.rest(to, still);
        }
    }

    pub(super) fn say(&mut self, message: impl Into<String>, now: f64) {
        self.message = Some((message.into(), now + MESSAGE));
    }

    /// Lists what a step did, for whoever looks at the values.
    fn note(&mut self, step: &play::Step) {
        let Some(layer) = &step.layer else {
            return;
        };
        let name = |id: &str| {
            let node = self.view.as_ref().and_then(|view| view.node(id));
            let node = node.or_else(|| Some(&self.scene.get(id)?.node));
            node.map_or(id.to_owned(), |node| node.name.clone())
        };
        let own = name(layer);
        let note = if step.problem.is_some() {
            tf("{0} could not finish", &[&own])
        } else if let Some(moved) = &step.moved {
            tf("{0} went to {1}", &[&own, &name(&moved.to)])
        } else if let Some(shift) = &step.shifted {
            let words = if shift.reversed {
                "{0} closed {1}"
            } else {
                "{0} opened {1}"
            };
            tf(words, &[&own, &name(&shift.frame)])
        } else {
            tf("{0} reacted", &[&own])
        };
        self.steps.insert(0, note);
        self.steps.truncate(STEPS);
    }

    fn tell(&mut self, problem: Problem, now: f64) {
        let message = match problem {
            Problem::NoInteraction => {
                if self
                    .view
                    .as_ref()
                    .is_some_and(|view| view.hotspots().next().is_none())
                {
                    let seconds = if ink().wet.is_some() { 2.2 } else { MESSAGE };
                    self.message = Some((
                        t("Nothing on this screen is linked yet").into(),
                        now + seconds,
                    ));
                } else {
                    self.hint = Some(now + HINT);
                }
                return;
            }
            Problem::NothingBefore => "There is no earlier screen",
            Problem::MissingScreen { .. } => "The screen this leads to was deleted",
            Problem::HiddenScreen { .. } => "The screen this leads to is hidden",
            Problem::NoVariant { .. } => "There is no such variant to change to here",
            Problem::NewerInk => "This step needs a newer Ink",
            Problem::NothingOpen => "Nothing is open to close",
            Problem::AlreadyShown { .. } => "This opens the screen it is on",
            Problem::NoValue { value } => {
                self.say(tf("There is no value named {0} here", &[&value]), now);
                return;
            }
            Problem::Restless => "This keeps changing under the pointer, so it stopped",
            // Only a run that looks for a layer has the others.
            _ => return,
        };
        self.say(t(message), now);
    }

    /// Shows what a step of the prototype did. `from` is what was on screen before it.
    pub(super) fn follow(&mut self, step: play::Step, from: Shot, now: f64) {
        self.note(&step);
        if let Some(problem) = step.problem {
            self.tell(problem, now);
        }
        // The next screen can have another room.
        self.fit();
        if let Some(shift) = step.shifted.filter(|_| step.moved.is_none()) {
            let to = self.session.shot();
            let screen = self.session.screen().to_owned();
            let slides = shift.transition.kind == Motion::Slide;
            // The frame moves by itself over a screen that stays.
            let [mut under, mut over] = if shift.reversed {
                [to.clone(), from.clone()]
            } else {
                [from.clone(), to.clone()]
            };
            under.top_only = false;
            over.top_only = slides;
            let (from, to) = if shift.reversed {
                (over, under)
            } else {
                (under, over)
            };
            let step = Move {
                from: screen.clone(),
                to: screen,
                transition: shift.transition,
                reversed: shift.reversed,
            };
            let left = self.left(&from).filter(|_| !from.top_only);
            if self.picture(&from).is_some() || left.is_some() || slides && shift.reversed {
                self.running = Some(Running::new(step, from, to, left, now));
                self.arrived = true;
            }
            self.cue = None;
            return;
        }
        if let Some(step) = step.moved {
            self.clickable = false;
            self.arrived = true;
            let view = self.view.clone().filter(|view| *view.shot() == from);
            let view = view.filter(|_| step.transition.kind == Motion::Morph);
            self.cue = view.map(|from| Cue {
                from,
                transition: step.transition,
            });
            // A change just before the move may not have been drawn.
            let from = if self.picture(&from).is_some() {
                from
            } else {
                self.shown.clone()
            };
            let left = self.left(&from);
            let to = self.session.shot();
            self.running = Some(Running::new(step, from, to, left, now));
            return;
        }
        if let Some((transition, view)) = step.eased.zip(self.view.clone())
            && *view.shot() == from
            && !self.is_moving()
        {
            // Several changes in a row are one motion from the first look to the last.
            let from = self.cue.take().map_or(view, |cue| cue.from);
            self.cue = Some(Cue { from, transition });
        }
    }

    /// Puts both screens where they are when a move is this far along.
    fn pose(&self, step: &Move, progress: f32) {
        let mut stage = self.stage();
        if step.transition.kind == Motion::Push
            && ink().wet.is_some()
            && let Some(running) = &self.running
            && let Some(from) = self.size_of(&running.from)
            && let Some(to) = self.size_of(&running.to)
        {
            stage[0] = (self.spot(from)[2] + self.spot(to)[2]) / 2. + 60.;
        }
        let (shifts, opacity) = step.pose(progress);
        for (live, shift) in self.shifts.iter().zip(shifts) {
            live.set([shift[0] * stage[0], shift[1] * stage[1]]);
        }
        self.fade.set(opacity);
        let along = if step.reversed {
            1. - progress
        } else {
            progress
        };
        self.shade.set(along);
    }

    /// Whether transitions play, going by the system's setting and the player's own switch.
    fn animates(&self) -> bool {
        self.moves || !settings::reduced_motion()
    }
}

#[derive(Clone, Copy)]
struct Viewport {
    stage: [f32; 2],
    display: f32,
    max_zoom: f32,
}

impl Viewport {
    fn new(stage: [f32; 2], display: f32) -> Self {
        Self {
            stage,
            display,
            max_zoom: if ink().wet.is_some() { 3. } else { 1. },
        }
    }

    fn ratio(self, [width, height]: [f32; 2]) -> f32 {
        (self.stage[0] / width)
            .min(self.stage[1] / height)
            .min(self.max_zoom)
    }

    fn spot(self, screen: [f32; 2]) -> [f32; 4] {
        let ratio = self.ratio(screen);
        let snap = |value: f32| (value * self.display).round() / self.display;
        let [width, height] = screen.map(|side| snap(side * ratio));
        [
            snap((self.stage[0] - width) / 2.),
            snap((self.stage[1] - height) / 2.),
            width,
            height,
        ]
    }
}

/// Runs a transition back to where it came from, from where it is now.
fn turn_back(running: &mut Running, now: f64) {
    let reel = running.reel.as_mut();
    let at = reel.as_ref().and_then(|reel| reel.progress());
    running.course = running.course.turned(at.unwrap_or(running.progress));
    running.since = Some(now);
    if let Some(reel) = reel {
        reel.turn(running.course.clone());
        running.left = None;
    }
}

fn with(s: &mut Ink, change: impl FnOnce(&mut Player)) {
    if let Some(player) = &mut s.ext.prototype.player {
        change(player);
    }
}

fn back(s: &mut Ink, tx: &mut Tx) {
    let now = tx.clock();
    recording::interrupt(s);
    with(s, |player| {
        // The player says why when there is nothing to go back to.
        let _ = recording::back(player, now);
    });
    keep_focus(tx);
}

fn restart(s: &mut Ink, tx: &mut Tx) {
    with(s, |player| {
        let fade = ink().wet.is_some()
            && player.animates()
            && !recording::is_on(player)
            && player.watch.is_none();
        let from = player.shown.clone();
        recording::restart(player);
        if fade && player.picture(&from).is_some() {
            player.fit();
            let to = player.session.shot();
            if from != to {
                let step = Move {
                    from: from.screen.clone(),
                    to: to.screen.clone(),
                    reversed: false,
                    transition: Transition {
                        ms: 260.,
                        ..Transition::default()
                    },
                };
                player.running = Some(Running::new(step, from, to, None, tx.clock()));
            }
        }
    });
    keep_focus(tx);
}

fn press(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    if flight::leaving(s) {
        return;
    }
    let now = tx.clock();
    let at = [d.x, d.y];
    if scroll::drag(s, d, tx) {
        return;
    }
    match d.phase {
        Phase::Down => {
            keep_focus(tx);
            if recording::interrupt(s) {
                return;
            }
            with(s, |player| {
                player.pointer = Some(at);
                if player.is_moving() {
                    // Finish on the destination without replaying a rapid second click on it.
                    if ink().wet.is_some() {
                        player.land();
                    }
                    return;
                }
                player.hush();
                // It meets what the layer shows under the pointer.
                player.track(Some(at), now);
                if !player.is_moving() {
                    recording::press(player, at, now);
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
        address = recording::release(player, at, now);
        if player.outcome.moved.is_some() && player.animates() && ink().wet.is_some() {
            player.drop_at = Some((at, now));
            player.drop_age.set(0.);
            tx.wake_at(now);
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
        recording::discard(s);
        s.ext.prototype.player = None;
        return true;
    }
    let mut changed = flight::poll(s, now, tx);
    let Some(player) = &mut s.ext.prototype.player else {
        return true;
    };
    player.display = tx.scale();
    let calm = !player.animates();
    player.session.set_calm(calm);
    if s.owner.revision() != player.revision() {
        let snapshot = s.owner.snapshot();
        let previous = (
            std::mem::replace(&mut player.document, snapshot.document),
            std::mem::replace(&mut player.scene, snapshot.scene),
            player.view.take(),
        );
        s.renderer.discard(previous);
        player.failed.clear();
        if ink().wet.is_some()
            && !recording::is_on(player)
            && player.watch.is_none()
            && player.scene.get(player.session.screen()).is_none()
        {
            s.ext.prototype.player = None;
            s.say(t("The sheet you were playing is gone"), "");
            return true;
        }
        // The screen can have another size, so the pointer is elsewhere on it.
        player.arrived = true;
        changed = true;
    }
    player.settle(now);
    changed |= scroll::poll(player, now, tx);
    if let Some((_, since)) = player.drop_at {
        let age = ((now - since) / 0.45) as f32;
        if calm || age >= 1. || ink().wet.is_none() {
            player.drop_at = None;
            changed = true;
        } else {
            player.drop_age.set(age);
            tx.wake_at(now);
        }
    }
    changed |= advance(player, now, tx);
    let typing = player.typing.as_ref().map(|typing| typing.layer.clone());
    player.follow_focus();
    let next = player.typing.as_ref().map(|typing| typing.layer.clone());
    if typing != next {
        changed = true;
        tx.focus(if next.is_some() { FIELD } else { STAGE }, false);
    }
    if player.arrived && !player.is_moving() {
        changed |= player.track(player.pointer, now);
    }
    changed |= player.wait(now);
    if player.running.is_none() && player.session.is_moving() {
        tx.wake_at(now);
    }
    let passes = player.running.is_none() && player.watch.is_none();
    if let Some(due) = player.session.due().filter(|_| passes) {
        tx.wake_at(now + f64::from(due) / 1000.);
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
    // One that a delay began just now can have all its pictures, so no thread asks for a frame.
    let is_new = |running: &Running| running.since.is_none() && running.asked == now;
    if player.running.as_ref().is_some_and(is_new) {
        tx.wake_at(now);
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
    // Something else changed the screen at once meanwhile.
    let current = player.session.shot();
    if running.stays.is_some()
        && *running.ends()[0] != current
        && player.picture(&current).is_some()
    {
        player.rest(current, None);
        return true;
    }
    if running.reel.is_some() {
        return roll(player, now, tx);
    }
    let course = running.course.clone();
    if !animates && running.since.is_some() {
        player.land();
        return true;
    }
    let Some(since) = running.since else {
        // Wait on the old screen until the next one is drawn, or can't be.
        let ready = |shot: &Shot| {
            let mut failed = player.failed.iter();
            player.picture(shot).is_some() || failed.any(|(failed, ..)| failed == shot)
        };
        let whole = running.whole().is_none_or(|whole| ready(&whole));
        let both = whole && (!running.from.top_only || ready(&running.from));
        if !ready(&running.to) || !both {
            return false;
        }
        player.pose(&course.step, 0.);
        if !animates || course.length() <= 0. {
            player.land();
        } else {
            if let Some(running) = &mut player.running {
                running.since = Some(now);
            }
            tx.wake_at(now);
        }
        return true;
    };
    let elapsed = ((now - since) * 1000.) as f32;
    let progress = course.at(elapsed);
    player.pose(&course.step, progress);
    if elapsed >= course.length() {
        player.land();
        return true;
    }
    if let Some(running) = &mut player.running {
        running.progress = progress;
    }
    tx.wake_at(now);
    false
}

/// Moves a matched motion on. True when another picture shows.
fn roll(player: &mut Player, now: f64, tx: &mut Tx) -> bool {
    let animates = player.animates();
    let Some(goal) = player.running.as_ref().map(|r| r.ends()[0].clone()) else {
        return false;
    };
    let failed = player.failed.iter().any(|(failed, ..)| *failed == goal);
    let drawn = failed || player.is_lost() || player.picture(&goal).is_some();
    let Some(running) = &mut player.running else {
        return false;
    };
    let Some(reel) = &mut running.reel else {
        return false;
    };
    let over = !animates || reel.is_stuck(now);
    let since = running.since.unwrap_or(now);
    if running.since.is_none() {
        let latest = Reel::latest(running.asked);
        if !over && !reel.is_ready() && now < latest {
            tx.wake_at(latest);
            return false;
        }
        running.since = Some(now);
    }
    let elapsed = ((now - since) * 1000.) as f32;
    let over = over || elapsed >= running.course.length();
    if over && drawn {
        player.land();
        return true;
    }
    let changed = reel.show(elapsed);
    if let Some(progress) = reel.progress() {
        running.progress = progress;
    }
    player.fade.set(reel.cover(elapsed));
    if !over {
        tx.wake_at(now);
    }
    changed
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
    let reel = player.running.as_ref().and_then(|r| r.reel.as_ref());
    let lanes = if reel.is_some() { 1 } else { 2 };
    if let Some(reel) = reel {
        reel.hire(&player.crew, &s.link);
    }
    // A motion needs the cores more than the screens after it do.
    for (lane, shots) in wanted.into_iter().enumerate().take(lanes) {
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
                    .then(|| view.picture(&document, scale))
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
                    // While someone scrolls or types, the latest picture is better than none.
                    let still = player.running.is_none() && !shot.top_only;
                    if lane == 0 && still && shot.screen == player.session.screen() {
                        player.shown = shot.clone();
                    }
                    player.drawn.push(Drawn {
                        shot,
                        revision,
                        scale,
                        stamp,
                        still: Still {
                            pixels: Pixels::from_shared(width, height, rgba),
                            size,
                            between: None,
                        },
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
        let arrived = |running: &Running| running.since.is_some() && running.reel.is_none();
        player.running.as_ref().is_none_or(arrived)
            && (player.is_lost()
                || player.picture(&shot).is_some_and(fresh)
                || player.failed.iter().any(|(failed, ..)| *failed == shot))
    })
}

/// What a key is called in a trigger.
pub(super) fn key_name(key: &Key) -> Option<String> {
    let name = match key {
        Key::Text(text) if text == " " => "Space",
        Key::Text(text) => return Some(text.to_lowercase()).filter(|text| ink_model::is_key(text)),
        Key::Enter => "Enter",
        Key::Escape => "Escape",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        _ => return None,
    };
    Some(name.into())
}

/// Gives a key to the design. True when it does something with it.
fn play_key(s: &mut Ink, name: &str, tx: &mut Tx) -> bool {
    let now = tx.clock();
    let mut used = false;
    with(s, |player| {
        used = player.view.as_ref().is_some_and(|view| view.uses_key(name));
        // A move takes the screen with its keys away.
        if used && !player.is_moving() {
            player.hush();
            recording::key(player, name, now);
        }
    });
    used
}

/// Keys while the stage has focus. The rest of the editor gets every other key.
fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.mods.cmd || e.mods.alt {
        return false;
    }
    if !matches!(e.key, Key::Modifier { .. }) && recording::interrupt(s) {
        return true;
    }
    if let Some(name) = key_name(&e.key).filter(|_| !e.mods.shift || matches!(e.key, Key::Text(_)))
        && play_key(s, &name, tx)
    {
        return true;
    }
    match &e.key {
        Key::Escape => {
            let now = tx.clock();
            let mut used = false;
            with(s, |player| used = recording::dismiss(player, now));
            let expanded = s.ext.prototype.player.as_ref().is_some_and(|p| p.expanded);
            if used {
                return true;
            }
            if expanded && ink().wet.is_none() {
                toggle_expanded(s, tx);
            } else {
                close(s, tx);
            }
        }
        Key::Backspace | Key::Left => back(s, tx),
        Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End => {
            scroll::key(s, &e.key, tx)
        }
        Key::Text(text) if text.eq_ignore_ascii_case("l") => {
            let now = tx.clock();
            with(s, |player| player.tell(Problem::NoInteraction, now));
        }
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
pub(super) fn keep_focus(tx: &mut Tx) {
    tx.focus(STAGE, false);
}

/// Runs before the editor's shortcuts. While the player hides the editor, only a few of them may
/// act on it.
pub fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let expanded = s.ext.prototype.player.as_ref().is_some_and(|p| p.expanded);
    if flight::leaving(s) {
        return expanded || tx.focused() == Some(STAGE);
    }
    if s.ext.prototype.player.is_some()
        && (expanded || tx.focused() == Some(STAGE))
        && !tx.text_focused()
        && e.mods.cmd
        && !e.mods.alt
        && !e.mods.shift
        && matches!(e.key, Key::Enter)
    {
        toggle_expanded(s, tx);
        return true;
    }
    if !expanded {
        return false;
    }
    if tx.text_focused() {
        let edits = match &e.key {
            Key::Command(letter) => {
                matches!(
                    letter.to_ascii_lowercase(),
                    'a' | 'c' | 'v' | 'x' | 'z' | 'y' | 's'
                )
            }
            _ => true,
        };
        return !edits;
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
    with(s, Player::land);
    if s.ext.prototype.player.as_ref().is_some_and(|p| p.expanded) {
        if !flight::begin(s, tx, flight::Route::Shrink) {
            with(s, |player| player.expanded = false);
        }
    } else {
        with(s, |player| player.expanded = true);
        flight::begin(s, tx, flight::Route::Expand);
    }
    keep_focus(tx);
}

/// Keeps the player reachable in the window.
fn within(s: &Ink, [x, y]: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let [width, height] = s.view.size;
    let top = s.insets()[1];
    [
        x.clamp(0., (width - size[0]).max(0.)),
        y.clamp(top, (height - header_height()).max(top)),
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
            let most = [width - x, height - y - header_height()];
            let least = if ink().wet.is_some() {
                [238., 240. - header_height()]
            } else {
                LEAST
            };
            player.size = [
                (w + by[0]).min(most[0]).max(least[0]),
                (h + by[1]).min(most[1]).max(least[1]),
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

fn header(s: &Ink, player: &Player, layer: &mut Vec<El>) -> El {
    let k = kit();
    let wet = ink().wet.is_some();
    let screen = player.session.screen();
    let name = player.scene.get(screen).map(|item| item.node.name.clone());
    let name = name.unwrap_or_else(|| t("Deleted screen").into());
    let name = recording::title(player).unwrap_or(name);
    let records = recording::is_on(player);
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
            .child(icon(&BACK, 16.).color(if wet {
                k.c.text_base.alpha(0.35)
            } else {
                k.c.text_faint.alpha(0.5)
            }))
    };
    let full = player.expanded;
    let restart_button = || tool("player-restart", &RESTART, "Restart", restart);
    let mut head = row()
        .key("player-header")
        .w_full()
        .h(if full && !wet {
            place::BAR
        } else {
            header_height()
        })
        .shrink_by(0.)
        .px(if full { 3. } else { 8. })
        .gap(2.)
        .items_center()
        .child(back_button);
    if !full || wet {
        head = head.child(restart_button());
    }
    if records {
        head = head.children(recording::badge());
    } else {
        head = head.child(
            text(name)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .px(6.)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
        if full && !wet && player.watch.is_none() {
            head = head.children(screen_count(player));
        }
    }
    if full {
        if !wet {
            head = head.child(restart_button());
        } else if !records {
            head = head.child(tool(
                "player-show-links",
                &icons::LINK,
                "Show links",
                show_links,
            ));
        }
        head = if records {
            head.child(tool(
                "player-expand",
                &SHRINK,
                "Shrink the player",
                toggle_expanded,
            ))
        } else {
            head.child(options(s, player, layer))
        };
        if wet {
            return head.child(tool("player-close", &icons::CLOSE, "Close player", close));
        }
        let stop = keyboard_button(
            k.interactive(
                row()
                    .key("player-close")
                    .size(93., 26.)
                    .role("button")
                    .label(t("Stop playing"))
                    .fill(k.c.bg_button_neutral)
                    .center()
                    .on_press(close)
                    .child(
                        text(t("Stop playing"))
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    ),
            ),
        );
        return head.child(stop);
    }
    if !records {
        head = head.child(options(s, player, layer)).child(tool(
            "player-locate",
            &LOCATE,
            "Show on canvas",
            locate,
        ));
    }
    head.child(tool(
        "player-expand",
        &icons::FIT,
        "Fill the window",
        toggle_expanded,
    ))
    .child(tool("player-close", &icons::CLOSE, "Close player", close))
    .cursor(Cursor::Grab)
    .on_drag(carry)
}

fn screen_count(player: &Player) -> Option<El> {
    let mut count = 0;
    let mut current = None;
    for id in &player.document.roots {
        if play::shows(&player.scene, id) {
            count += 1;
            if id == player.session.screen() {
                current = Some(count);
            }
        }
    }
    let k = kit();
    let label = tf("{0} of {1}", &[&current?.to_string(), &count.to_string()]);
    Some(text(label).font(k.ty.mono).color(k.c.text_muted))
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
        (left..=left + width).contains(&x) && (top..=top + height + header_height()).contains(&y)
    })
}

/// A screen on the stage. During a move, `side` is 0 for the lower and 1 for the upper one.
fn paper(player: &Player, shot: &Shot, side: Option<usize>) -> Option<El> {
    let running = player.running.as_ref();
    let left = running.filter(|running| running.from == *shot && !shot.top_only);
    let left = left.and_then(|running| running.left.clone());
    let still = left.or_else(|| player.picture(shot).map(|drawn| drawn.still.clone()));
    // Both can be of the same screen.
    let twice = side == Some(1) && running.is_some_and(|r| r.from.screen == r.to.screen);
    let key = if shot.top_only {
        "screen-top".to_owned()
    } else if twice {
        "screen-over".to_owned()
    } else {
        format!("screen/{}", shot.screen)
    };
    let mut paper = match &still {
        Some(still) => print(player, key, still),
        None => sheet(key, player.spot(player.size_of(shot)?)),
    };
    if !shot.top_only && still.is_none_or(|still| still.between.is_none()) {
        paper = paper.fill(kit().c.white);
    }
    if let Some(side) = side {
        paper = paper.live_offset(&player.shifts[side]);
        if side == 1 {
            paper = paper.live_opacity(&player.fade);
        }
    }
    Some(paper)
}

fn sheet(key: String, [x, y, width, height]: [f32; 4]) -> El {
    el().key(key)
        .absolute(x, y)
        .size(width, height)
        .pixel_snap(false)
        .instant_changes()
}

/// A picture where it goes on the stage.
fn print(player: &Player, key: String, still: &Still) -> El {
    let Some((sizes, along)) = still.between else {
        return sheet(key, player.spot(still.size)).pixels(&still.pixels);
    };
    let ([x, y], ratio) = motion::between(player.viewport(), sizes, along);
    // Whole pixels, as the picture has.
    let snap = |value: f32| (value * player.display).round() / player.display;
    let [width, height] = still.size.map(|side| snap(side * ratio));
    sheet(key, [x, y, width, height]).pixels(&still.pixels)
}

/// A matched motion at its latest picture, under what is left of the one before. `None` while it
/// has no picture yet.
fn moving(player: &Player, running: &Running) -> Option<[Option<El>; 2]> {
    let still = running.reel.as_ref()?.showing()?;
    let picture = |key: String, still: &Still| {
        let picture = print(player, key, still);
        if still.between.is_some() {
            return picture;
        }
        picture.fill(kit().c.white)
    };
    let left = running.left.as_ref();
    let left = left.map(|left| picture("screen-left".into(), left).live_opacity(&player.fade));
    let key = format!("screen/{}", running.to.screen);
    Some([Some(picture(key, still)), left])
}

/// Darkens the screen while a frame that does so slides over it.
fn shade(player: &Player, under: &Shot, over: &Shot) -> Option<El> {
    let dims = over.sheets.last().is_some_and(|sheet| sheet.overlay.dim);
    let slide = ink().wet.is_some()
        && !over.top_only
        && player.running.as_ref()?.course.step.transition.kind == Motion::Slide;
    if !slide && (!over.top_only || !dims) {
        return None;
    }
    let [x, y, width, height] = player.spot(player.size_of(if slide { under } else { over })?);
    Some(
        el().key("screen-shade")
            .absolute(x, y)
            .size(width, height)
            .instant_changes()
            .fill(kit().c.black.alpha(if slide { 0.6 } else { 0.4 }))
            .live_opacity(&player.shade),
    )
}

/// The field that takes typing, over the text it changes. The picture draws the text, and this
/// has the caret, the selection and the input method.
fn typing(player: &Player) -> Option<El> {
    let Typing { layer, edit, .. } = player.typing.as_ref()?;
    let view = player.view.as_ref()?;
    let item = view.text_of(layer)?;
    let slide = view.slide();
    let size = [slide.width, slide.height];
    let [left, top, ..] = player.spot(size);
    let ratio = player.ratio(size);
    let area = item.bounds;
    let style = typography::field_style(&item.node, Some(item), ratio);
    let (inset, width) = typography::field_box(&item.node, area.width * ratio, ratio);
    let caret = ink().selection;
    let mut field = crate::overlay::field_marks(text_input(edit, style), caret)
        .key(FIELD)
        // The picture lacks what an input method is still making up.
        .color(if edit.is_composing() {
            caret
        } else {
            caret.alpha(0.)
        })
        .no_focus_ring()
        .w(width)
        .label(item.node.name.clone())
        .on_edit(|s: &mut Ink| match &mut s.ext.prototype.player {
            Some(Player {
                typing: Some(typing),
                ..
            }) => &mut typing.edit,
            Some(player) => &mut player.spare,
            None => &mut s.ext.prototype.spare,
        })
        .on_input_change(|s: &mut Ink, tx| typed(s, tx))
        .on_input_key(field_key);
    field = typography::field(field, &item.node, Some(area.height), ratio);
    let lines = item.text.as_ref().map_or(1, |text| text.lines.len());
    let tall = area.height > item.node.font_size * 2.5;
    if lines > 1 || tall && !item.node.hugs_text() {
        field = field.return_inserts_newline(true);
    } else {
        field = field.single_line();
    }
    Some(
        el().key("player-typing")
            .absolute(left + area.x * ratio + inset, top + area.y * ratio)
            .instant_changes()
            .child(field),
    )
}

fn typed(s: &mut Ink, tx: &mut Tx) {
    let now = tx.clock();
    recording::interrupt(s);
    with(s, |player| {
        let Some(typing) = &player.typing else {
            return;
        };
        let (layer, text) = (typing.layer.clone(), typing.edit.text.to_string());
        recording::fill(player, &layer, &text, now);
        let value = player.view.as_ref();
        let value = value.and_then(|view| view.typed(&player.document, &layer));
        let same = |value: &String| {
            let number = |text: &str| text.trim().parse::<f64>().ok();
            *value == text || number(value).is_some() && number(value) == number(&text)
        };
        // A step can have changed it in answer, and the field follows that later.
        if let (Some(typing), Some(value)) = (&mut player.typing, value.filter(same)) {
            typing.value = value;
        }
    });
}

/// Keys while someone types into the design.
fn field_key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.mods.cmd || e.mods.alt {
        return false;
    }
    if !matches!(e.key, Key::Modifier { .. }) && recording::interrupt(s) {
        return true;
    }
    match &e.key {
        Key::Tab => {
            let back = e.mods.shift;
            with(s, |player| {
                let Some((view, typing)) = player.view.clone().zip(player.typing.as_ref()) else {
                    return;
                };
                let all: Vec<&str> = view.inputs().collect();
                let at = all.iter().position(|id| *id == typing.layer).unwrap_or(0);
                let next = if back { at + all.len() - 1 } else { at + 1 } % all.len().max(1);
                let next = all.get(next).map(|id| (*id).to_owned());
                player.session.set_focus(next);
                player.follow_focus();
            });
            tx.focus(FIELD, false);
            true
        }
        Key::Escape => {
            with(s, |player| {
                player.session.set_focus(None);
                player.follow_focus();
            });
            keep_focus(tx);
            true
        }
        Key::Enter => play_key(s, "Enter", tx),
        _ => false,
    }
}

fn hints(player: &Player) -> Option<El> {
    player.hint?;
    let view = player.view.as_ref()?;
    let size = player.size_of(view.shot())?;
    let [x, y, width, height] = player.spot(size);
    let ratio = player.ratio(size);
    let ink = ink();
    let mut shape = Shape::new();
    for area in view.hotspots() {
        let [x, y, w, h] = [area.x, area.y, area.width, area.height].map(|side| side * ratio);
        let (fill, edge, stroke) = ink
            .wet
            .map_or((ink.selection.alpha(0.16), ink.selection, 1.5), |wet| {
                (wet.blue.alpha(0.4), wet.pale, 2.)
            });
        let filled = shape.rect([x, y, w, h], fill);
        let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        shape = crate::overlay::outline(filled, corners, stroke, edge);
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
        view.is_some_and(|view| view.is_alive())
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
        .px(8.)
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

fn ripple(player: &Player) -> Option<El> {
    let ([x, y], _) = player.drop_at?;
    let wet = ink().wet?;
    let drop =
        rune::ElementShader::new(include_str!("player/drop.wgsl")).live_f32(&player.drop_age);
    Some(
        el().key("player-drop")
            .absolute(x - 22., y - 22.)
            .size(44., 44.)
            .radius(22.)
            .fill(wet.blue)
            .shader(drop),
    )
}

pub(super) fn ink_wave(transition: Transition, progress: &Live<f32>) -> rune::ElementShader {
    let from = transition.from;
    let vertical = matches!(from, Edge::Top | Edge::Bottom);
    let reverse = matches!(from, Edge::Right | Edge::Bottom);
    rune::ElementShader::new(include_str!("player/ink.wgsl"))
        .live_f32(progress)
        .uniform_f32(u8::from(vertical) as f32)
        .uniform_f32(u8::from(reverse) as f32)
        .uniform_f32(transition.ms / 1000.)
}

fn stage(player: &Player) -> El {
    let k = kit();
    let mut stage = el()
        .key(STAGE)
        .clip_soft(0.)
        .fill(ink().canvas)
        .cursor(if player.session.is_dragging() {
            Cursor::Grabbing
        } else if player.draggable {
            Cursor::Grab
        } else if player.clickable {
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
        .on_wheel(wheel)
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
        Some(running) if running.reel.is_some() => {
            let papers = moving(player, running);
            let papers = papers.unwrap_or_else(|| [paper(player, &running.from, None), None]);
            stage = stage.children(papers.into_iter().flatten());
            if let Some(reel) = &running.reel {
                stage = stage.children(reel.trail(player));
            }
        }
        Some(Running {
            course,
            from,
            to,
            since: Some(_),
            ..
        }) => {
            let (under, over) = if course.step.reversed {
                (to, from)
            } else {
                (from, to)
            };
            stage = stage.children(paper(player, under, Some(0)));
            if course.step.transition.kind == Motion::Ink {
                let wave = ink_wave(course.step.transition, &player.shade);
                stage = stage.child(
                    el().key("player-ink")
                        .absolute(0., 0.)
                        .w_full()
                        .h_full()
                        .fill(ink().canvas)
                        .children(paper(player, over, None))
                        .shader(wave),
                );
            } else {
                stage = stage.children(shade(player, under, over)).children(paper(
                    player,
                    over,
                    Some(1),
                ));
            }
        }
        Some(Running { from, .. }) if !from.top_only => {
            stage = stage.children(paper(player, from, None));
        }
        Some(_) => stage = stage.children(paper(player, &player.shown, None)),
        None => stage = stage.children(paper(player, &player.shown, None)),
    }
    // It stays through every move of a frame on top, or it would lose what is typed next.
    stage
        .children(typing(player))
        .children(scroll::indicator(player))
        .children(hints(player))
        .children(ripple(player))
        .children(recording::pointer(player))
        .children(caption(player))
}

/// The values in play and what happened last.
fn values(player: &Player) -> Option<El> {
    let k = kit();
    let view = player.view.as_ref().filter(|_| player.lists_values)?;
    let line = |key: String, name: String, value: String| {
        row()
            .key(key)
            .w_full()
            .gap(8.)
            .child(
                text(name)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(
                text(value)
                    .font(k.ty.small_medium)
                    .color(k.c.text_base)
                    .max_w(160.)
                    .truncate(),
            )
    };
    let mut list = col()
        .key("player-values")
        .w_full()
        .max_h(VALUES)
        .scroll(rune::ScrollSpec::default())
        .px(12.)
        .py(8.)
        .gap(6.)
        .border_sides([1., 0., 0., 0.], k.c.border_base);
    let all = player.session.values(&player.document, view);
    for (owner, values) in &all {
        for (name, value) in values {
            let shown = match value {
                ink_model::Scalar::Text(text) if text.is_empty() => t("Empty").to_owned(),
                value => value.shown(),
            };
            list = list.child(line(format!("value/{owner}/{name}"), name.clone(), shown));
        }
    }
    if all.is_empty() {
        list = list.child(crate::inspector::note("This screen has no values"));
    }
    for (index, step) in player.steps.iter().enumerate() {
        list = list.child(
            text(step.clone())
                .key(format!("step/{index}"))
                .font(k.ty.small)
                .color(if index == 0 {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .truncate(),
        );
    }
    Some(list)
}

fn show_links(s: &mut Ink, tx: &mut Tx) {
    with(s, |player| player.tell(Problem::NoInteraction, tx.clock()));
    keep_focus(tx);
}

/// Where to start, how wide the screen is and what else to show.
fn options(s: &Ink, player: &Player, layer: &mut Vec<El>) -> El {
    let open = s.open == Some(Open::Select(MENU));
    let k = kit();
    let trigger = k
        .interactive(row().key(MENU).size(28., 28.).center().radius(k.radius.sm))
        .label(t("Player options"))
        .child(icon(&OPTIONS, 16.).color(k.c.text_muted));
    let mut menu = Menu::new(MENU)
        .label(t("Player options"))
        .open(open)
        .min_width(190.)
        .trigger(trigger)
        .on_toggle(move |s: &mut Ink| {
            s.open = (s.open != Some(Open::Select(MENU))).then_some(Open::Select(MENU));
        })
        .on_close(|s: &mut Ink| s.open = None);
    if player.expanded && ink().wet.is_none() {
        menu = menu.placement(Placement::TopEnd);
    }
    if open {
        if !player.expanded && ink().wet.is_some() {
            menu = menu.item(
                MenuItem::new(t("Show links"))
                    .key("player-show-links")
                    .on_select_tx(|s: &mut Ink, tx| {
                        s.open = None;
                        show_links(s, tx);
                    }),
            );
        }
        if player.expanded {
            menu = menu
                .item(
                    MenuItem::new(t("Show on canvas"))
                        .key("player-locate")
                        .on_select_tx(|s: &mut Ink, tx| {
                            s.open = None;
                            locate(s, tx);
                        }),
                )
                .item(
                    MenuItem::new(t("Shrink the player"))
                        .key("player-expand")
                        .on_select_tx(|s: &mut Ink, tx| {
                            s.open = None;
                            toggle_expanded(s, tx);
                        }),
                )
                .separator();
        }
        let item =
            |label: String, checked: bool, press: fn(&mut Ink, &mut Tx, usize), at: usize| {
                MenuItem::new(label)
                    .checked(checked)
                    .on_select_tx(move |s: &mut Ink, tx| {
                        s.open = None;
                        press(s, tx, at);
                        keep_focus(tx);
                    })
            };
        for (at, start) in player.document.beginnings().into_iter().enumerate() {
            let checked = player.session.start() == start.id;
            let label = tf("Start from {0}", &[&start.name]);
            menu = menu.item(item(label, checked, begin, at));
            if at + 1 == player.document.beginnings().len() {
                menu = menu.separator();
            }
        }
        for (at, width) in widths().into_iter().enumerate() {
            let label = match width {
                Width::Drawn => t("Width as designed").to_owned(),
                Width::Player => t("Width of the player").to_owned(),
                Width::Fixed(width) => tf("{0} wide", &[&width.to_string()]),
            };
            menu = menu.item(item(label, player.width == width, widen, at));
        }
        menu = menu.separator().item(item(
            t("Show values").to_owned(),
            player.lists_values,
            |s, _, _| with(s, |player| player.lists_values = !player.lists_values),
            0,
        ));
        if settings::reduced_motion() {
            menu = menu.item(item(
                t("Play motion").to_owned(),
                player.moves,
                |s, _, _| with(s, |player| player.moves = !player.moves),
                0,
            ));
        }
        let record = MenuItem::new(t("Record a test")).on_select_tx(|s: &mut Ink, tx| {
            s.open = None;
            recording::record(s, tx);
            keep_focus(tx);
        });
        menu = menu.separator().item(record);
    }
    menu.pour(&menu_kit(), layer)
}

fn widths() -> Vec<Width> {
    let fixed = WIDTHS.into_iter().map(Width::Fixed);
    [Width::Drawn, Width::Player]
        .into_iter()
        .chain(fixed)
        .collect()
}

fn widen(s: &mut Ink, _: &mut Tx, at: usize) {
    with(s, |player| {
        player.width = widths()[at];
        player.land();
        player.arrived = true;
    });
}

fn begin(s: &mut Ink, _: &mut Tx, at: usize) {
    with(s, |player| {
        if let Some(start) = player.document.beginnings().get(at) {
            player.session.start_at(&start.id);
            player.forget();
        }
    });
}

fn wheel(s: &mut Ink, e: WheelEvent, tx: &mut Tx) -> bool {
    let now = tx.clock();
    let speed = settings::prefs().scroll_speed;
    with(s, |player| {
        if player.is_moving() || player.watch.is_some() {
            return;
        }
        let Some(view) = player.view.clone() else {
            return;
        };
        let ratio = player.ratio([view.slide().width, view.slide().height]);
        let mut by = [e.dx, e.dy].map(|turn| -turn * speed / ratio);
        if e.mods.shift && by[0] == 0. {
            by = [by[1], 0.];
        }
        player.act([e.x, e.y], now, |session, stage, point| {
            let step = session.scroll(stage, point, by);
            // Turning further at the end is nothing to talk about.
            play::Step {
                problem: None,
                ..step
            }
        });
    });
    // It never moves the canvas behind the player.
    true
}

fn player_label(s: &Ink, player: &Player) -> String {
    let name = player
        .scene
        .get(player.session.screen())
        .map_or(t("Deleted screen"), |item| item.node.name.as_str());
    let links = player
        .view
        .as_ref()
        .map_or(0, |view| view.hotspots().count());
    tf(
        "Playing {0} in {1}, {2}",
        &[
            name,
            crate::tabs::title(s, player.tab),
            &tn(links, "{0} link", "{0} links"),
        ],
    )
}

/// The player floating over the canvas.
pub fn panel(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    super::start::chooser(s, layer);
    let player = s.ext.prototype.player.as_ref()?;
    if player.expanded {
        return expanded(s, player).map(|view| view.absolute(0., 0.));
    }
    let k = kit();
    let [x, y] = within(s, player.place, player.size);
    let [width, height] = player.size;
    let corner = el()
        .key("player-resize")
        .pin(None, None, Some(0.), Some(0.))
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
        .label(player_label(s, player))
        .child(header(s, player, layer).border_sides([0., 0., 1., 0.], k.c.border_base))
        .child(stage(player).size(width, height))
        .children(values(player));
    Some(flight::animate(
        player,
        el().key("player-window")
            .absolute(x, y)
            .instant_changes()
            .child(panel)
            .child(corner),
    ))
}

/// Whether the player covers the whole window.
pub fn is_full(s: &Ink) -> bool {
    let player = s.ext.prototype.player.as_ref();
    player.is_some_and(|player| player.expanded)
}

/// The player over the whole window.
pub fn full(s: &Ink) -> Option<El> {
    let player = s.ext.prototype.player.as_ref()?;
    if !player.expanded || s.confirm.is_some() || player.flight.is_some() {
        return None;
    }
    expanded(s, player)
}

fn expanded(s: &Ink, player: &Player) -> Option<El> {
    if s.confirm.is_some() {
        return None;
    }
    let k = kit();
    let mut layer = vec![];
    let head = header(s, player, &mut layer);
    let room = show_room(s.view.size);
    let mut bounds = place::show_controls(
        s.view.size,
        if recording::is_on(player) { 360. } else { 302. },
    );
    if ink().wet.is_some() {
        bounds.y = 20.;
        bounds.h = header_height();
    }
    Some(flight::animate(
        player,
        col()
            .key("player-full")
            .role("group")
            .label(player_label(s, player))
            .hit()
            .on_background_press(|_: &mut Ink, tx: &mut Tx| keep_focus(tx))
            .w_full()
            .h_full()
            .fill(ink().canvas)
            .color(k.c.text_base)
            .font(k.ty.ui)
            .on_layout(|s: &mut Ink, [_, _, w, h]| s.view.size = [w, h])
            .child(
                el().key("player-drag")
                    .pin(Some(0.), Some(0.), Some(s.place().caption.w), None)
                    .h(20.)
                    .hit()
                    .window_drag_thresholded(),
            )
            .child(
                col()
                    .key("player-room")
                    .absolute(room.x, room.y)
                    .size(room.w, room.h)
                    .items_center()
                    .child(
                        stage(player)
                            .w_full()
                            .h_full()
                            .on_layout(|s: &mut Ink, [_, _, width, height]| {
                                with(s, |player| player.room = [width, height]);
                            })
                            .grow(1.)
                            .shrink()
                            .min_h(0.),
                    )
                    .children(values(player).map(|list| list.w(420.).shrink_by(0.))),
            )
            .child(
                bar("player-bar")
                    .absolute(bounds.x, bounds.y)
                    .size(bounds.w, bounds.h)
                    .px(0.)
                    .gap(0.)
                    .fill(ink().context.glass)
                    .on_background_press(|_: &mut Ink, tx: &mut Tx| keep_focus(tx))
                    .child(head),
            )
            .children(layer),
    ))
}
