//! Layers that follow the pointer, scrolling and values, and those someone can drag.
//!
//! A view puts every layer where its reactions have it, so clicks meet it there too. Only what a
//! spring still has to catch up with is kept here, and only `advance` lets time pass for it.

use super::{view::Port, *};
use crate::{boolean, geometry};
use ink_model::{Cause, DRAG, Dragging, Node, ReactionPose, Spring};
use tiny_skia::Transform;

/// How far the pointer goes before a press drags, in units of the screen.
const SLACK: f32 = 4.;
/// The longest that a spring keeps a layer moving, in milliseconds.
const LONGEST: f32 = 10_000.;
/// How close to its rest a spring is done, with the speed it may still have.
const NEAR_PROGRESS: [f32; 2] = [5e-4, 5e-3];
const NEAR_PLACE: [f32; 2] = [0.05, 1.];

/// How far a layer was dragged, from where it rested to where it comes to rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Dragged {
    pub layer: String,
    pub by: [f32; 2],
}

/// Something that a spring pulls to where it belongs.
#[derive(Clone)]
struct Weight<const N: usize> {
    at: [f32; N],
    speed: [f32; N],
    spring: Spring,
    /// Milliseconds it has moved. The first frame only starts its clock, because nobody knows how
    /// long ago the one before was.
    age: Option<f32>,
}

impl<const N: usize> Weight<N> {
    fn new(at: [f32; N], speed: [f32; N], spring: Spring) -> Self {
        Self {
            at,
            speed,
            spring,
            age: None,
        }
    }

    /// Moves on. False once it is there.
    fn advance(&mut self, goal: [f32; N], ms: f32, [close, slow]: [f32; 2]) -> bool {
        let Some(age) = &mut self.age else {
            self.age = Some(0.);
            return true;
        };
        *age += ms;
        let mut moves = false;
        for axis in 0..N {
            let gap = self.at[axis] - goal[axis];
            let (gap, speed) = self.spring.swing(gap, self.speed[axis], ms / 1000.);
            self.at[axis] = goal[axis] + gap;
            self.speed[axis] = speed;
            moves |= gap.abs() > close || speed.abs() > slow;
        }
        moves && *age < LONGEST
    }
}

/// The layer a value belongs to, and its name.
type Key = (String, String);

/// A dragged layer on its way to where it rests.
#[derive(Clone)]
struct Slide {
    weight: Weight<2>,
    drag: Dragging,
    key: Option<Key>,
}

/// The hold someone has on a layer they can drag.
#[derive(Clone)]
struct Grip {
    layer: String,
    drag: Dragging,
    key: Option<Key>,
    /// What the value was set to before, if it was.
    was: Option<Scalar>,
    /// Where the layer rested, and where it was when it was taken.
    rest: [f32; 2],
    from: [f32; 2],
    /// Where the pointer took it.
    start: Point,
    /// The space of the layer around it, as it was then.
    space: Transform,
    at: [f32; 2],
    /// Where it was a frame ago. Without one no frame has passed.
    last: Option<[f32; 2]>,
    speed: [f32; 2],
    moved: bool,
}

/// What someone has moved in a prototype. Nothing here is stored in the document.
#[derive(Clone, Default)]
pub(super) struct Motions {
    /// Layers that a click brought to their other end.
    tapped: BTreeSet<String>,
    /// Where dragged layers rest that no value keeps track of.
    rests: BTreeMap<String, [f32; 2]>,
    /// How far every reaction with a spring has to come, by layer and name.
    goals: BTreeMap<Key, f32>,
    lags: BTreeMap<Key, Weight<1>>,
    /// Where values have the layers that can be dragged.
    places: BTreeMap<String, [f32; 2]>,
    slides: BTreeMap<String, Slide>,
    grip: Option<Grip>,
    calm: bool,
}

impl Motions {
    /// What a shot has to know. Springs only move layers on the screen that shows.
    pub fn shown(&self, current: bool) -> Shot {
        let tapped = self.tapped.iter();
        let mut shot = Shot {
            active: tapped.map(|id| (id.clone(), CLICK.into())).collect(),
            offsets: self.rests.clone(),
            ..Shot::default()
        };
        if !current {
            return shot;
        }
        let lags = self.lags.iter();
        shot.lags = lags.map(|(key, lag)| (key.clone(), lag.at[0])).collect();
        for (layer, slide) in &self.slides {
            let at = slide.weight.at;
            shot.offsets.insert(layer.clone(), at);
            if let Some((key, value)) = slide.key.clone().zip(slide.drag.read(at)) {
                shot.live.insert(key, Scalar::Number(value));
            }
        }
        if let Some(grip) = &self.grip {
            shot.offsets.insert(grip.layer.clone(), grip.at);
            if grip.moved {
                shot.active.insert((grip.layer.clone(), DRAG.into()));
            }
        }
        shot
    }

