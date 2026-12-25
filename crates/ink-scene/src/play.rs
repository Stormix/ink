//! Plays a design: what a click reaches, and which screen comes next.
//!
//! There is no window or clock here, so the player, agents and tests all get the same answers.

use crate::{Item, Scene, deck::Slide, geometry, hit};
use ink_model::{
    Action, CLICK, Document, Easing, Edge, Interaction, Kind, Motion, Open, Point, Rect, Transition,
};
use serde::{Deserialize, Serialize};

/// Screens kept for going back.
const MOST_VISITS: usize = 1_000;
/// Steps one run may take.
pub const MOST_STEPS: usize = 500;
/// Places tried along each side of a layer when looking for one that can be clicked.
const PLACES: u8 = 7;

/// Someone using a prototype. It is never stored in the document.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    start: String,
    screen: String,
    back: Vec<Visit>,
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
        }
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

    /// Clicks a point of the current screen, which `slide` shows.
    pub fn click(&mut self, scene: &Scene, slide: &Slide, point: Point) -> Step {
        match slide.click_at(point) {
            Target::Layer {
                id, interaction, ..
            } => {
                let id = id.to_owned();
                let mut step = match interaction {
                    Open::Known(interaction) => self.run(scene, interaction),
                    Open::Later(_) => Step::failed(Problem::NewerInk),
                };
                step.layer = Some(id);
                step
            }
            Target::Address { id, address } => Step {
                layer: Some(id.into()),
                address: Some(address.into()),
                ..Step::default()
            },
            Target::Blocked(_) | Target::Nothing => Step::failed(Problem::NoInteraction),
        }
    }

    fn run(&mut self, scene: &Scene, interaction: &Interaction) -> Step {
        let mut step = Step::default();
        for action in &interaction.actions {
            let next = match action {
                Open::Known(Action::Go { to, transition }) => {
                    // A newer kind of transition still leads to the right screen.
                    let transition = transition.known().copied().unwrap_or_default();
                    self.go(scene, to, transition)
                }
                Open::Known(Action::Back {}) => self.back(scene),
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

    /// Returns to the last screen that still exists.
    pub fn back(&mut self, scene: &Scene) -> Step {
        while let Some(visit) = self.back.pop() {
            if !shows(scene, &visit.screen) || visit.screen == self.screen {
                continue;
            }
            let from = std::mem::replace(&mut self.screen, visit.screen);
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

/// What a click reaches.
#[derive(Clone, Copy, Debug)]
enum Target<'a> {
    Layer {
        id: &'a str,
        interaction: &'a Open<Interaction>,
        /// The layer the click hits, which can be inside the one that reacts.
        hit: &'a str,
    },
    Address {
        id: &'a str,
        address: &'a str,
    },
    /// A layer that does nothing, in front of anything else here.
    Blocked(&'a str),
    Nothing,
}

impl Slide {
    /// Goes from front to back. The first layer that does something wins, whether it does so itself
    /// or a layer around it does. Text and layers that paint nothing let the click through.
    fn click_at(&self, point: Point) -> Target<'_> {
        self.click_until(point, &|_| false)
    }

    /// Whether a click at a point does something.
    pub fn reacts(&self, point: Point) -> bool {
        matches!(
            self.click_at(point),
            Target::Layer { .. } | Target::Address { .. }
        )
    }

    /// Like `click_at`, but stops at a layer `wanted` picks even when it does nothing.
    fn click_until<'a>(&'a self, point: Point, wanted: &dyn Fn(&'a Item) -> bool) -> Target<'a> {
        if !(0. ..self.width).contains(&point.x) || !(0. ..self.height).contains(&point.y) {
            return Target::Nothing;
        }
        // What a layer that lets the click through would do, unless something in it does more.
        let mut waiting: Option<Target<'a>> = None;
        for item in self.under(point) {
            let own = item.node.design.interactions.contains_key(CLICK);
            let address = item.node.typography.link.as_deref();
            if !own
                && item.node.kind == Kind::Text
                && let Some(address) = address
            {
                return Target::Address {
                    id: &item.node.id,
                    address,
                };
            }
            let reacts = self.around(item).find_map(|layer| {
                Some(Target::Layer {
                    id: &layer.node.id,
                    interaction: layer.node.design.interactions.get(CLICK)?,
                    hit: &item.node.id,
                })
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

    /// Where layers that react to a click can be clicked.
    pub fn hotspots(&self) -> impl Iterator<Item = Rect> {
        let screen = Rect {
            x: 0.,
            y: 0.,
            width: self.width,
            height: self.height,
        };
        let reacts = |item: &&Item| {
            let text = item.node.kind == Kind::Text && item.node.typography.link.is_some();
            item.visible && (text || item.node.design.interactions.contains_key(CLICK))
        };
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

    /// A place where a click reaches a layer or something inside it, or what is in the way. A
    /// layer with a link of its own is only reached where that link runs.
    fn place_on(&self, id: &str) -> Result<Point, Problem> {
        let scene = self.scene();
        let item = scene.get(id).ok_or(Problem::Elsewhere)?;
        if !item.visible {
            return Err(Problem::Hidden);
        }
        let linked = item.node.design.interactions.contains_key(CLICK);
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
            let (runs, hit) = match self.click_until(point, &inside) {
                Target::Layer { id, hit, .. } => (id, hit),
                Target::Address { id, .. } => (id, id),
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
    /// The action comes from a newer version of Ink.
    NewerInk,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Run {
    /// The screen it ended on.
    pub screen: String,
    /// Screens to go back to, the most recent last.
    pub back: Vec<String>,
    /// Every step worked. The run stops at the first that does not.
    pub done: bool,
    pub trace: Vec<Trace>,
}

/// Uses a prototype from a screen on, and stops at the first step that fails.
pub fn run(scene: &Scene, start: &str, inputs: &[Input]) -> Result<Run, String> {
    if !shows(scene, start) {
        return Err(format!("{start} is not a frame that can be played"));
    }
    if inputs.len() > MOST_STEPS {
        return Err(format!("One run is limited to {MOST_STEPS} steps"));
    }
    let mut session = Session::new(start);
    let mut trace = Vec::new();
    let mut slide = Slide::new(scene, start)?;
    for (index, input) in inputs.iter().enumerate() {
        let step = match input {
            Input::Click(id) => match slide.place_on(id) {
                Ok(point) => session.click(scene, &slide, point),
                Err(problem) => Step::failed(problem),
            },
            Input::ClickAt([x, y]) => session.click(scene, &slide, Point { x: *x, y: *y }),
            Input::Back => session.back(scene),
        };
        let failed = step.problem.is_some();
        trace.push(Trace {
            step: index,
            layer: step.layer,
            screen: session.screen().into(),
            address: step.address,
            problem: step.problem,
        });
        if failed {
            break;
        }
        if step.moved.is_some() {
            slide = Slide::new(scene, session.screen())?;
        }
    }
    Ok(Run {
        screen: session.screen().into(),
        back: session.history().map(str::to_owned).collect(),
        done: trace.iter().all(|step| step.problem.is_none()),
        trace,
    })
}

/// Frames with a link to follow from `id`, for drawing them ahead of time.
pub fn next_screens(document: &Document, slide: &Slide) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for item in &slide.scene().items {
        for (_, target) in item.node.links() {
            if !found.contains(&target) && document.is_screen(&target) {
                found.push(target);
            }
        }
    }
    found
}
