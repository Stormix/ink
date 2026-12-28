//! Uses a prototype without a window, for agents and tests.

use super::{view::Ground, *};

/// Steps one run may take.
pub const MOST_STEPS: usize = 500;
/// The longest that one step of a run can wait, in milliseconds.
const LONGEST_WAIT: f32 = 60_000.;
/// The largest player a run can ask for.
const WIDEST: f32 = 16_384.;
/// Delays that may end within one step of a run.
const MOST_DELAYS: usize = 200;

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
    /// Moves the pointer to a point of the screen.
    MoveTo([f32; 2]),
    /// Moves the pointer off the screen.
    Leave,
    /// Presses a layer and holds it.
    Press(String),
    /// Lets go of what is pressed, which clicks it.
    Release,
    /// Drags a layer by a distance and lets go, without throwing it.
    Drag {
        layer: String,
        by: [f32; 2],
    },
    /// Clicks beside the top frame that closes then, and leaves the screen with the pointer.
    Outside,
    /// Presses a key, such as `Enter`.
    Key(String),
    /// Types into a layer in place of what it holds.
    Fill {
        layer: String,
        text: String,
    },
    /// Scrolls until a layer shows.
    Scroll(String),
    /// Scrolls what is under a layer by a distance.
    ScrollBy {
        layer: String,
        by: [f32; 2],
    },
    /// Gives the player another size, in units of the screen.
    Resize([f32; 2]),
    /// Waits some milliseconds, which is the only time that passes in a run.
    Wait(f32),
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
    /// The layer shows once this frame is scrolled.
    NeedsScroll { frame: String },
    /// Nothing scrolls here, or not that way.
    NothingToScroll,
    /// Nothing is open that can be closed.
    NothingOpen,
    /// The frame to open is the screen itself.
    AlreadyShown { to: String },
    /// Nothing around the layer has this value.
    NoValue { value: String },
    /// The layer takes no typing.
    NoInput,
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
    /// Frames that are open on top, from the bottom up.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<String>,
    /// Values on the screen and on what it is about, by the layer they belong to and their name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, BTreeMap<String, Scalar>>,
    /// Every step worked. The run stops at the first that does not.
    pub done: bool,
    pub trace: Vec<Trace>,
}

impl Session {
    /// Closes the top frame that a click outside closes. One that only its own buttons close
    /// stays, even above it.
    pub fn press_outside(&mut self, stage: &Stage) -> Step {
        let closes = |sheet: &Sheet| sheet.overlay.is_dismissed_outside();
        let mut open = self.sheets.iter().rev();
        // What darkens the rest takes the click.
        let top = open.find(|sheet| {
            !sheet.held && stage.view.has(&sheet.overlay.to) && (closes(sheet) || sheet.overlay.dim)
        });
        let Some(Sheet { overlay, .. }) = top.filter(|sheet| closes(sheet)).cloned() else {
            return Step::failed(Problem::NothingOpen);
        };
        self.rounds = 0;
        self.pressed = None;
        self.pointer = None;
        self.focus = None;
        self.sheets.retain(|sheet| sheet.overlay.to != overlay.to);
        Step {
            shifted: Some(Shift {
                transition: overlay.transition.known().copied().unwrap_or_default(),
                frame: overlay.to,
                reversed: true,
            }),
            ..Step::default()
        }
    }
}

/// Whether nothing can follow a step. A hover or press that is broken doesn't stop a click.
fn stops(step: &Step) -> bool {
    matches!(
        step.problem,
        Some(Problem::CannotShow { .. } | Problem::Restless)
    )
}

/// Someone who uses a prototype without a window.
pub(super) struct Hand<'a> {
    pub document: &'a Document,
    pub scene: &'a Scene,
    pub session: Session,
    pub view: Arc<View>,
}

impl<'a> Hand<'a> {
    /// Opens a prototype on a screen and waits for it to settle.
    pub fn new(document: &'a Document, scene: &'a Scene, start: &str) -> Result<Self, String> {
        let mut session = Session::new(start);
        // A run has no frames, so springs are always where they go.
        session.set_calm(true);
        let view = Arc::new(View::new(document, scene, session.shot())?);
        let mut hand = Self {
            document,
            scene,
            session,
            view,
        };
        hand.act(|session, stage| session.settle(stage));
        Ok(hand)
    }