    /// Another screen comes, or the pointer goes.
    pub fn lift(&mut self) {
        *self = Self {
            tapped: std::mem::take(&mut self.tapped),
            rests: std::mem::take(&mut self.rests),
            calm: self.calm,
            ..Self::default()
        };
    }

    /// Shows everything as it is drawn again.
    pub fn reset(&mut self) {
        *self = Self {
            calm: self.calm,
            ..Self::default()
        };
    }

    /// Leaves out what springs still do to some layers.
    pub fn settle(&mut self, layers: &[String]) {
        self.lags.retain(|(layer, _), _| !layers.contains(layer));
    }

    pub fn tap(&mut self, layer: &str) {
        if !self.tapped.remove(layer) {
            self.tapped.insert(layer.into());
        }
    }

    fn slide(&mut self, layer: String, slide: Slide, goal: [f32; 2]) {
        if !self.calm && slide.weight.at != goal {
            self.slides.insert(layer, slide);
        }
    }
}

/// Whether a layer has a reaction to a trigger, or can be dragged.
pub(super) fn reacts(node: &Node, trigger: &str) -> bool {
    let design = &node.design;
    if trigger == DRAG {
        return design.prototype.contains_key(DRAG) && design.dragging().is_some();
    }
    let is_met = |by: &Cause| match by {
        Cause::Hover => trigger == HOVER,
        Cause::Press => trigger == PRESS,
        Cause::Tap => trigger == CLICK,
        _ => false,
    };
    has_reactions(node) && design.reactions().values().any(|own| is_met(&own.by))
}

fn has_reactions(node: &Node) -> bool {
    node.design.prototype.contains_key("reactions")
}

/// Whether playing can put the layer somewhere else.
pub(super) fn can_move(node: &Node) -> bool {
    has_reactions(node) || node.design.prototype.contains_key(DRAG)
}

/// Reads a value from a layer outwards.
type Read<'a> = &'a dyn Fn(&str, &str) -> Option<Scalar>;

/// How far the cause of a reaction has come, from 0 to 1.
fn progress(
    scene: &Scene,
    ports: &[Port],
    shot: &Shot,
    item: &Item,
    by: &Cause,
    read: Read,
) -> f32 {
    let id = &item.node.id;
    let is_on = |trigger: &str| {
        let on = shot.active.contains(&(id.clone(), trigger.to_owned()));
        f32::from(u8::from(on))
    };
    match by {
        Cause::Hover => is_on(HOVER),
        Cause::Press => is_on(PRESS),
        Cause::Tap => is_on(CLICK),
        Cause::Drag => is_on(DRAG),
        Cause::Scroll(scroll) => {
            let parent = |index: &usize| scene.items[*index].parent_index;
            let mut around = std::iter::successors(item.parent_index, parent);
            let port = around.find_map(|index| {
                let id = &scene.items[index].node.id;
                ports.iter().find(|port| port.id == *id)
            });
            scroll.along(port.map_or([0.; 2], |port| port.offset))
        }
        Cause::Value(follow) => read(id, &follow.value).map_or(0., |value| follow.along(&value)),
    }
}

/// What reactions and dragging make of a layer.
fn pose(
    scene: &Scene,
    ports: &[Port],
    shot: &Shot,
    item: &Item,
    read: Read,
) -> Option<ReactionPose> {
    if !can_move(&item.node) {
        return None;
    }
    let (id, design) = (&item.node.id, &item.node.design);
    let mut pose = ReactionPose::default();
    if has_reactions(&item.node) {
        for (name, reaction) in design.reactions() {
            let lag = shot.lags.get(&(id.clone(), name)).copied();
            let at = lag.unwrap_or_else(|| progress(scene, ports, shot, item, &reaction.by, read));
            reaction.bring(at, &mut pose);
        }
    }
    if let Some(drag) = design.dragging() {
        let said = || drag.place(&read(id, &drag.sets.as_ref()?.value)?);
        let at = shot.offsets.get(id).copied().or_else(said);
        let [x, y] = drag.within(at.unwrap_or_default());
        pose.x += x;
        pose.y += y;
    }
    (pose != ReactionPose::default()).then_some(pose)
}

