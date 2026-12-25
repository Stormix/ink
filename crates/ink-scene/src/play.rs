//! Plays a design: what a click reaches, and which screen comes next.
//!
//! There is no window or clock here, so the player, agents and tests all get the same answers.

use crate::{Item, Scene, deck::Slide, geometry, hit};
use ink_model::{
    Action, CLICK, Document, Easing, Edge, HOVER, Interaction, Kind, Look, Looks, Motion, Open,
    PRESS, Point, Rect, Sizing, Transition,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Screens kept for going back.
const MOST_VISITS: usize = 1_000;
/// Steps one run may take.
pub const MOST_STEPS: usize = 500;
/// Places tried along each side of a layer when looking for one that can be clicked.
const PLACES: u8 = 7;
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
    pointer: Option<Point>,
    /// Layers under the pointer that react to it, in the order it reached them.
    hovered: Vec<Hovered>,
    pressed: Option<Pressed>,
    rounds: usize,
}

/// A variant that an instance shows until a trigger ends.
#[derive(Clone)]
struct Hold {
    instance: String,
    component: String,
}

#[derive(Clone)]
struct Hovered {
    layer: String,
    /// The view the pointer reached it in. What it shows since then can be smaller or lack it.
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

/// One picture a prototype can show: a screen and the variants on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub screen: String,
    pub looks: Looks,
}

/// A screen laid out the way it looks now.
pub struct View {
    shot: Shot,
    slide: Slide,
    revision: u64,
    /// How each instance looks, or `None` when all are as in the document.
    instances: Option<Looks>,
}

/// What an event happens to. The view belongs to this revision of the document.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    pub document: &'a Document,
    pub scene: &'a Scene,
    pub view: &'a Arc<View>,
}

impl View {
    /// `scene` is the whole document's. A screen that looks as designed is lifted from it, and any
    /// other is laid out on its own.
    pub fn new(document: &Document, scene: &Scene, shot: Shot) -> Result<Self, String> {
        if !shows(scene, &shot.screen) {
            return Err(format!("{} is not a frame that can be played", shot.screen));
        }
        if shot.looks.is_empty() {
            let slide = Slide::new(scene, &shot.screen)?;
            return Ok(Self {
                shot,
                slide,
                revision: document.revision,
                instances: None,
            });
        }
        Self::staged(document, scene, shot)
    }

    /// Lays out a screen apart from what is around it, which still gives it a theme and a size.
    pub fn staged(document: &Document, scene: &Scene, shot: Shot) -> Result<Self, String> {
        let screen = &shot.screen;
        let staged = document.staged(screen, &shot.looks)?;
        let mut nodes = staged.nodes;
        if let (Some(root), Some(item)) = (nodes.get_mut(screen), scene.get(screen)) {
            // There is no parent left to fill.
            if root.width_mode == Sizing::Fill {
                (root.width, root.width_mode) = (item.local.width, Sizing::Fixed);
            }
            if root.height_mode == Sizing::Fill {
                (root.height, root.height_mode) = (item.local.height, Sizing::Fixed);
            }
        }
        let alone = Document {
            roots: vec![screen.clone()],
            nodes,
            assets: document.assets.clone(),
            fonts: document.fonts.clone(),
            ..Document::default()
        };
        let slide = Slide::new(&crate::resolve_expanded(&alone, &scene.images), screen)?;
        Ok(Self {
            shot,
            slide,
            revision: document.revision,
            instances: Some(staged.instances),
        })
    }

    pub fn shot(&self) -> &Shot {
        &self.shot
    }

    pub fn slide(&self) -> &Slide {
        &self.slide
    }

    /// How an instance looks, with the component it rests at in `lasting`.
    fn look(&self, document: &Document, instance: &str) -> Option<Look> {
        match &self.instances {
            Some(instances) => instances.get(instance).cloned(),
            None => Some(Look {
                lasting: Some(document.nested(instance).ok()?.master?),
                held: None,
            }),
        }
    }

    /// The nearest instance around a layer that can show `component`.
    fn variable(&self, document: &Document, layer: &str, component: &str) -> Option<String> {
        let item = self.slide.scene().get(layer)?;
        let mut around = self.slide.around(item).map(|item| &item.node.id);
        let found = around.find(|id| {
            let look = self.look(document, id).unwrap_or_default();
            let mut own = [look.held, look.lasting].into_iter().flatten();
            own.any(|own| document.can_change(&own, component))
        });
        found.cloned()
    }

