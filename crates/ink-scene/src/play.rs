//! Plays a design: what a click reaches, and which screen comes next.
//!
//! There is no window or clock here, so the player, agents and tests all get the same answers.

mod morph;
mod reach;
mod reactions;
mod replay;
mod run;
pub(crate) mod template;
mod view;

pub use morph::{Morph, Pair, PairedBy};
pub use reach::is_linked;
pub use reactions::Dragged;
pub use replay::{Miss, Verdict, recorded, replay, replay_all, replay_until, words};
pub use run::{Changed, Input, MOST_STEPS, Problem, Run, Trace, run};
pub use view::{Room, Sheet, Shot, Values, View};

use crate::{Item, Scene, deck::Slide};
use ink_model::{
    Action, CLICK, DELAY, DRAG, DROP, Document, ENTER, Edge, HOVER, KEY, Kind, LEAVE, Look, Looks,
    Motion, Open, Operand, Overlay, PRESS, Point, Rect, Scalar, Set, Sizing, TYPE, Tests,
    Transition,
};
use reach::{has, states_on};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use view::Ground;
pub(crate) use view::{content, tied};

/// Screens kept for going back.
const MOST_VISITS: usize = 1_000;
/// The shortest delay, so that two that start each other leave time to draw.
const SHORTEST_DELAY: f32 = 16.;
/// Times in a row that a screen may change under a pointer that stays where it is.
const MOST_ROUNDS: usize = 8;

/// Someone using a prototype. It is never stored in the document.
#[derive(Clone)]
pub struct Session {
    start: String,
    screen: String,
    back: Vec<Visit>,
    /// The component that instances on each screen show until a restart, by expanded path.
    lasting: BTreeMap<String, BTreeMap<String, String>>,
    /// What is on top until something closes it.
    sheets: Vec<Sheet>,
    /// How far frames are scrolled, by screen and layer.
    scroll: BTreeMap<String, BTreeMap<String, [f32; 2]>>,
    /// Values that were set, which stay until a restart.
    values: Values,
    room: Option<Room>,
    /// The layer that takes typing.
    focus: Option<String>,
    pointer: Option<Point>,
    /// Layers under the pointer that react to it, in the order it reached them.
    hovered: Vec<Hovered>,
    /// Layers under the pointer that care when it comes and goes, in that order.
    inside: Vec<Inside>,
    pressed: Option<Pressed>,
    /// States and variants that only stopped to begin again, by layer and name or component.
    again: BTreeSet<(String, String)>,
    /// Delays on the screen, by layer and what it is part of.
    timers: BTreeMap<(String, String), Timer>,
    rounds: usize,
    motions: reactions::Motions,
}

#[derive(Clone)]
struct Inside {
    layer: String,
    since: Arc<View>,
}

#[derive(Clone, Copy)]
enum Timer {
    /// Milliseconds left.
    Running(f32),
    /// It ended, and doesn't begin again while its layer stays what it is.
    Over,
}

/// What shows until a trigger ends.
#[derive(Clone)]
enum Hold {
    Variant {
        instance: String,
        component: String,
        transition: Option<Transition>,
    },
    State {
        layer: String,
        name: String,
        transition: Option<Transition>,
    },
    Sheet(Sheet),
    /// Reactions of a layer to a trigger.
    Moment {
        layer: String,
        trigger: String,
    },
}

impl Hold {
    /// Whether the screen still has what it is about.
    fn is_on(&self, view: &View) -> bool {
        match self {
            Self::Variant { instance, .. } => view.has(instance),
            // A variant that shows meanwhile can lack the layer.
            Self::State { layer, name, .. } => view
                .node(layer)
                .is_none_or(|node| node.design.states().contains_key(name)),
            Self::Sheet(_) => true,
            Self::Moment { layer, trigger } => view
                .node(layer)
                .is_none_or(|node| reactions::reacts(node, trigger)),
        }
    }

    fn transition(&self) -> Option<Transition> {
        match self {
            Self::Variant { transition, .. } | Self::State { transition, .. } => *transition,
            Self::Sheet(_) | Self::Moment { .. } => None,
        }
    }

    fn look(&self) -> Option<(String, String)> {
        match self {
            Self::Variant {
                instance,
                component,
                ..
            } => Some((instance.clone(), component.clone())),
            Self::State { layer, name, .. } => Some((layer.clone(), name.clone())),
            Self::Sheet(_) | Self::Moment { .. } => None,
        }
    }
}

/// How layers move when these begin or end.
fn eased<'a>(holds: impl IntoIterator<Item = &'a Hold>) -> Option<Transition> {
    holds.into_iter().filter_map(Hold::transition).last()
}

/// The transition of a variant. A newer kind still shows the right one.
fn moves(transition: Option<&Open<Transition>>) -> Option<Transition> {
    transition.map(|transition| transition.known().copied().unwrap_or_default())
}

#[derive(Clone)]
struct Hovered {
    layer: String,
    /// The view the pointer reached it in, or a later one without what it shows since then. That
    /// can be smaller or lack it.
    since: Arc<View>,
    holds: Vec<Hold>,
}

#[derive(Clone)]
struct Pressed {
    /// The layer that is clicked when the pointer lets go of it.
    click: Option<String>,
    /// The layers that react to being held.
    layers: Vec<String>,
    since: Arc<View>,
    holds: Vec<Hold>,
}

/// What an event happens to. The view belongs to this revision of the document.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    pub document: &'a Document,
    pub scene: &'a Scene,
    pub view: &'a Arc<View>,
}