/// Puts the layers of a screen where their reactions have them, without laying it out again.
pub(super) fn bring(scene: &mut Scene, ports: &[Port], shot: &Shot, read: Read) {
    let items = scene.items.iter();
    let poses: Vec<_> = items
        .map(|item| pose(scene, ports, shot, item, read))
        .collect();
    if poses.iter().all(Option::is_none) {
        return;
    }
    // How each layer was moved in the world, for what is in it.
    let mut ways: Vec<Option<Transform>> = vec![None; poses.len()];
    let mut reshapes = vec![false; poses.len()];
    for (index, pose) in poses.into_iter().enumerate() {
        let parent = scene.items[index].parent_index;
        let mut way = parent.and_then(|parent| ways[parent]);
        let space = parent.map_or(Transform::identity(), |parent| scene.items[parent].world);
        let item = &mut scene.items[index];
        if let Some(way) = way {
            item.world = way.pre_concat(item.world);
        }
        if let Some((mut pose, back)) = pose.zip(space.invert()) {
            if pose.scale < 1e-4 {
                // Nothing shows, and a transform that flattens everything can't be undone.
                (pose.scale, pose.opacity) = (1., 0.);
            }
            let middle = Point {
                x: item.local.width / 2.,
                y: item.local.height / 2.,
            };
            let Point { x, y } = geometry::map(back.pre_concat(item.world), middle);
            let own = Transform::from_translate(pose.x, pose.y)
                .pre_rotate_at(pose.rotation, x, y)
                .pre_translate(x, y)
                .pre_scale(pose.scale, pose.scale)
                .pre_translate(-x, -y);
            let own = space.pre_concat(own).pre_concat(back);
            item.world = own.pre_concat(item.world);
            item.local.x += pose.x;
            item.local.y += pose.y;
            item.node.rotation += pose.rotation;
            item.node.opacity = (item.node.opacity * pose.opacity).clamp(0., 1.);
            way = Some(way.map_or(own, |way| own.pre_concat(way)));
            reshapes[index] = item.absorbed;
        }
        if way.is_some() {
            item.bounds = geometry::cover(item.world, item.frame());
        }
        ways[index] = way;
    }
    // Children come after their parent, so walking backwards sees them first.
    for index in (0..scene.items.len()).rev() {
        if reshapes[index] {
            boolean::draw(&mut scene.items, index);
            let item = &scene.items[index];
            if let Some(parent) = item.parent_index.filter(|_| item.absorbed) {
                reshapes[parent] = true;
            }
        }
    }
}

impl Shot {
    /// The values that layers follow, which go along with one that slides.
    pub(super) fn followed(&self) -> Values {
        let mut values = self.values.clone();
        values.extend(self.live.clone());
        values
    }

    /// What moves layers that `near` picks.
    fn moved(&self, near: &dyn Fn(&str) -> bool) -> [BTreeMap<String, Vec<f32>>; 2] {
        let lags = self.lags.iter().filter(|((id, _), _)| near(id));
        let mut found = BTreeMap::<String, Vec<f32>>::new();
        for ((id, _), at) in lags {
            found.entry(id.clone()).or_default().push(*at);
        }
        let offsets = self.offsets.iter().filter(|(id, _)| near(id));
        let offsets = offsets.map(|(id, at)| (id.clone(), at.to_vec()));
        [found, offsets.collect()]
    }

    fn active_on(&self, near: &dyn Fn(&str) -> bool, wanted: bool) -> Vec<&Key> {
        let active = self.active.iter();
        active.filter(|(id, _)| near(id) == wanted).collect()
    }

    /// Whether layers that `near` picks move otherwise in another shot, and whether the pointer
    /// does something else to the rest.
    pub(super) fn moves_apart(&self, now: &Self, near: &dyn Fn(&str) -> bool) -> [bool; 2] {
        let own = self.moved(near) != now.moved(near)
            || self.active_on(near, true) != now.active_on(near, true);
        [
            own,
            self.active_on(near, false) != now.active_on(near, false),
        ]
    }
}