    /// Whether only the instances around a layer or in them look different in a later view of the
    /// same document. The layer then moved away by itself, or went.
    fn turned(&self, now: &Self, layer: &str) -> bool {
        let near = |id: &str| is_near(layer, id);
        let pick = |view: &Self, wanted: bool| -> Looks {
            let looks = view.shot.looks.iter();
            let looks = looks.filter(|(id, _)| near(id) == wanted);
            looks.map(|(id, look)| (id.clone(), look.clone())).collect()
        };
        self.revision == now.revision
            && pick(self, true) != pick(now, true)
            && pick(self, false) == pick(now, false)
    }

    fn has(&self, layer: &str) -> bool {
        self.slide.scene().get(layer).is_some()
    }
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

/// What one event did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// The layer whose interaction ran.
    pub layer: Option<String>,
    pub moved: Option<Move>,
    /// The web address of a text layer that was clicked. Only a person's click may open it.
    pub address: Option<String>,
    /// Why nothing happened, or not all of it.
    pub problem: Option<Problem>,
}

impl Step {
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
            pointer: None,
            hovered: vec![],
            pressed: None,
            rounds: 0,
        }
    }

    /// What to show now.
    pub fn shot(&self) -> Shot {
        self.shot_of(&self.screen)
    }

    /// How a screen looks when it is shown.
    pub fn shot_of(&self, screen: &str) -> Shot {
        let mut looks = Looks::new();
        for (instance, component) in self.lasting.get(screen).into_iter().flatten() {
            looks.entry(instance.clone()).or_default().lasting = Some(component.clone());
        }
        if screen == self.screen {
            let hovered = self.hovered.iter().flat_map(|hovered| &hovered.holds);
            let pressed = self.pressed.iter().flat_map(|pressed| &pressed.holds);
            for hold in hovered.chain(pressed) {
                let look = looks.entry(hold.instance.clone()).or_default();
                look.held = Some(hold.component.clone());
            }
        }
        Shot {
            screen: screen.into(),
            looks,
        }
    }

    /// Shows the current screen as designed again.
    pub fn reset_screen(&mut self) {
        self.lasting.remove(&self.screen);
        self.lift();
    }

    /// Takes the pointer off the screen, as when another one comes.
    pub fn lift(&mut self) {
        self.pointer = None;
        self.hovered.clear();
        self.pressed = None;
        self.rounds = 0;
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
        *self = Self::new(&self.start);
    }

    /// Moves the pointer to a point of the current screen, or off it.
    ///
    /// After this and every other event, a view has to be made again while `shot` differs from
    /// its own, and `settle` called with it.
    pub fn point(&mut self, stage: &Stage, at: Option<Point>) -> Step {
        self.rounds = 0;
        self.pointer = at;
        self.hover(stage)
    }

    /// Looks again at what is under the pointer once a new view is there.
    pub fn settle(&mut self, stage: &Stage) -> Step {
        if self.rounds == MOST_ROUNDS {
            return Step::failed(Problem::Restless);
        }
        let step = self.hover(stage);
        self.rounds = if self.shot() == *stage.view.shot() {
            0
        } else {
            self.rounds + 1
        };
        step
    }

    fn hover(&mut self, stage: &Stage) -> Step {
        let view = stage.view;
        let at = self.pointer;
        let under = |view: &View| at.map_or(vec![], |at| view.slide.reached(at, &[HOVER]));
        let reached = under(view);
        self.hovered.retain(|hovered| {
            let since = &hovered.since;
            // After an edit it begins again, because it can do something else now.
            since.revision == view.revision
                && hovered.holds.iter().all(|hold| view.has(&hold.instance))
                && (reached.contains(&hovered.layer)
                    || since.turned(view, &hovered.layer) && under(since).contains(&hovered.layer))
        });
        // What ended can still be on screen and push others around, so the next ones begin in the
        // view without it. A press keeps the pointer to itself.
        if self.pressed.is_some() || self.shot() != *view.shot() {
            return Step::default();
        }
        // Layers that moved under the pointer only because one it is on moved away. That one would
        // come back once they take over, and so on.
        let gone = self.hovered.iter();
        let gone = gone.filter(|hovered| !reached.contains(&hovered.layer));
        let before: Vec<_> = gone
            .map(|hovered| (hovered.layer.clone(), under(&hovered.since)))
            .collect();
        let slid = |layer: &String| {
            let mut before = before.iter();
            before.any(|(gone, under)| !is_near(gone, layer) && !under.contains(layer))
        };
        let mut step = Step::default();
        for layer in reached {
            if self.hovered.iter().any(|hovered| hovered.layer == layer) || slid(&layer) {
                continue;
            }
            let (holds, problem) = hold(stage, &layer, HOVER);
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

    /// Presses a point of the current screen and holds it. The pointer has to be there already, so
    /// that this meets what it shows.
    pub fn press(&mut self, stage: &Stage, point: Point) -> Step {
        self.pressed = None;
        self.pointer = Some(point);
        let mut step = Step::default();
        let slide = &stage.view.slide;
        let click = slide.clicked(point);
        let layers = slide.reached(point, &[PRESS]);
        if click.is_none() && layers.is_empty() {
            return Step::failed(Problem::NoInteraction);
        }
        let mut holds = vec![];
        for layer in &layers {
            let (own, problem) = hold(stage, layer, PRESS);
            holds.extend(own);
            step.layer = Some(layer.clone());
            step.problem = step.problem.or(problem);
        }
        self.pressed = Some(Pressed {
            click,
            layers,
            since: stage.view.clone(),
            holds,
        });
        step
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed.is_some()
    }

    /// Lets go of what is pressed. That clicks it when the pointer is still there.
    pub fn release(&mut self, stage: &Stage, point: Point) -> Step {
        let Some(pressed) = self.pressed.take() else {
            return Step::failed(Problem::NoInteraction);
        };
        let since = pressed.since;
        let step = self.point(stage, Some(point));
        // The variant it shows while it is held can have a link of its own.
        let shown = || {
            let layer = stage.view.slide.clicked(point);
            layer.filter(|layer| pressed.layers.contains(layer))
        };
        let Some(layer) = pressed.click.clone().or_else(shown) else {
            return step;
        };
        // While it is held, a layer can move away from the pointer by itself.
        let on = |view: &View| view.slide.clicked(point).as_ref() == Some(&layer);
        if !on(stage.view) && !(since.turned(stage.view, &layer) && on(&since)) {
            return step;
        }
        let view = if stage.view.has(&layer) {
            stage.view
        } else {
            &since
        };
        let Some(item) = view.slide.scene().get(&layer) else {
            return step;
        };
        let stage = Stage { view, ..*stage };
        let clicked = match item.node.design.interactions.get(CLICK) {
            Some(Open::Known(interaction)) => self.run(&stage, &layer, interaction),
            Some(Open::Later(_)) => Step::failed(Problem::NewerInk),
            None => Step {
                address: item.node.typography.link.clone(),
                ..Step::default()
            },
        };
        Step {
            layer: Some(layer),
            ..clicked
        }
    }

    /// Lets go without a click.
    pub fn cancel(&mut self) {
        self.pressed = None;
    }

    fn run(&mut self, stage: &Stage, layer: &str, interaction: &Interaction) -> Step {
        let mut step = Step::default();
        for action in &interaction.actions {
            let next = match action {
                Open::Known(Action::Go { to, transition }) => {
                    // A newer kind of transition still leads to the right screen.
                    let transition = transition.known().copied().unwrap_or_default();
                    self.go(stage.scene, to, transition)
                }
                Open::Known(Action::Back {}) => self.back(stage.scene),
                Open::Known(Action::Change { to }) => self.change(stage, layer, to),
                Open::Later(_) => Step::failed(Problem::NewerInk),
            };
            if let Some(moved) = next.moved {
                // Only the last move shows, but it starts from what was on screen.
                let from = step.moved.take().map_or(moved.from, |first| first.from);
                step.moved = Some(Move { from, ..moved });
            }
            if next.problem.is_some() {
                step.problem = next.problem;
                break;
            }
        }
        step.moved = step.moved.filter(|moved| moved.from != moved.to);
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
        if to == self.screen {
            return Step::default();
        }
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
    fn change(&mut self, stage: &Stage, layer: &str, to: &str) -> Step {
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
        // As designed again, unless an instance around it changed what is designed there.
        let designed = stage.document.nested(&instance).ok();
        let designed = designed.and_then(|instance| instance.master);
        let screen = stage.view.shot.screen.clone();
        let lasting = self.lasting.entry(screen).or_default();
        let around = |outer: &String| *outer != instance && is_in(&instance, outer);
        if designed.as_deref() == Some(to) && !lasting.keys().any(around) {
            lasting.remove(&instance);
        } else {
            lasting.insert(instance.clone(), to.into());
        }
        // The pointer is still there, so its triggers begin again from the new variant.
        self.hovered
            .retain(|hovered| !is_in(&hovered.layer, &instance));
        Step::default()
    }

    /// Returns to the last screen that still exists.
    pub fn back(&mut self, scene: &Scene) -> Step {
        while let Some(visit) = self.back.pop() {
            if !shows(scene, &visit.screen) || visit.screen == self.screen {
                continue;
            }
            let from = std::mem::replace(&mut self.screen, visit.screen);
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

/// What a layer shows while a trigger lasts.
fn hold(stage: &Stage, layer: &str, trigger: &str) -> (Vec<Hold>, Option<Problem>) {
    let item = stage.view.slide.scene().get(layer);
    let entry = item.and_then(|item| item.node.design.interactions.get(trigger));
    let Some(Open::Known(interaction)) = entry else {
        return (vec![], entry.map(|_| Problem::NewerInk));
    };
    let mut holds = vec![];
    for action in &interaction.actions {
        // No version of Ink writes another action here, because nothing could undo it.
        let Open::Known(Action::Change { to }) = action else {
            return (holds, Some(Problem::NewerInk));
        };
        let found = stage.view.variable(stage.document, layer, to);
        let Some(instance) = found.filter(|_| stage.document.is_component(to)) else {
            return (holds, Some(Problem::NoVariant { to: to.clone() }));
        };
        holds.push(Hold {
            instance,
            component: to.clone(),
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
            Motion::Instant | Motion::Dissolve => ([[0.; 2]; 2], along),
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
        match self.transition.easing {
            Easing::Linear => at,
            Easing::EaseIn => at.powi(3),
            Easing::EaseOut => 1. - (1. - at).powi(3),
            Easing::EaseInOut if at < 0.5 => 4. * at.powi(3),
            Easing::EaseInOut => 1. - (2. - 2. * at).powi(3) / 2.,
        }
    }
}

/// What the pointer reaches.
#[derive(Clone, Copy, Debug)]
enum Target<'a> {
    Layer {
        id: &'a str,
        /// The layer the pointer hits, which can be inside the one that reacts.
        hit: &'a str,
    },
    /// Text with a web address.
    Address(&'a str),
    /// A layer that does nothing, in front of anything else here.
    Blocked(&'a str),
    Nothing,
}

/// Whether a layer has one of these triggers.
fn has(item: &Item, triggers: &[&str]) -> bool {
    let interactions = &item.node.design.interactions;
    triggers.iter().any(|name| interactions.contains_key(*name))
}

fn has_address(item: &Item) -> bool {
    item.node.kind == Kind::Text && item.node.typography.link.is_some()
}

impl Slide {
    /// The layer a click at a point runs.
    fn clicked(&self, point: Point) -> Option<String> {
        self.met(point, &[CLICK])
    }

    /// The layer whose trigger the pointer meets first.
    fn met(&self, point: Point, triggers: &[&str]) -> Option<String> {
        match self.target(point, triggers, &|_| false) {
            Target::Layer { id, .. } | Target::Address(id) => Some(id.into()),
            Target::Blocked(_) | Target::Nothing => None,
        }
    }

    /// The layers with one of these triggers that the pointer is on, from the outside in.
    fn reached(&self, point: Point, triggers: &[&str]) -> Vec<String> {
        let Target::Layer { id, .. } = self.target(point, triggers, &|_| false) else {
            return vec![];
        };
        let around = self.scene().get(id).into_iter();
        let around = around.flat_map(|item| self.around(item));
        let mut found: Vec<_> = around
            .filter(|item| has(item, triggers))
            .map(|item| item.node.id.clone())
            .collect();
        found.reverse();
        found
    }

    /// Whether clicking or pressing a point does something.
    pub fn reacts(&self, point: Point) -> bool {
        self.clicked(point).is_some() || !self.reached(point, &[PRESS]).is_empty()
    }

    /// Whether anything on the screen has one of these triggers or a web address.
    pub fn is_linked(&self, triggers: &[&str]) -> bool {
        let mut items = self.scene().items.iter();
        items.any(|item| item.visible && (has_address(item) || has(item, triggers)))
    }

    /// Goes from front to back. The first layer that has one of the triggers wins, whether it has
    /// it itself or a layer around it does. Text and layers that paint nothing let the pointer
    /// through. A layer that `wanted` picks stops it even without a trigger.
    fn target<'a>(
        &'a self,
        point: Point,
        triggers: &[&str],
        wanted: &dyn Fn(&'a Item) -> bool,
    ) -> Target<'a> {
        if !(0. ..self.width).contains(&point.x) || !(0. ..self.height).contains(&point.y) {
            return Target::Nothing;
        }
        // What a layer that lets the click through would do, unless something in it does more.
        let mut waiting: Option<Target<'a>> = None;
        for item in self.under(point) {
            let own = has(item, triggers);
            if !own && triggers.contains(&CLICK) && has_address(item) {
                return Target::Address(&item.node.id);
            }
            let reacts = self.around(item).find(|layer| has(layer, triggers));
            let reacts = reacts.map(|layer| Target::Layer {
                id: &layer.node.id,
                hit: &item.node.id,
            });
            let stops = own || wanted(item) || self.stops(item, point);
            if let Some(Target::Layer { id: outer, .. }) = waiting {
                if let Some(inner @ Target::Layer { id, .. }) = reacts
                    && id != outer
                    && self.holds(outer, id)
                {
                    return inner;
                }
                if stops {
                    break;
                }
            } else if let Some(target) = reacts {
                if stops {
                    return target;
                }
                waiting = Some(target);
            } else if stops {
                return Target::Blocked(&item.node.id);
            }
        }
        waiting.unwrap_or(Target::Nothing)
    }

    /// Whether a layer that does nothing hides what is behind it at a point.
    fn stops(&self, item: &Item, point: Point) -> bool {
        item.node.kind != Kind::Text
            && item.node.paints()
            && hit::covers(item, point)
            && self.around(item).all(|layer| layer.node.opacity > 0.)
    }

    /// A layer and every layer it is in.
    fn around<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = &'a Item> {
        std::iter::successors(Some(item), |item| {
            item.parent_index.map(|parent| &self.scene().items[parent])
        })
    }

    fn holds(&self, outer: &str, inner: &str) -> bool {
        let inner = self.scene().get(inner);
        inner.is_some_and(|inner| self.around(inner).any(|layer| layer.node.id == outer))
    }

    /// Where layers that react to a click or a press can be clicked.
    pub fn hotspots(&self) -> impl Iterator<Item = Rect> {
        let screen = Rect {
            x: 0.,
            y: 0.,
            width: self.width,
            height: self.height,
        };
        let reacts =
            |item: &&Item| item.visible && (has_address(item) || has(item, &[CLICK, PRESS]));
        let seen = move |item: &Item| {
            let clips = self.around(item).skip(1).filter(|layer| layer.node.clip);
            clips
                .map(|layer| layer.bounds)
                .try_fold(geometry::intersect(item.bounds, screen)?, |area, clip| {
                    geometry::intersect(area, clip)
                })
        };
        let items = self.scene().items.iter().filter(reacts);
        items.filter_map(seen)
    }

    /// A place where the pointer reaches a layer or something inside it, or what is in the way. A
    /// layer that has one of the triggers itself is only reached where that one runs.
    fn place_on(&self, id: &str, triggers: &[&str]) -> Result<Point, Problem> {
        let scene = self.scene();
        let item = scene.get(id).ok_or(Problem::Elsewhere)?;
        if !item.visible {
            return Err(Problem::Hidden);
        }
        let linked = has(item, triggers);
        let mut problem = Problem::OutOfView;
        // The middle first, then outwards, so an ordinary button is clicked where people do.
        let half = f32::from(PLACES / 2);
        let mut places: Vec<[f32; 2]> = (0..PLACES)
            .flat_map(|x| (0..PLACES).map(move |y| [x, y]))
            .map(|place| place.map(|at| f32::from(at) - half))
            .collect();
        places.sort_by(|a, b| {
            let far = |place: &[f32; 2]| place[0].hypot(place[1]);
            far(a).total_cmp(&far(b))
        });
        for [x, y] in places {
            // Keep off the very edge, where rounding decides.
            let along = |at: f32| 0.5 + at / half * 0.48;
            let point = item.to_world(Point {
                x: item.local.width * along(x),
                y: item.local.height * along(y),
            });
            let inside = |hit: &Item| !linked && self.holds(id, &hit.node.id);
            let (runs, hit) = match self.target(point, triggers, &inside) {
                Target::Layer { id, hit } => (id, hit),
                Target::Address(id) => (id, id),
                Target::Blocked(hit) => (hit, hit),
                Target::Nothing => continue,
            };
            let reached = if linked {
                runs == id
            } else {
                // A label in a button is clicked when the button is.
                self.holds(id, hit) || (self.holds(runs, id) && self.shows_at(id, point))
            };
            if reached {
                return Ok(point);
            }
            if !matches!(problem, Problem::Covered { .. }) && scene.reaches(item, point) {
                let name = scene.get(hit).map(|item| item.node.name.clone());
                problem = Problem::Covered {
                    by: hit.into(),
                    name: name.unwrap_or_default(),
                };
            }
        }
        Err(problem)
    }

    /// Whether nothing solid outside a layer is in front of it at a point.
    fn shows_at(&self, id: &str, point: Point) -> bool {
        let held = |item: &Item| self.holds(id, &item.node.id);
        let mut under = self.under(point);
        under
            .find(|item| held(item) || self.stops(item, point))
            .is_some_and(held)
    }

    /// Every layer at a point, from front to back.
    fn under(&self, point: Point) -> impl Iterator<Item = &Item> {
        let scene = self.scene();
        scene.items.iter().rev().filter(move |item| {
            item.visible && hit::contains(item, point, 0.) && scene.reaches(item, point)
        })
    }
}

/// One thing to do in a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    /// Clicks a layer where it can be reached.
    Click(String),
    /// Clicks a point of the screen, measured from its top left corner.
    ClickAt([f32; 2]),
    /// Moves the pointer onto a layer, where it stays.
    Hover(String),
    /// Moves the pointer off the screen.
    Leave,
    /// Presses a layer and holds it.
    Press(String),
    /// Lets go of what is pressed, which clicks it.
    Release,
    Back,
}

/// Why a step of a run failed.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Problem {
    /// The layer is not on this screen.
    Elsewhere,
    /// The layer or something around it is hidden.
    Hidden,
    /// The layer lies outside the screen or a frame that clips it.
    OutOfView,
    /// Another layer takes the click.
    Covered { by: String, name: String },
    /// Nothing happens here.
    NoInteraction,
    /// There is no screen to go back to.
    NothingBefore,
    /// The link goes to a screen that is gone, or to a layer that is not a frame.
    MissingScreen { to: String },
    /// The link goes to a hidden screen.
    HiddenScreen { to: String },
    /// The layer is not in an instance that comes in this variant.
    NoVariant { to: String },
    /// Showing a variant keeps changing what is under the pointer.
    Restless,
    /// The screen can't be laid out this way.
    CannotShow { reason: String },
    /// The action comes from a newer version of Ink.
    NewerInk,
}

/// An instance and the component it shows from now on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Changed {
    pub instance: String,
    pub component: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trace {
    /// The place of the step in the list, from 0.
    pub step: usize,
    /// The layer that reacted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// The screen after the step.
    pub screen: String,
    /// A web address the step would open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Instances that show another variant after the step.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<Changed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    /// The screen it ended on.
    pub screen: String,
    /// Screens to go back to, the most recent last.
    pub back: Vec<String>,
    /// The component that instances on that screen show, where it is not the designed one.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, String>,
    /// Every step worked. The run stops at the first that does not.
    pub done: bool,
    pub trace: Vec<Trace>,
}

/// Whether nothing can follow a step. A hover or press that is broken doesn't stop a click.
fn stops(step: &Step) -> bool {
    matches!(
        step.problem,
        Some(Problem::CannotShow { .. } | Problem::Restless)
    )
}

/// Someone who uses a prototype without a window.
struct Hand<'a> {
    document: &'a Document,
    scene: &'a Scene,
    session: Session,
    view: Arc<View>,
}

impl Hand<'_> {
    /// Does something and waits for the screen to settle. A screen that can't be laid out
    /// afterwards leaves everything as it was.
    fn act(&mut self, event: impl FnOnce(&mut Session, &Stage) -> Step) -> Step {
        let (step, settled) = self.act_and_settle(event);
        // What else the pointer meets is not what this step was about.
        let settled = settled.problem;
        let settled = settled.filter(|problem| *problem == Problem::Restless);
        Step {
            problem: step.problem.or(settled),
            ..step
        }
    }

    /// `act`, with what the pointer met while the screen settled.
    fn act_and_settle(&mut self, event: impl FnOnce(&mut Session, &Stage) -> Step) -> (Step, Step) {
        let before = (self.session.clone(), self.view.clone());
        let (document, scene) = (self.document, self.scene);
        let view = &self.view;
        let stage = Stage {
            document,
            scene,
            view,
        };
        let step = event(&mut self.session, &stage);
        let mut met = Step::default();
        while self.session.shot() != self.view.shot {
            self.view = match View::new(document, scene, self.session.shot()) {
                Ok(view) => Arc::new(view),
                Err(reason) => {
                    (self.session, self.view) = before;
                    return (Step::failed(Problem::CannotShow { reason }), met);
                }
            };
            let view = &self.view;
            let stage = Stage {
                document,
                scene,
                view,
            };
            let settled = self.session.settle(&stage);
            met.layer = settled.layer.or(met.layer);
            met.problem = met.problem.or(settled.problem);
        }
        (step, met)
    }

    fn click(&mut self, point: Point) -> Step {
        if self.view.slide.clicked(point).is_none() {
            return Step::failed(Problem::NoInteraction);
        }
        let step = self.act(|session, stage| session.press(stage, point));
        if stops(&step) {
            return step;
        }
        self.act(|session, stage| session.release(stage, point))
    }

    /// Moves the pointer to a point, with what it meets there.
    fn reach(&mut self, point: Point) -> Step {
        let (step, met) = self.act_and_settle(|session, stage| session.point(stage, Some(point)));
        Step {
            layer: met.layer.or(step.layer),
            problem: step.problem.or(met.problem),
            ..step
        }
    }

    /// Moves the pointer onto a layer, which can move or be covered on the way.
    fn reach_layer(&mut self, id: &str, triggers: &[&str]) -> Result<(Point, Step), Problem> {
        for _ in 0..3 {
            let point = match self.view.slide.place_on(id, triggers) {
                Ok(point) => point,
                // What the last step hovers can be in the way.
                Err(_) if !self.session.hovered.is_empty() => {
                    self.act(|session, stage| session.point(stage, None));
                    self.view.slide.place_on(id, triggers)?
                }
                Err(problem) => return Err(problem),
            };
            let wanted = self.view.slide.met(point, triggers);
            let step = self.reach(point);
            if stops(&step) {
                return Ok((point, step));
            }
            let mut hovered = self.session.hovered.iter();
            let there = match &wanted {
                Some(layer) if triggers == [HOVER] => hovered.any(|own| own.layer == *layer),
                _ => self.view.slide.met(point, triggers) == wanted,
            };
            if there {
                let layer = wanted;
                return Ok((point, Step { layer, ..step }));
            }
            // What was hovered before can still claim the place. It gives way from outside.
            if triggers == [HOVER] {
                self.act(|session, stage| session.point(stage, None));
            }
        }
        Err(Problem::Restless)
    }

    fn does(&mut self, input: &Input) -> Step {
        if self.session.is_pressed() && *input != Input::Release {
            self.act(|session, _| {
                session.cancel();
                Step::default()
            });
        }
        match input {
            Input::Click(id) => match self.reach_layer(id, &[CLICK]) {
                Ok((_, step)) if stops(&step) => step,
                Ok((point, _)) => self.click(point),
                Err(problem) => Step::failed(problem),
            },
            Input::ClickAt([x, y]) => {
                let point = Point { x: *x, y: *y };
                let step = self.reach(point);
                if stops(&step) {
                    step
                } else {
                    self.click(point)
                }
            }
            Input::Hover(id) => match self.reach_layer(id, &[HOVER]) {
                Ok((_, step)) if step.layer.is_none() && step.problem.is_none() => {
                    Step::failed(Problem::NoInteraction)
                }
                Ok((_, step)) => step,
                Err(problem) => Step::failed(problem),
            },
            Input::Leave => self.act(|session, stage| session.point(stage, None)),
            Input::Press(id) => match self.reach_layer(id, &[PRESS, CLICK]) {
                Ok((_, step)) if stops(&step) => step,
                Ok((point, _)) => self.act(|session, stage| session.press(stage, point)),
                Err(problem) => Step::failed(problem),
            },
            Input::Release => match self.session.pointer {
                Some(point) => self.act(|session, stage| session.release(stage, point)),
                None => Step::failed(Problem::NoInteraction),
            },
            Input::Back => self.act(|session, stage| session.back(stage.scene)),
        }
    }

    /// Instances on the screen `before` that show another component now.
    fn changed(&self, before: Shot) -> Vec<Changed> {
        let stays = self.session.screen() == before.screen;
        let after = self.session.shot_of(&before.screen).looks;
        // What the pointer did to a screen ends with leaving it.
        let shown = |look: &Look| {
            let look = if stays {
                look.shown()
            } else {
                look.lasting.as_ref()
            };
            look.cloned()
        };
        let instances: BTreeSet<_> = before.looks.keys().chain(after.keys()).collect();
        let changed = instances.into_iter().filter_map(|id| {
            let now = after.get(id).and_then(shown);
            if before.looks.get(id).and_then(shown) == now {
                return None;
            }
            let designed = || {
                let node = self.document.nested(id).ok();
                node.and_then(|node| node.master)
            };
            let look = stays.then(|| self.view.look(self.document, id)).flatten();
            let rest = || look.and_then(|look| look.lasting).or_else(designed);
            Some(Changed {
                instance: id.clone(),
                component: now.or_else(rest)?,
            })
        });
        changed.collect()
    }
}

/// Uses a prototype from a screen on, and stops at the first step that fails.
pub fn run(
    document: &Document,
    scene: &Scene,
    start: &str,
    inputs: &[Input],
) -> Result<Run, String> {
    if inputs.len() > MOST_STEPS {
        return Err(format!("One run is limited to {MOST_STEPS} steps"));
    }
    let session = Session::new(start);
    let view = Arc::new(View::new(document, scene, session.shot())?);
    let mut hand = Hand {
        document,
        scene,
        session,
        view,
    };
    let mut trace = Vec::new();
    for (index, input) in inputs.iter().enumerate() {
        let before = hand.session.shot();
        let step = hand.does(input);
        let failed = step.problem.is_some();
        trace.push(Trace {
            step: index,
            layer: step.layer,
            screen: hand.session.screen().into(),
            address: step.address,
            changed: hand.changed(before),
            problem: step.problem,
        });
        if failed {
            break;
        }
    }
    let looks = hand.session.shot().looks;
    let ids = looks.keys().filter(|id| hand.view.has(id));
    let variants = ids.filter_map(|id| Some((id.clone(), looks[id].shown()?.clone())));
    let variants = variants.collect();
    Ok(Run {
        screen: hand.session.screen().into(),
        back: hand.session.history().map(str::to_owned).collect(),
        variants,
        done: trace.iter().all(|step| step.problem.is_none()),
        trace,
    })
}

/// Frames with a link to follow from `id`, for drawing them ahead of time.
pub fn next_screens(document: &Document, slide: &Slide) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for item in &slide.scene().items {
        let interactions = item.node.design.interactions.values();
        for action in interactions
            .filter_map(Open::known)
            .flat_map(|i| &i.actions)
        {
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