/// Whether a layer is another one or in it, going by their expanded paths.
fn is_in(inner: &str, outer: &str) -> bool {
    let rest = inner.strip_prefix(outer);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn is_near(one: &str, other: &str) -> bool {
    is_in(one, other) || is_in(other, one)
}

/// A screen to go back to, and how the one after it arrived.
#[derive(Clone, Debug, PartialEq)]
struct Visit {
    screen: String,
    left: Transition,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Move {
    pub from: String,
    pub to: String,
    pub transition: Transition,
    /// The transition runs backwards, from its end to its start.
    pub reversed: bool,
}

/// How a frame came on top of the screen, or went.
#[derive(Clone, Debug, PartialEq)]
pub struct Shift {
    pub frame: String,
    pub transition: Transition,
    /// It went.
    pub reversed: bool,
}

/// What one event did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// The layer whose interaction ran.
    pub layer: Option<String>,
    pub moved: Option<Move>,
    /// A frame that came or went on top of the screen.
    pub shifted: Option<Shift>,
    /// The screen stays and its layers move to how they look now.
    pub eased: Option<Transition>,
    /// The web address of a text layer that was clicked. Only a person's click may open it.
    pub address: Option<String>,
    /// A layer that someone dragged and let go.
    pub dragged: Option<Dragged>,
    /// Why nothing happened, or not all of it.
    pub problem: Option<Problem>,
}

impl Step {
    /// Adds what happened next.
    fn and(self, next: Self) -> Self {
        // Only the last move shows, but it starts from what was on screen.
        let moved = match (self.moved, next.moved) {
            (Some(first), Some(last)) => Some(Move {
                from: first.from,
                ..last
            }),
            (first, last) => last.or(first),
        };
        let moved = moved.filter(|moved| moved.from != moved.to);
        let eased = next.eased.or(self.eased).filter(|_| moved.is_none());
        Self {
            layer: next.layer.or(self.layer),
            moved,
            shifted: next.shifted.or(self.shifted),
            eased,
            address: next.address.or(self.address),
            dragged: next.dragged.or(self.dragged),
            problem: self.problem.or(next.problem),
        }
    }

    fn failed(problem: Problem) -> Self {
        Self {
            problem: Some(problem),
            ..Self::default()
        }
    }
}

impl Session {
    pub fn new(start: &str) -> Self {
        Self {
            start: start.into(),
            screen: start.into(),
            back: vec![],
            lasting: BTreeMap::new(),
            sheets: vec![],
            scroll: BTreeMap::new(),
            values: Values::new(),
            room: None,
            focus: None,
            pointer: None,
            hovered: vec![],
            inside: vec![],
            pressed: None,
            again: BTreeSet::new(),
            timers: BTreeMap::new(),
            rounds: 0,
            motions: reactions::Motions::default(),
        }
    }

    /// What to show now.
    pub fn shot(&self) -> Shot {
        self.shot_of(&self.screen)
    }

    /// How a screen looks when it is shown.
    pub fn shot_of(&self, screen: &str) -> Shot {
        let mut looks = Looks::new();
        let mut sheets = vec![];
        let mut scroll = self.scroll.get(screen).cloned().unwrap_or_default();
        if screen == self.screen {
            sheets.clone_from(&self.sheets);
        }
        let hovered = self.hovered.iter().flat_map(|hovered| &hovered.holds);
        let pressed = self.pressed.iter().flat_map(|pressed| &pressed.holds);
        let holds = hovered.chain(pressed).filter(|_| screen == self.screen);
        let holds: Vec<_> = holds.collect();
        for hold in &holds {
            if let Hold::Sheet(sheet) = hold {
                let is_open = |open: &Sheet| open.overlay.to == sheet.overlay.to;
                if !sheets.iter().any(is_open) {
                    sheets.push(sheet.clone());
                }
            }
        }
        let tops = sheets.iter().map(|sheet| sheet.overlay.to.as_str());
        for frame in std::iter::once(screen).chain(tops) {
            for (instance, component) in self.lasting.get(frame).into_iter().flatten() {
                looks.entry(instance.clone()).or_default().lasting = Some(component.clone());
            }
            if frame != screen {
                scroll.extend(self.scroll.get(frame).cloned().unwrap_or_default());
            }
        }
        let mut states = BTreeSet::new();
        let mut moved = self.motions.shown(screen == self.screen);
        for hold in holds {
            match hold {
                Hold::Variant {
                    instance,
                    component,
                    ..
                } => looks.entry(instance.clone()).or_default().held = Some(component.clone()),
                Hold::State { layer, name, .. } => {
                    states.insert((layer.clone(), name.clone()));
                }
                Hold::Moment { layer, trigger } => {
                    moved.active.insert((layer.clone(), trigger.clone()));
                }
                Hold::Sheet(_) => {}
            }
        }
        Shot {
            screen: screen.into(),
            looks,
            sheets,
            scroll,
            values: self.values.clone(),
            room: self.room,
            states,
            top_only: false,
            ..moved
        }
    }

    /// Shows the current screen as designed again.
    pub fn reset_screen(&mut self) {
        self.lasting.remove(&self.screen);
        self.sheets.clear();
        self.values.clear();
        self.motions.reset();
        self.lift();
    }

    /// Takes the pointer off the screen, as when another one comes.
    pub fn lift(&mut self) {
        self.pointer = None;
        self.hovered.clear();
        self.inside.clear();
        self.pressed = None;
        self.again.clear();
        self.focus = None;
        self.timers.clear();
        self.rounds = 0;
        self.motions.lift();
    }

    pub fn screen(&self) -> &str {
        &self.screen
    }

    /// Screens to go back to, the most recent last.
    pub fn history(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.back.iter().map(|visit| visit.screen.as_str())
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn restart(&mut self) {
        let room = self.room;
        self.motions.reset();
        let motions = std::mem::take(&mut self.motions);
        *self = Self::new(&self.start);
        self.room = room;
        self.motions = motions;
    }

    /// Gives the screen another room. Without one it shows as it is drawn, in full.
    pub fn resize(&mut self, room: Option<Room>) {
        self.room = room;
    }

    /// The layer that takes typing.
    pub fn focus(&self) -> Option<&str> {
        self.focus.as_deref()
    }

    /// Types into another layer from now on, or into none.
    pub fn set_focus(&mut self, layer: Option<String>) {
        self.focus = layer;
    }

    /// Starts over from another screen.
    pub fn start_at(&mut self, screen: &str) {
        self.start = screen.into();
        self.restart();
    }

    pub fn start(&self) -> &str {
        &self.start
    }

    /// Values on the screen and everything set so far, by the layer they belong to.
    pub fn values(
        &self,
        document: &Document,
        view: &View,
    ) -> BTreeMap<String, BTreeMap<String, Scalar>> {
        let mut all: BTreeMap<String, BTreeMap<String, Scalar>> = BTreeMap::new();
        for item in &view.scene().items {
            for name in item.node.design.values().into_keys() {
                if let Some(((owner, name), value)) = view.value(document, &item.node.id, &name) {
                    all.entry(owner).or_default().insert(name, value);
                }
            }
        }
        for ((owner, name), value) in &self.values {
            all.entry(owner.clone())
                .or_default()
                .insert(name.clone(), value.clone());
        }
        all
    }

    /// Types into a layer in place of what it holds.
    pub fn fill(&mut self, stage: &Stage, layer: &str, text: &str) -> Step {
        self.rounds = 0;
        let item = stage.view.scene().get(layer).filter(|item| item.visible);
        let Some(input) = item.and_then(|item| item.node.design.input()) else {
            return Step::failed(Problem::NoInput);
        };
        self.focus = Some(layer.into());
        let Some((key, now)) = stage.view.value(stage.document, layer, &input.value) else {
            return Step::failed(Problem::NoValue { value: input.value });
        };
        let number = || text.trim().parse().ok().filter(|n: &f64| n.is_finite());
        let value = match now {
            Scalar::Number(_) => number().map(Scalar::Number),
            _ => None,
        };
        let before = self.values.clone();
        self.values
            .insert(key, value.unwrap_or_else(|| Scalar::Text(text.into())));
        let eased = self.turning(stage, &before);
        let typed = Step {
            eased,
            ..Step::default()
        };
        typed.and(self.fire(stage, layer, TYPE))
    }

    /// Turns the wheel over a point.
    pub fn scroll(&mut self, stage: &Stage, point: Point, by: [f32; 2]) -> Step {
        self.rounds = 0;
        let Some((port, to)) = stage.view.port(point, by) else {
            return Step::failed(Problem::NothingToScroll);
        };
        let id = port.id.clone();
        self.scroll_to(stage.view, id, to);
        Step::default()
    }

    fn scroll_to(&mut self, view: &View, frame: String, to: [f32; 2]) {
        let surface = view.surface(&frame).to_owned();
        self.scroll.entry(surface).or_default().insert(frame, to);
    }

    /// Scrolls until a layer shows.
    pub fn reveal(&mut self, stage: &Stage, layer: &str) -> Step {
        self.rounds = 0;
        let ports = stage.view.reveal(layer);
        if ports.is_empty() {
            return Step::failed(Problem::NothingToScroll);
        }
        for (frame, to) in ports {
            self.scroll_to(stage.view, frame, to);
        }
        Step::default()
    }

    /// Closes the top frame if a click outside would, as Escape does. False when there is none.
    pub fn dismiss(&mut self) -> Option<Step> {
        let top = self
            .sheets
            .last()
            .filter(|sheet| sheet.overlay.is_dismissed_outside())?;
        let frame = top.overlay.to.clone();
        Some(self.close(&frame))
    }

    /// Closes a frame and everything on top of it.
    fn close(&mut self, frame: &str) -> Step {
        let Some(at) = self
            .sheets
            .iter()
            .position(|sheet| sheet.overlay.to == frame)
        else {
            return Step::failed(Problem::NothingOpen);
        };
        let closed = self.sheets.split_off(at);
        let transition = closed
            .first()
            .and_then(|sheet| sheet.overlay.transition.known());
        Step {
            shifted: Some(Shift {
                frame: frame.into(),
                transition: transition.copied().unwrap_or_default(),
                reversed: true,
            }),
            ..Step::default()
        }
    }

    fn open(&mut self, stage: &Stage, layer: &str, overlay: &Overlay) -> Step {
        let to = overlay.to.as_str();
        if let Some(problem) = unopenable(stage, &self.screen, to) {
            return Step::failed(problem);
        }
        if overlay.dim {
            self.focus = None;
        }
        // One that is open already comes to the top.
        let known = self.sheets.iter().position(|sheet| sheet.overlay.to == to);
        if let Some(at) = known {
            self.sheets.remove(at);
        }
        self.sheets.push(Sheet {
            overlay: overlay.clone(),
            opener: Some(layer.into()),
            held: false,
        });
        let transition = overlay.transition.known().copied().unwrap_or_default();
        Step {
            shifted: known.is_none().then(|| Shift {
                frame: to.into(),
                transition,
                reversed: false,
            }),
            ..Step::default()
        }
    }

    fn set(&mut self, stage: &Stage, layer: &str, set: &Set) -> Step {
        let missing = |value: &str| {
            Step::failed(Problem::NoValue {
                value: value.into(),
            })
        };
        let Some((key, now)) = self.value(stage, layer, &set.value) else {
            return missing(&set.value);
        };
        let be = match (&set.be, set.add) {
            (Some(Operand::Scalar(be)), _) => be.clone(),
            (Some(Operand::Other(other)), _) => match self.value(stage, layer, &other.value) {
                Some((_, be)) => be,
                None => return missing(&other.value),
            },
            (None, Some(add)) => {
                let number = match &now {
                    Scalar::Number(number) => *number,
                    now => now.shown().trim().parse().unwrap_or(0.),
                };
                // Someone can type "nan", which is never the same as itself.
                let sum = number + add;
                Scalar::Number(if sum.is_finite() { sum } else { add })
            }
            (None, None) => Scalar::Flag(now != Scalar::Flag(true)),
        };
        self.values.insert(key, be);
        Step::default()
    }

    /// A value as the actions before this one left it.
    fn value(&self, stage: &Stage, layer: &str, name: &str) -> Option<((String, String), Scalar)> {
        value_in(stage, &self.values, layer, name)
    }

    /// How states come or go that follow values, after those changed.
    fn turning(&self, stage: &Stage, before: &Values) -> Option<Transition> {
        if self.values == *before {
            return None;
        }
        let items = stage.view.scene().items.iter();
        let mut items = items.filter(|item| item.node.design.prototype.contains_key("states"));
        items.find_map(|item| {
            let id = &item.node.id;
            let mut states = item.node.design.states().into_values();
            states.find_map(|state| {
                let passes = |values: &Values| {
                    state.passes(&|name| Some(value_in(stage, values, id, name)?.1))
                };
                let transition = state.transition?;
                (passes(before) != passes(&self.values)).then_some(transition)
            })
        })
    }

    /// Moves the pointer to a point of the current screen, or off it.
    ///
    /// After this and every other event, a view has to be made again while `shot` differs from
    /// its own, and `settle` called with it.
    pub fn point(&mut self, stage: &Stage, at: Option<Point>) -> Step {
        self.rounds = 0;
        self.pointer = at;
        let eased = self.pull(stage);
        let step = self.meet(stage);
        Step {
            eased: step.eased.or(eased),
            ..step
        }
    }

    /// Looks again at what is under the pointer once a new view is there, and starts its delays.
    pub fn settle(&mut self, stage: &Stage) -> Step {
        if self.rounds == MOST_ROUNDS {
            return Step::failed(Problem::Restless);
        }
        self.drive(stage);
        self.watch(stage);
        let step = self.meet(stage);
        self.rounds = if self.shot() == *stage.view.shot() {
            0
        } else {
            self.rounds + 1
        };
        step
    }

    /// Runs what the pointer comes onto and goes from, and then what it hovers.
    fn meet(&mut self, stage: &Stage) -> Step {
        let view = stage.view;
        let under = |view: &View, at: Option<Point>| {
            at.map_or(vec![], |at| view.reached(at, &[ENTER, LEAVE]))
        };
        let at = self.pointer;
        let reached = under(view, at);
        let (mut stay, mut gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.inside)
            .into_iter()
            .partition(|inside| {
                let since = &inside.since;
                reached.contains(&inside.layer)
                    || since.turned(view, &inside.layer) && under(since, at).contains(&inside.layer)
            });
        let known = |stay: &[Inside], layer: &String| stay.iter().any(|own| own.layer == *layer);
        let slid = |stay: &[Inside], layer: &String| {
            let mut stay = stay
                .iter()
                .filter(|inside| !reached.contains(&inside.layer));
            stay.any(|inside| {
                !is_near(&inside.layer, layer) && !under(&inside.since, at).contains(layer)
            })
        };
        let may_come = self.pressed.is_none() && self.shot() == *view.shot();
        let waits = |layer: &String| !known(&stay, layer) && slid(&stay, layer);
        let waits = may_come && reached.iter().any(waits);
        if waits && self.shot_without(&self.away(view)) == *view.shot() {
            // Another layer hid or moved them, unless coming onto them changed something for good.
            let (left, rest) = stay.into_iter().partition(|inside| {
                !reached.contains(&inside.layer) && lasting(&inside.since) == lasting(view)
            });
            stay = rest;
            gone.extend::<Vec<_>>(left);
        }
        let come = reached
            .iter()
            .filter(|layer| may_come && !known(&stay, layer) && !slid(&stay, layer));
        let come: Vec<String> = come.cloned().collect();
        self.inside = stay;
        for inside in &mut self.inside {
            if reached.contains(&inside.layer) && inside.since.revision != view.revision {
                inside.since = view.clone();
            }
        }
        let mut step = Step::default();
        let screen = self.screen.clone();
        for Inside { layer, since } in gone.into_iter().rev() {
            // It does what the layer says now, or said last when it is gone.
            let view = if view.has(&layer) { view } else { &since };
            step = step.and(self.fire(&Stage { view, ..*stage }, &layer, LEAVE));
            if self.screen != screen {
                return step;
            }
        }
        for layer in come {
            self.inside.push(Inside {
                layer: layer.clone(),
                since: view.clone(),
            });
            step = step.and(self.fire(stage, &layer, ENTER));
            if self.screen != screen {
                return step;
            }
        }
        step.and(self.hover(stage, waits))
    }

    /// Runs what a layer does on a trigger, if anything.
    fn fire(&mut self, stage: &Stage, layer: &str, trigger: &str) -> Step {
        let item = stage.view.scene().get(layer);
        let Some(entry) = item.and_then(|item| item.node.design.interactions.get(trigger)) else {
            return Step::default();
        };
        let before = self.values.clone();
        let step = match entry {
            Open::Known(interaction) => self.run(stage, layer, &interaction.actions),
            Open::Later(_) => Step::failed(Problem::NewerInk),
        };
        let turning = || self.turning(stage, &before);
        let eased = step.eased.or_else(turning);
        Step {
            layer: Some(layer.into()),
            eased: eased.filter(|_| step.moved.is_none()),
            ..step
        }
    }

    /// Presses a key. The layer under the pointer gets it first, and then the one in front.
    pub fn key(&mut self, stage: &Stage, key: &str) -> Step {
        self.rounds = 0;
        let trigger = format!("{KEY}{key}");
        let view = stage.view;
        let under = self
            .pointer
            .map_or(vec![], |at| view.reached(at, &[&trigger]));
        // Where someone types comes first.
        let live = view.live();
        let focus = self.focus.as_deref();
        let focus = focus.filter(|id| live.contains(&view.surface(id)));
        let focus = focus.and_then(|id| view.scene().get(id));
        let focus = focus.and_then(|item| view.around(item).find(|item| has(item, &[&trigger])));
        let focus = focus.map(|item| item.node.id.clone());
        let layer = focus.or_else(|| under.last().cloned());
        let Some(layer) = layer.or_else(|| view.front(&trigger)) else {
            return Step::failed(Problem::NoInteraction);
        };
        self.fire(stage, &layer, &trigger)
    }

    /// Keeps the delays of the layers that show.
    fn watch(&mut self, stage: &Stage) {
        let view = stage.view;
        let mut timers = BTreeMap::new();
        for item in view.scene().items.iter().filter(|item| item.visible) {
            let Some(Open::Known(entry)) = item.node.design.interactions.get(DELAY) else {
                continue;
            };
            // What is held for a moment doesn't start it again, and a lasting change does.
            let parts = view
                .around(item)
                .filter_map(|item| view.look(stage.document, &item.node.id)?.lasting);
            let key = (item.node.id.clone(), parts.collect::<Vec<_>>().join("/"));
            let new = Timer::Running(entry.after_ms.unwrap_or_default().max(SHORTEST_DELAY));
            let timer = self.timers.get(&key).copied().unwrap_or(new);
            timers.insert(key, timer);
        }
        self.timers = timers;
    }

    /// The milliseconds until a delay ends.
    pub fn due(&self) -> Option<f32> {
        let left = self.timers.values().filter_map(|timer| match timer {
            Timer::Running(left) => Some(*left),
            Timer::Over => None,
        });
        left.min_by(f32::total_cmp)
    }

    /// Lets time pass until a delay ends or `ms` are over. Returns the milliseconds that are left.
    pub fn pass(&mut self, stage: &Stage, ms: f32) -> (Step, f32) {
        self.rounds = 0;
        let due = self.due().filter(|due| *due <= ms);
        let mut ended = None;
        for (key, timer) in &mut self.timers {
            if let Timer::Running(left) = timer {
                *left -= due.unwrap_or(ms);
                if due.is_some() && *left <= 0. && ended.is_none() {
                    ended = Some(key.0.clone());
                    *timer = Timer::Over;
                }
            }
        }
        let step = ended.map_or_else(Step::default, |layer| self.fire(stage, &layer, DELAY));
        (step, due.map_or(0., |due| ms - due))
    }

    /// Hovered layers that opened what the pointer is on, and the ones around them. With `gap`
    /// also when it is on the way there.
    fn openers(&self, view: &View, gap: bool) -> Vec<String> {
        let Some(at) = self.pointer else {
            return vec![];
        };
        let ground = view.ground(at);
        let is_on = |hold: &Hold| {
            let Hold::Sheet(sheet) = hold else {
                return false;
            };
            let frame = sheet.overlay.to.as_str();
            matches!(ground, Ground::On(on) if view.came_from(on, frame))
                || gap && view.is_between(sheet, at)
        };
        let openers = self.hovered.iter();
        let openers: Vec<_> = openers
            .filter(|hovered| hovered.holds.iter().any(is_on))
            .collect();
        let around = |hovered: &&Hovered| {
            let mut openers = openers.iter();
            openers.any(|opener| opener.since.holds(&hovered.layer, &opener.layer))
        };
        let around = self.hovered.iter().filter(around);
        around.map(|hovered| hovered.layer.clone()).collect()
    }

    /// Hovered layers that the pointer is no longer on, nor on what they opened.
    fn away(&self, view: &View) -> Vec<String> {
        let reached = self.pointer.map_or(vec![], |at| view.reached(at, &[HOVER]));
        let openers = self.openers(view, true);
        let layers = self.hovered.iter().map(|hovered| &hovered.layer);
        let away = layers.filter(|layer| !reached.contains(layer) && !openers.contains(layer));
        away.cloned().collect()
    }

    /// What would show if these layers were not hovered.
    fn shot_without(&self, layers: &[String]) -> Shot {
        let mut rest = self.clone();
        rest.hovered
            .retain(|hovered| !layers.contains(&hovered.layer));
        rest.motions.settle(layers);
        rest.shot()
    }

    /// The layers among `reached` that moved under the pointer only because a hovered one moved
    /// away. That one would come back once they take over, and so on.
    fn slid(&self, view: &View, reached: &[String]) -> Vec<String> {
        let under = |view: &View| self.pointer.map_or(vec![], |at| view.reached(at, &[HOVER]));
        let openers = self.openers(view, false);
        let gone = self.hovered.iter().filter(|hovered| {
            !reached.contains(&hovered.layer) && !openers.contains(&hovered.layer)
        });
        let before: Vec<_> = gone
            .map(|hovered| (&hovered.layer, under(&hovered.since)))
            .collect();
        let slid = reached.iter().filter(|layer| {
            let mut before = before.iter();
            !self.hovered.iter().any(|hovered| hovered.layer == **layer)
                && before.any(|(gone, under)| !is_near(gone, layer) && !under.contains(layer))
        });
        slid.cloned().collect()
    }

    /// Ends the hover of layers that the pointer would not be on without what they show
    /// themselves, because a layer around them hid or moved them.
    fn let_go(&mut self, stage: &Stage) -> Option<Transition> {
        let at = self.pointer?;
        let away = self.away(stage.view);
        let is_away = |hovered: &Hovered| away.contains(&hovered.layer);
        let rest = self.shot_without(&away);
        let mut gone = self.hovered.iter().filter(|hovered| is_away(hovered));
        if gone.all(|hovered| hovered.since.shot == rest) {
            return None;
        }
        let rest = Arc::new(View::new(stage.document, stage.scene, rest).ok()?);
        let still = rest.reached(at, &[HOVER]);
        let (stay, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.hovered)
            .into_iter()
            .partition(|hovered| !is_away(hovered) || still.contains(&hovered.layer));
        self.hovered = stay;
        for hovered in self.hovered.iter_mut().filter(|hovered| is_away(hovered)) {
            hovered.since = rest.clone();
        }
        eased(gone.iter().flat_map(|hovered| &hovered.holds))
    }

    /// `waits` says that a layer the pointer came onto waits for others to let go.
    fn hover(&mut self, stage: &Stage, waits: bool) -> Step {
        let view = stage.view;
        let at = self.pointer;
        let under = |view: &View| at.map_or(vec![], |at| view.reached(at, &[HOVER]));
        let reached = under(view);
        // Someone can move onto what their pointer opened.
        let openers = self.openers(view, true);
        // After an edit or in another variant it begins again, because it can do something else now.
        let is_same = |hovered: &Hovered| {
            let since = &hovered.since;
            since.revision == view.revision && !view.switched(stage.document, since, &hovered.layer)
        };
        let stays = |hovered: &Hovered| {
            let since = &hovered.since;
            is_same(hovered)
                && hovered.holds.iter().all(|hold| hold.is_on(view))
                && (reached.contains(&hovered.layer)
                    || openers.contains(&hovered.layer)
                    || since.turned(view, &hovered.layer) && under(since).contains(&hovered.layer))
        };
        let hovered = std::mem::take(&mut self.hovered);
        let (stay, gone): (Vec<_>, Vec<_>) = hovered.into_iter().partition(stays);
        self.hovered = stay;
        let mut step = Step::default();
        for hovered in gone {
            if is_same(&hovered) {
                step.eased = eased(&hovered.holds).or(step.eased);
            } else {
                self.begin_again(&hovered.holds);
            }
        }
        // What ended can still be on screen and push others around, so the next ones begin in the
        // view without it. A press keeps the pointer to itself.
        if self.pressed.is_some() || self.shot() != *view.shot() {
            return step;
        }
        if waits || !self.slid(view, &reached).is_empty() {
            step.eased = self.let_go(stage).or(step.eased);
            if self.shot() != *view.shot() {
                return step;
            }
        }
        let again = std::mem::take(&mut self.again);
        let slid = self.slid(view, &reached);
        for layer in reached {
            if self.hovered.iter().any(|hovered| hovered.layer == layer) || slid.contains(&layer) {
                continue;
            }
            let (holds, problem) = hold(stage, &layer, HOVER);
            let known = |hold: &Hold| hold.look().is_some_and(|look| again.contains(&look));
            let new = holds.iter().filter(|hold| !known(hold));
            step.eased = eased(new).or(step.eased);
            self.hovered.push(Hovered {
                layer: layer.clone(),
                since: view.clone(),
                holds,
            });
            step.layer = Some(layer);
            step.problem = step.problem.or(problem);
        }
        step
    }

    /// Notes the looks among holds that were dropped while the pointer is still there. They come
    /// back without moving.
    fn begin_again(&mut self, holds: &[Hold]) {
        self.again.extend(holds.iter().filter_map(Hold::look));
    }

    /// Presses a point of the current screen and holds it. The pointer has to be there already, so
    /// that this meets what it shows.
    pub fn press(&mut self, stage: &Stage, point: Point) -> Step {
        self.cancel();
        self.pointer = Some(point);
        self.focus = None;
        let mut step = Step::default();
        if let Ground::Outside(count) = stage.view.ground(point) {
            // The click is used up, so a menu button closes its menu instead of opening it again.
            let closes = |sheet: &&Sheet| {
                !sheet.held
                    && sheet.overlay.is_dismissed_outside()
                    && stage.view.has(&sheet.overlay.to)
            };
            let open = self.sheets.iter().rev().filter(closes).take(count);
            let gone: Vec<String> = open.map(|sheet| sheet.overlay.to.clone()).collect();
            let lowest = self
                .sheets
                .iter()
                .find(|sheet| gone.contains(&sheet.overlay.to));
            let Some(lowest) = lowest.cloned() else {
                return step;
            };
            // One that only its own buttons close stays.
            self.sheets
                .retain(|sheet| !gone.contains(&sheet.overlay.to));
            let transition = lowest.overlay.transition.known().copied();
            step.shifted = Some(Shift {
                frame: lowest.overlay.to,
                transition: transition.unwrap_or_default(),
                reversed: true,
            });
            return step;
        }
        let view = stage.view;
        let click = view.clicked(point);
        let layers = view.reached(point, &[PRESS]);
        let drags = view.met(point, &[DRAG]);
        if click.is_none() && layers.is_empty() && drags.is_none() {
            return Step::failed(Problem::NoInteraction);
        }
        if let Some(layer) = &drags {
            self.grab(stage, layer, point);
        }
        let mut holds = vec![];
        for layer in &layers {
            let (own, problem) = hold(stage, layer, PRESS);
            holds.extend(own);
            step.layer = Some(layer.clone());
            step.problem = step.problem.or(problem);
        }
        step.layer = step.layer.or(drags);
        step.eased = eased(&holds);
        self.pressed = Some(Pressed {
            click,
            layers,
            since: stage.view.clone(),
            holds,
        });
        step
    }

    /// Where the pointer is on the screen.
    pub fn pointer(&self) -> Option<Point> {
        self.pointer
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed.is_some()
    }

    /// Lets go of what is pressed. That clicks it when the pointer is still there.
    pub fn release(&mut self, stage: &Stage, point: Point) -> Step {
        let dragged = self.put_down(stage, point);
        let Some(pressed) = self.pressed.take() else {
            return Step::failed(Problem::NoInteraction);
        };
        let since = pressed.since;
        let screen = self.screen.clone();
        let let_go = Step {
            eased: eased(&pressed.holds),
            ..Step::default()
        };
        let step = let_go.and(self.point(stage, Some(point)));
        if self.screen != screen {
            return step;
        }
        if let Some(dragged) = dragged {
            let layer = dragged.layer.clone();
            let dropped = Step {
                layer: Some(layer.clone()),
                dragged: Some(dragged),
                ..Step::default()
            };
            // A hover that is broken is not about what was dragged.
            let step = Step {
                problem: None,
                ..step
            };
            return step.and(dropped).and(self.fire(stage, &layer, DROP));
        }
        // The variant it shows while it is held can have a link of its own.
        let shown = || {
            let layer = stage.view.clicked(point);
            layer.filter(|layer| pressed.layers.contains(layer))
        };
        let Some(layer) = pressed.click.clone().or_else(shown) else {
            return step;
        };
        // While it is held, a layer can move away from the pointer by itself.
        let on = |view: &View| view.clicked(point).as_ref() == Some(&layer);
        if !on(stage.view) && !(since.turned(stage.view, &layer) && on(&since)) {
            return step;
        }
        let view = if stage.view.has(&layer) {
            stage.view
        } else {
            &since
        };
        let Some(item) = view.scene().get(&layer) else {
            return step;
        };
        let stage = Stage { view, ..*stage };
        if !has(item, &[CLICK]) {
            return Step {
                layer: Some(layer),
                address: item.node.typography.link.clone(),
                ..step
            };
        }
        // A hover that is broken is not about the click.
        let step = Step {
            problem: None,
            ..step
        };
        if item.node.design.input().is_some() {
            self.focus = Some(layer.clone());
        }
        let mut step = step;
        if reactions::reacts(&item.node, CLICK) {
            self.motions.tap(&layer);
            step.layer = Some(layer.clone());
        }
        step.and(self.fire(&stage, &layer, CLICK))
    }

    /// Lets go without a click.
    pub fn cancel(&mut self) {
        self.pressed = None;
        self.give_up();
    }

    fn run(&mut self, stage: &Stage, layer: &str, actions: &[Open<Action>]) -> Step {
        let mut step = Step::default();
        for action in actions {
            let next = match action {
                Open::Known(Action::Go { to, transition }) => {
                    // A newer kind of transition still leads to the right screen.
                    let transition = transition.known().copied().unwrap_or_default();
                    self.go(stage.scene, to, transition)
                }
                Open::Known(Action::Back {}) => self.back(stage.scene),
                Open::Known(Action::Change { to, transition }) => {
                    self.change(stage, layer, to, moves(transition.as_ref()))
                }
                Open::Known(Action::Open(overlay)) => self.open(stage, layer, overlay),
                Open::Known(Action::Toggle(overlay)) => {
                    let mut open = self.sheets.iter();
                    if open.any(|sheet| sheet.overlay.to == overlay.to) {
                        self.close(&overlay.to)
                    } else {
                        self.open(stage, layer, overlay)
                    }
                }
                Open::Known(Action::Close {}) => {
                    let own = stage.view.surface(layer).to_owned();
                    let is_open = self.sheets.iter().any(|sheet| sheet.overlay.to == own);
                    let top = self.sheets.last().map(|sheet| sheet.overlay.to.clone());
                    match if is_open { Some(own) } else { top } {
                        Some(frame) => self.close(&frame),
                        None => Step::failed(Problem::NothingOpen),
                    }
                }
                Open::Known(Action::Set(set)) => self.set(stage, layer, set),
                Open::Known(Action::When(when)) => {
                    let tests = Tests {
                        tests: when.tests.clone(),
                        any: when.any,
                    };
                    let passes = tests.pass(&|name| Some(self.value(stage, layer, name)?.1));
                    let next = if passes { &when.then } else { &when.otherwise };
                    self.run(stage, layer, next)
                }
                Open::Later(_) => Step::failed(Problem::NewerInk),
            };
            step = step.and(next);
            if step.problem.is_some() {
                break;
            }
        }
        step
    }

    fn go(&mut self, scene: &Scene, to: &str, transition: Transition) -> Step {
        if !shows(scene, to) {
            let hidden = scene.get(to).is_some_and(|item| !item.visible);
            let to = to.into();
            return Step::failed(if hidden {
                Problem::HiddenScreen { to }
            } else {
                Problem::MissingScreen { to }
            });
        }
        self.sheets.clear();
        if to == self.screen {
            return Step::default();
        }
        // Coming back keeps the place, and coming again starts at the top.
        self.scroll.remove(to);
        let from = std::mem::replace(&mut self.screen, to.into());
        if self.back.len() == MOST_VISITS {
            self.back.remove(0);
        }
        self.back.push(Visit {
            screen: from.clone(),
            left: transition,
        });
        self.lift();
        Step {
            moved: Some(Move {
                from,
                to: to.into(),
                transition,
                reversed: false,
            }),
            ..Step::default()
        }
    }

    /// Shows another variant of the component a layer is in.
    fn change(&mut self, stage: &Stage, layer: &str, to: &str, eased: Option<Transition>) -> Step {
        // A set can still list a component that is gone.
        let exists = stage.document.is_component(to);
        let found = stage.view.variable(stage.document, layer, to);
        let Some(instance) = found.filter(|_| exists) else {
            return Step::failed(Problem::NoVariant { to: to.into() });
        };
        let look = stage.view.look(stage.document, &instance);
        if look.and_then(|look| look.lasting).as_deref() == Some(to) {
            return Step::default();
        }
        // One that follows a value changes that, so every other one that does goes along.
        let tie = stage
            .view
            .node(&instance)
            .and_then(|node| node.design.tie());
        if let Some(tie) = tie {
            let is = |on| tied(stage.document, to, &tie, on) == Some(to);
            let on = if is(true) {
                Some(true)
            } else {
                is(false).then_some(false)
            };
            let answer = on.and_then(|on| tie.answer(on));
            if let Some((name, be)) = answer
                && let Some((key, now)) = self.value(stage, &instance, name)
            {
                let eased = eased.filter(|_| now != be);
                self.values.insert(key, be);
                return Step {
                    eased,
                    ..Step::default()
                };
            }
            return Step::default();
        }
        // As designed again, unless an instance around it changed what is designed there.
        let designed = stage.document.nested(&instance).ok();
        let designed = designed.and_then(|instance| instance.master);
        let surface = stage.view.surface(&instance).to_owned();
        let lasting = self.lasting.entry(surface).or_default();
        let around = |outer: &String| *outer != instance && is_in(&instance, outer);
        if designed.as_deref() == Some(to) && !lasting.keys().any(around) {
            lasting.remove(&instance);
        } else {
            lasting.insert(instance.clone(), to.into());
        }
        // The pointer is still there, so its triggers begin again from the new variant.
        let hovered = std::mem::take(&mut self.hovered).into_iter();
        let (dropped, stay): (Vec<_>, Vec<_>) =
            hovered.partition(|hovered| is_in(&hovered.layer, &instance));
        self.hovered = stay;
        for hovered in dropped {
            self.begin_again(&hovered.holds);
        }
        Step {
            eased,
            ..Step::default()
        }
    }

    /// Returns to the last screen that still exists.
    pub fn back(&mut self, scene: &Scene) -> Step {
        while let Some(visit) = self.back.pop() {
            if !shows(scene, &visit.screen) || visit.screen == self.screen {
                continue;
            }
            let from = std::mem::replace(&mut self.screen, visit.screen);
            self.sheets.clear();
            self.lift();
            return Step {
                moved: Some(Move {
                    from,
                    to: self.screen.clone(),
                    transition: visit.left,
                    reversed: true,
                }),
                ..Step::default()
            };
        }
        Step::failed(Problem::NothingBefore)
    }
}

/// Why a frame can't be on top of a screen.
fn unopenable(stage: &Stage, screen: &str, to: &str) -> Option<Problem> {
    let is_in = |inner: &str, outer: &str| {
        let around = |id: &&str| stage.scene.get(id)?.parent.as_deref();
        std::iter::successors(Some(inner), around).any(|id| id == outer)
    };
    let mut open = stage.view.frames().filter(|frame| *frame != to);
    let shown = is_in(to, screen) || is_in(screen, to);
    // One layer can't be in two places.
    if shown || open.any(|frame| is_in(to, frame) || is_in(frame, to)) {
        return Some(Problem::AlreadyShown { to: to.into() });
    }
    let to = to.to_owned();
    if shows(stage.scene, &to) {
        return None;
    }
    Some(match stage.scene.get(&to) {
        Some(item) if !item.visible => Problem::HiddenScreen { to },
        _ => Problem::MissingScreen { to },
    })
}

/// A value with the layer it belongs to, when `values` are the ones that were set.
fn value_in(
    stage: &Stage,
    values: &Values,
    layer: &str,
    name: &str,
) -> Option<((String, String), Scalar)> {
    let (key, now) = stage.view.value(stage.document, layer, name)?;
    let now = values.get(&key).cloned().unwrap_or(now);
    Some((key, now))
}

/// The variants and frames of a view that stay when the pointer goes.
fn lasting(view: &View) -> (Vec<(String, String)>, Vec<Sheet>) {
    let looks = view.shot.looks.iter();
    let looks = looks.filter_map(|(id, look)| Some((id.clone(), look.lasting.clone()?)));
    let sheets = view.shot.sheets.iter().filter(|sheet| !sheet.held);
    (looks.collect(), sheets.cloned().collect())
}

/// What a layer shows while a trigger lasts.
fn hold(stage: &Stage, layer: &str, trigger: &str) -> (Vec<Hold>, Option<Problem>) {
    let Some(node) = stage.view.node(layer) else {
        return (vec![], None);
    };
    let states = states_on(node, trigger).map(|(name, state)| Hold::State {
        layer: layer.into(),
        name,
        transition: state.transition,
    });
    let mut holds: Vec<_> = states.collect();
    if reactions::reacts(node, trigger) {
        holds.push(Hold::Moment {
            layer: layer.into(),
            trigger: trigger.into(),
        });
    }
    let entry = node.design.interactions.get(trigger);
    let Some(Open::Known(interaction)) = entry else {
        return (holds, entry.map(|_| Problem::NewerInk));
    };
    for action in &interaction.actions {
        let (to, transition) = match action {
            Open::Known(Action::Change { to, transition }) => (to, moves(transition.as_ref())),
            Open::Known(Action::Open(overlay)) => {
                let screen = &stage.view.shot.screen;
                if let Some(problem) = unopenable(stage, screen, &overlay.to) {
                    return (holds, Some(problem));
                }
                holds.push(Hold::Sheet(Sheet {
                    overlay: overlay.clone(),
                    opener: Some(layer.into()),
                    held: true,
                }));
                continue;
            }
            // No version of Ink writes another action here, because nothing could undo it.
            _ => return (holds, Some(Problem::NewerInk)),
        };
        let found = stage.view.variable(stage.document, layer, to);
        let Some(instance) = found.filter(|_| stage.document.is_component(to)) else {
            return (holds, Some(Problem::NoVariant { to: to.clone() }));
        };
        let look = stage.view.look(stage.document, &instance);
        let is_new = look.as_ref().and_then(Look::shown) != Some(to);
        holds.push(Hold::Variant {
            instance,
            component: to.clone(),
            transition: transition.filter(|_| is_new),
        });
    }
    (holds, None)
}

/// Whether a layer can fill the player.
pub fn shows(scene: &Scene, id: &str) -> bool {
    scene.get(id).is_some_and(|item| {
        item.visible
            && item.node.kind == Kind::Frame
            && item.local.width > 0.
            && item.local.height > 0.
    })
}

/// The outermost frame a layer is in, which is the screen it belongs to.
pub fn screen_of(scene: &Scene, id: &str) -> Option<String> {
    let mut found = None;
    let mut next = scene.get(id);
    while let Some(item) = next {
        if item.node.kind == Kind::Frame {
            found = Some(item.node.id.clone());
        }
        next = item.parent.as_deref().and_then(|parent| scene.get(parent));
    }
    found.filter(|id| shows(scene, id))
}

impl Move {
    /// Where the screens are at `progress`, from 0 to 1. Gives how far the lower and the upper one
    /// are moved, in widths and heights of the stage, and the opacity of the upper one. That is
    /// always the screen the transition brings in, so backwards it is the one that leaves.
    pub fn pose(&self, progress: f32) -> ([[f32; 2]; 2], f32) {
        let progress = progress.clamp(0., 1.);
        let along = if self.reversed {
            1. - progress
        } else {
            progress
        };
        let side = match self.transition.from {
            Edge::Left => [-1., 0.],
            Edge::Right => [1., 0.],
            Edge::Top => [0., -1.],
            Edge::Bottom => [0., 1.],
        };
        let away = side.map(|side| side * (1. - along));
        match self.transition.kind {
            Motion::Instant | Motion::Dissolve | Motion::Morph | Motion::Ink => {
                ([[0.; 2]; 2], along)
            }
            Motion::Push => ([side.map(|side| -side * along), away], 1.),
            Motion::Slide => ([[0.; 2], away], 1.),
        }
    }

    /// How far along the move is after some milliseconds, from 0 to 1.
    pub fn progress(&self, elapsed: f32) -> f32 {
        let length = match self.transition.kind {
            Motion::Instant => 0.,
            _ => self.transition.ms,
        };
        if elapsed >= length {
            return 1.;
        }
        let at = (elapsed / length).max(0.);
        self.transition.easing.ease(at)
    }
}

/// Frames that a click on a screen can lead to, for drawing them ahead of time.
pub fn next_screens(document: &Document, view: &View) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for item in &view.scene().items {
        let interactions = item.node.design.interactions.values();
        let known = interactions.filter_map(Open::known);
        for action in known.flat_map(|interaction| &interaction.actions) {
            if let Some(Action::Go { to, .. }) = action.known()
                && document.is_screen(to)
                && !found.contains(to)
            {
                found.push(to.clone());
            }
        }
    }
    found
}