/// The value that keeps track of a layer that can be dragged, and where that has it.
fn tied(stage: &Stage, layer: &str, drag: &Dragging) -> Option<(Key, [f32; 2])> {
    let name = &drag.sets.as_ref()?.value;
    let (key, value) = stage.view.value(stage.document, layer, name)?;
    Some((key, drag.place(&value)?))
}

impl Session {
    /// Without springs every layer is where it belongs at once, as in a run and for people who
    /// ask for less motion.
    pub fn set_calm(&mut self, calm: bool) {
        self.motions.calm = calm;
        if calm {
            self.motions.lags.clear();
            self.motions.slides.clear();
        }
    }

    /// Whether time has to pass for a spring or for the speed of what is dragged.
    pub fn is_moving(&self) -> bool {
        let motions = &self.motions;
        let pulls = motions.grip.is_some() && self.pressed.is_some();
        pulls || !(motions.lags.is_empty() && motions.slides.is_empty())
    }

    pub fn is_dragging(&self) -> bool {
        let grip = self.motions.grip.as_ref();
        self.pressed.is_some() && grip.is_some_and(|grip| grip.moved)
    }

    /// Lets time pass for springs. Delays have `pass`.
    pub fn advance(&mut self, ms: f32) {
        let motions = &mut self.motions;
        let (goals, places, rests) = (&motions.goals, &motions.places, &motions.rests);
        motions.lags.retain(|key, lag| {
            let goal = goals.get(key).copied();
            goal.is_some_and(|goal| lag.advance([goal], ms, NEAR_PROGRESS))
        });
        motions.slides.retain(|layer, slide| {
            let known = if slide.key.is_some() { places } else { rests };
            let goal = known.get(layer).copied().unwrap_or_default();
            slide.weight.advance(goal, ms, NEAR_PLACE)
        });
        if let Some(grip) = &mut motions.grip {
            let Some(last) = grip.last else {
                grip.last = Some(grip.at);
                return;
            };
            if ms >= 1. {
                let now = [0, 1].map(|axis| (grip.at[axis] - last[axis]) / ms * 1000.);
                grip.speed = [0, 1].map(|axis| (grip.speed[axis] + now[axis]) / 2.);
                grip.last = Some(grip.at);
            }
        }
    }

    /// Notes where reactions have to come now, and lets springs catch up from where they were.
    pub(super) fn drive(&mut self, stage: &Stage) {
        let (view, motions) = (stage.view, &mut self.motions);
        let read = |id: &str, name: &str| Some(view.value(stage.document, id, name)?.1);
        for item in &view.scene().items {
            if !can_move(&item.node) {
                continue;
            }
            let (id, design) = (&item.node.id, &item.node.design);
            for (name, reaction) in design.reactions() {
                let Some(spring) = reaction.spring else {
                    continue;
                };
                let (scene, shot) = (view.scene(), &view.shot);
                let goal = progress(scene, &view.ports, shot, item, &reaction.by, &read);
                let key = (id.clone(), name);
                let before = motions.goals.insert(key.clone(), goal);
                let Some(before) = before.filter(|before| *before != goal && !motions.calm) else {
                    continue;
                };
                let lag = motions.lags.entry(key);
                let lag = lag.or_insert_with(|| Weight::new([before], [0.], spring));
                lag.spring = spring;
                lag.age = lag.age.map(|_| 0.);
            }
            let Some(drag) = design.dragging() else {
                continue;
            };
            let Some((key, place)) = tied(stage, id, &drag) else {
                continue;
            };
            let before = motions.places.insert(id.clone(), place);
            let is_held = motions.grip.as_ref().is_some_and(|grip| grip.layer == *id);
            if let Some(before) = before.filter(|_| !is_held)
                && before != place
                && !motions.slides.contains_key(id)
            {
                let slide = Slide {
                    weight: Weight::new(before, [0.; 2], drag.spring()),
                    drag,
                    key: Some(key),
                };
                motions.slide(id.clone(), slide, place);
            }
        }
    }