    /// Does something and waits for the screen to settle. A screen that can't be laid out
    /// afterwards leaves everything as it was.
    pub fn act(&mut self, event: impl FnOnce(&mut Session, &Stage) -> Step) -> Step {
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
        let closes = matches!(self.view.ground(point), Ground::Outside(_));
        if self.view.clicked(point).is_none() && !closes {
            return Step::failed(Problem::NoInteraction);
        }
        let step = self.act(|session, stage| session.press(stage, point));
        if stops(&step) || closes {
            return step;
        }
        let pressed = self.session.pressed.as_ref();
        let click = pressed.and_then(|pressed| pressed.click.clone());
        let step = self.act(|session, stage| session.release(stage, point));
        // What the press shows can take the layer away from the pointer.
        let ran = step.layer == click || self.session.focus == click;
        if step.problem.is_none() && !ran {
            return Step::failed(Problem::NoInteraction);
        }
        step
    }

    fn drag(&mut self, point: Point, by: [f32; 2]) -> Step {
        let pressed = self.act(|session, stage| session.press(stage, point));
        if stops(&pressed) || !self.session.is_pressed() {
            return pressed;
        }
        let pulled = self.act(|session, stage| session.drag(stage, by));
        if pulled.problem.is_some() {
            self.act(|session, _| {
                session.cancel();
                Step::default()
            });
            return pulled;
        }
        let at = self.session.pointer.unwrap_or(point);
        self.act(|session, stage| session.release(stage, at))
    }

    fn wait(&mut self, ms: f32) -> Step {
        let mut left = ms;
        let mut all = Step::default();
        for _ in 0..MOST_DELAYS {
            let mut rest = 0.;
            let step = self.act(|session, stage| {
                let (step, ms) = session.pass(stage, left);
                rest = ms;
                step
            });
            all = all.and(step);
            if all.problem.is_some() || rest <= 0. && self.session.due().is_none_or(|due| due > 0.)
            {
                return all;
            }
            left = rest;
        }
        all.and(Step::failed(Problem::Restless))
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
            let point = match self.view.place_on(id, triggers) {
                Ok(point) => point,
                // What the last step hovers can be in the way.
                Err(_) if !self.session.hovered.is_empty() => {
                    self.act(|session, stage| session.point(stage, None));
                    self.view.place_on(id, triggers)?
                }
                Err(problem) => return Err(problem),
            };
            let wanted = self.view.met(point, triggers);
            let step = self.reach(point);
            if stops(&step) {
                return Ok((point, step));
            }
            let mut hovered = self.session.hovered.iter();
            let there = match &wanted {
                Some(layer) if triggers == [HOVER] => hovered.any(|own| own.layer == *layer),
                _ => self.view.met(point, triggers) == wanted,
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

    pub fn does(&mut self, input: &Input) -> Step {
        if self.session.is_pressed() && !matches!(input, Input::Release | Input::Wait(_)) {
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
            Input::MoveTo([x, y]) => self.reach(Point { x: *x, y: *y }),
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
            Input::Drag { layer, by } => match self.reach_layer(layer, &[DRAG]) {
                Ok((_, step)) if stops(&step) => step,
                Ok((point, _)) => self.drag(point, *by),
                Err(problem) => Step::failed(problem),
            },
            Input::Outside => self.act(Session::press_outside),
            Input::Key(key) => self.act(|session, stage| session.key(stage, key)),
            Input::Fill { layer, text } => {
                let layer = layer.clone();
                self.act(|session, stage| session.fill(stage, &layer, text))
            }
            Input::Scroll(id) => match self.view.place_on(id, &[]) {
                Err(Problem::Elsewhere) => Step::failed(Problem::Elsewhere),
                _ => self.act(|session, stage| session.reveal(stage, id)),
            },
            Input::ScrollBy { layer, by } => match self.view.bounds(layer) {
                Some(area) => {
                    let middle = Point {
                        x: area.x + area.width / 2.,
                        y: area.y + area.height / 2.,
                    };
                    self.act(|session, stage| session.scroll(stage, middle, *by))
                }
                None => Step::failed(Problem::Elsewhere),
            },
            Input::Resize([width, height]) => {
                let room = Room {
                    width: Some(width.clamp(1., WIDEST)),
                    height: height.clamp(1., WIDEST),
                };
                self.act(|session, _| {
                    session.resize(Some(room));
                    Step::default()
                })
            }
            Input::Wait(ms) => self.wait(ms.clamp(0., LONGEST_WAIT)),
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
    let mut hand = Hand::new(document, scene, start)?;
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
        open: hand
            .session
            .shot()
            .sheets
            .into_iter()
            .map(|sheet| sheet.overlay.to)
            .collect(),
        values: hand.session.values(document, &hand.view),
        done: trace.iter().all(|step| step.problem.is_none()),
        trace,
    })
}