    /// Takes hold of a layer, which stays where it is until the pointer moves.
    pub(super) fn grab(&mut self, stage: &Stage, layer: &str, start: Point) {
        let view = stage.view;
        let Some(item) = view.item(layer) else {
            return;
        };
        let Some(drag) = item.node.design.dragging() else {
            return;
        };
        let parent = item.parent_index.map(|parent| &view.scene().items[parent]);
        let (key, rest) = match tied(stage, layer, &drag) {
            Some((key, place)) => (Some(key), place),
            None => {
                let rest = self.motions.rests.get(layer).copied();
                (None, drag.within(rest.unwrap_or_default()))
            }
        };
        let slides = self.motions.slides.remove(layer);
        let from = slides.map_or(rest, |slide| slide.weight.at);
        self.motions.grip = Some(Grip {
            layer: layer.into(),
            was: key.as_ref().and_then(|key| self.values.get(key).cloned()),
            drag,
            key,
            rest,
            from,
            start,
            space: parent.map_or(Transform::identity(), |parent| parent.world),
            at: from,
            last: None,
            speed: [0.; 2],
            moved: false,
        });
    }

    /// Brings what is dragged to the pointer. Gives how states come that follow its value.
    pub(super) fn pull(&mut self, stage: &Stage) -> Option<Transition> {
        self.pressed.as_ref()?;
        let pointer = self.pointer?;
        let grip = self.motions.grip.as_mut()?;
        let far = (pointer.x - grip.start.x).hypot(pointer.y - grip.start.y);
        if !grip.moved && far < SLACK {
            return None;
        }
        let back = grip.space.invert()?;
        let [to, from] = [pointer, grip.start].map(|point| geometry::map(back, point));
        grip.moved = true;
        let at = [grip.from[0] + to.x - from.x, grip.from[1] + to.y - from.y];
        grip.at = grip.drag.within(at);
        let (key, value) = grip.key.clone().zip(grip.drag.read(grip.at))?;
        let before = self.values.clone();
        self.values.insert(key, Scalar::Number(value));
        self.turning(stage, &before)
    }

    /// Drags what is pressed by a distance in the space of the layer around it, wherever the
    /// pointer has to go for that.
    pub fn drag(&mut self, stage: &Stage, by: [f32; 2]) -> Step {
        let Some(grip) = self
            .motions
            .grip
            .as_mut()
            .filter(|_| self.pressed.is_some())
        else {
            return Step::failed(Problem::NoInteraction);
        };
        grip.moved = true;
        let zero = geometry::map(grip.space, Point { x: 0., y: 0. });
        let to = geometry::map(grip.space, Point { x: by[0], y: by[1] });
        let at = Point {
            x: grip.start.x + to.x - zero.x,
            y: grip.start.y + to.y - zero.y,
        };
        self.point(stage, Some(at))
    }

    /// Lets go of what is dragged, which goes on to where it rests. Nothing when it was not moved.
    pub(super) fn put_down(&mut self, stage: &Stage, point: Point) -> Option<Dragged> {
        self.motions.grip.as_ref()?;
        self.pointer = Some(point);
        self.pull(stage);
        let grip = self.motions.grip.take()?;
        let goal = if grip.moved {
            grip.drag.rest(grip.at, grip.speed)
        } else {
            grip.rest
        };
        if grip.moved {
            match grip.key.clone().zip(grip.drag.read(goal)) {
                Some((key, value)) => {
                    let value = Scalar::Number(value);
                    let place = grip.drag.place(&value).unwrap_or(goal);
                    self.motions.places.insert(grip.layer.clone(), place);
                    self.values.insert(key, value);
                }
                None => {
                    self.motions.rests.insert(grip.layer.clone(), goal);
                }
            }
        }
        let by = [0, 1].map(|axis| ((goal[axis] - grip.rest[axis]) * 100.).round() / 100.);
        let dragged = grip.moved.then(|| Dragged {
            layer: grip.layer.clone(),
            by,
        });
        self.fly(grip, goal);
        dragged
    }

    fn fly(&mut self, grip: Grip, goal: [f32; 2]) {
        let slide = Slide {
            weight: Weight::new(grip.at, grip.speed, grip.drag.spring()),
            drag: grip.drag,
            key: grip.key,
        };
        self.motions.slide(grip.layer, slide, goal);
    }

    /// Lets go of what is dragged and puts it back.
    pub(super) fn give_up(&mut self) {
        let Some(mut grip) = self.motions.grip.take() else {
            return;
        };
        if let Some(key) = grip.key.clone().filter(|_| grip.moved) {
            match grip.was.take() {
                Some(was) => self.values.insert(key, was),
                None => self.values.remove(&key),
            };
            self.motions.places.insert(grip.layer.clone(), grip.rest);
        }
        grip.speed = [0.; 2];
        let rest = grip.rest;
        self.fly(grip, rest);
    }
}
