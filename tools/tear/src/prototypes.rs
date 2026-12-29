use ink_engine::Engine;
use ink_model::{Command, Kind, Point};
use ink_review::lint::{Report, prototype};
use ink_scene::{
    Scene,
    play::{Move, Problem, Session, Stage, View},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::*};

const MOST_SCREENS: usize = 6;
const COMPONENT: &str = "nav";
const INSTANCE: &str = "tab";

#[derive(Serialize, Deserialize)]
pub enum Action {
    Link { from: usize, to: usize },
    Unlink(usize),
    Contest { from: usize, to: usize },
    Delete(usize),
    Restore,
    Duplicate(Vec<usize>),
    LinkComponent(usize),
    LinkInstance(usize),
    MuteInstance,
    ResetInstance,
    Detach,
    Click,
    Back,
    Restart,
    Review,
}

#[derive(Clone)]
struct Screen {
    id: String,
    button: String,
    link: Option<String>,
    alive: bool,
}

#[derive(Clone, PartialEq)]
enum Own {
    Inherited,
    Set(Option<String>),
    Detached(Option<String>),
}

pub struct Prototypes {
    engine: Engine,
    screens: Vec<Screen>,
    component: Option<String>,
    instance: Own,
    /// The last deletion, while undoing it cannot conflict.
    deleted: Option<(u64, usize)>,
    session: Session,
    here: String,
    before: Vec<String>,
}

fn go(to: &str) -> Value {
    json!({"actions": [{"type": "go", "to": to}]})
}

fn click(id: &str, interaction: Value) -> Command {
    update(
        id,
        "design",
        json!({"interactions": {"click": interaction}}),
    )
}

impl Prototypes {
    fn alive(&self) -> impl Iterator<Item = (usize, &Screen)> {
        self.screens.iter().enumerate().filter(|(_, s)| s.alive)
    }

    fn exists(&self, id: &str) -> bool {
        self.alive().any(|(_, screen)| screen.id == id)
    }

    fn scene(&self) -> Scene {
        ink_scene::resolve(self.engine.document())
    }

    /// Where a layer leads once components are resolved.
    fn leads(&self, id: &str) -> Result<Option<String>, Failure> {
        let doc = self.engine.document();
        let drawn = doc.expanded().map_err(|e| Failure::assert("expand", e))?;
        let links = drawn.nodes[id].links();
        Ok(links.into_iter().next().map(|(_, target)| target))
    }

    fn review(&self) -> Result<(), Failure> {
        let next = match &self.instance {
            Own::Inherited => &self.component,
            Own::Set(link) | Own::Detached(link) => link,
        };
        // Every screen in this model has at most one path forward. Two paths in the same
        // flow eventually meet, even when they end in a cycle.
        let path = |first: &str| {
            let mut here = first.to_owned();
            let mut seen = BTreeSet::new();
            while self.exists(&here) && seen.insert(here.clone()) {
                let screen = self
                    .screens
                    .iter()
                    .find(|screen| screen.id == here)
                    .unwrap();
                let Some(to) = &screen.link else { break };
                here.clone_from(to);
            }
            seen
        };
        let reached = next.as_deref().map(path).unwrap_or_default();
        let expected: BTreeSet<_> = self
            .alive()
            .filter_map(|(_, screen)| {
                let id = &screen.id;
                (!reached.contains(id) && !path(id).is_disjoint(&reached)).then(|| id.clone())
            })
            .collect();
        let mut report = Report::default();
        prototype::check(self.engine.document(), &[INSTANCE.into()], &mut report);
        let found: BTreeSet<_> = report
            .findings
            .into_iter()
            .filter(|finding| finding.rule == "prototype.unreachable")
            .map(|finding| finding.id)
            .collect();
        expect_eq!("unreachable-screens", found, expected);
        Ok(())
    }
}

impl Scenario for Prototypes {
    const ID: &'static str = "ink-prototypes";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        let mut commands = vec![];
        let screens: Vec<_> = ["cart", "receipt", "help"]
            .into_iter()
            .map(|id| Screen {
                id: id.into(),
                button: format!("{id}-button"),
                link: None,
                alive: true,
            })
            .collect();
        for screen in &screens {
            commands.push(create(&screen.id, Kind::Frame, None));
            commands.push(create(&screen.button, Kind::Rectangle, Some(&screen.id)));
        }
        commands.extend([
            create(COMPONENT, Kind::Frame, None),
            Command::MakeComponent {
                id: COMPONENT.into(),
            },
            Command::Instantiate {
                master: COMPONENT.into(),
                id: INSTANCE.into(),
                parent: None,
                x: 0.,
                y: 0.,
            },
        ]);
        Ok(Self {
            engine: start(commands)?,
            here: screens[0].id.clone(),
            session: Session::new(&screens[0].id),
            screens,
            component: None,
            instance: Own::Inherited,
            deleted: None,
            before: vec![],
        })
    }

    fn choices(&self) -> Vec<Action> {
        let alive: Vec<usize> = self.alive().map(|(index, _)| index).collect();
        let mut choices = vec![Action::Back, Action::Restart, Action::Review];
        for &from in &alive {
            for &to in &alive {
                // Setting the same link again is not an edit.
                if self.screens[from].link.as_ref() != Some(&self.screens[to].id) {
                    choices.push(Action::Link { from, to });
                    choices.push(Action::Contest { from, to });
                }
            }
            if self.screens[from].link.is_some() {
                choices.push(Action::Unlink(from));
            }
            if alive.len() > 1 {
                choices.push(Action::Delete(from));
            }
            if alive.len() < MOST_SCREENS {
                choices.push(Action::Duplicate(vec![from]));
            }
            if alive.len() + 1 < MOST_SCREENS {
                let others = alive.iter().filter(|to| **to != from);
                choices.extend(others.map(|&to| Action::Duplicate(vec![from, to])));
            }
        }
        if self.deleted.is_some() {
            choices.push(Action::Restore);
        }
        let detached = matches!(self.instance, Own::Detached(_));
        for &to in &alive {
            let id = Some(self.screens[to].id.clone());
            if self.component != id {
                choices.push(Action::LinkComponent(to));
            }
            if !detached && self.instance != Own::Set(id) {
                choices.push(Action::LinkInstance(to));
            }
        }
        if !detached {
            choices.push(Action::Detach);
            if self.component.is_some() && self.instance != Own::Set(None) {
                choices.push(Action::MuteInstance);
            }
            if self.instance != Own::Inherited {
                choices.push(Action::ResetInstance);
            }
        }
        // Edits have far more variations, so playing needs more weight to be reached in a run.
        for _ in 0..alive.len() * 3 {
            if self.exists(&self.here) {
                choices.push(Action::Click);
            }
            if !self.before.is_empty() {
                choices.push(Action::Back);
            }
        }
        choices
    }

    fn apply(&mut self, action: Action, step: usize) -> Result<&'static str, Failure> {
        let revision = self.engine.document().revision;
        let (commands, label) = match action {
            Action::Review => {
                self.review()?;
                return Ok("review prototype");
            }
            Action::Link { from, to } => {
                let target = self.screens[to].id.clone();
                let command = click(&self.screens[from].button, go(&target));
                self.screens[from].link = Some(target);
                (vec![command], "link")
            }
            Action::Unlink(from) => {
                self.screens[from].link = None;
                let command = click(&self.screens[from].button, Value::Null);
                (vec![command], "unlink")
            }
            Action::Contest { from, to } => {
                let target = self.screens[to].id.clone();
                let button = self.screens[from].button.clone();
                self.screens[from].link = Some(target.clone());
                let first = batch("agent", step, revision, vec![click(&button, go(&target))]);
                commit(&mut self.engine, first)?;
                let back = json!({"actions": [{"type": "back"}]});
                let stale = batch("other", step, revision, vec![click(&button, back)]);
                reject(&mut self.engine, stale, true)?;
                // Another part of the same layer is not in the way.
                let moved = vec![update(&button, "rotation", step as f32 + 1.)];
                let apart = batch("third", step, revision, moved);
                commit(&mut self.engine, apart)?;
                self.deleted = None;
                return Ok("contested link");
            }
            Action::Delete(index) => {
                let id = self.screens[index].id.clone();
                let commands = vec![Command::Delete { id }];
                let change = commit(&mut self.engine, batch("agent", step, revision, commands))?;
                self.screens[index].alive = false;
                self.deleted = Some((change.revision, index));
                return Ok("delete");
            }
            Action::Restore => {
                let (revision, index) = self.deleted.take().expect("offered with a deletion");
                self.engine
                    .undo("agent", &format!("undo-{step}"), Some(revision), false)
                    .map_err(|e| Failure::assert("undo-delete", e.to_string()))?;
                self.screens[index].alive = true;
                return Ok("restore");
            }
            Action::Duplicate(sources) => {
                let copy = |index: usize| format!("{}-{step}", self.screens[index].id);
                let commands = sources
                    .iter()
                    .map(|&index| Command::Duplicate {
                        id: self.screens[index].id.clone(),
                        new_id: copy(index),
                        offset: Point::default(),
                    })
                    .collect();
                // A link into the copied set follows the copies, and any other stays.
                let links: Vec<Option<String>> = sources
                    .iter()
                    .map(|&index| {
                        let link = self.screens[index].link.clone()?;
                        let inside = sources.iter().find(|&&at| self.screens[at].id == link);
                        Some(inside.map_or(link, |&at| copy(at)))
                    })
                    .collect();
                let ids: Vec<String> = sources.iter().map(|&index| copy(index)).collect();
                commit(&mut self.engine, batch("agent", step, revision, commands))?;
                for (id, link) in ids.into_iter().zip(links) {
                    let button = self.engine.document().nodes[&id].children[0].clone();
                    self.screens.push(Screen {
                        id,
                        button,
                        link,
                        alive: true,
                    });
                }
                return Ok(if sources.len() > 1 {
                    "duplicate two"
                } else {
                    "duplicate one"
                });
            }
            Action::LinkComponent(to) => {
                let target = self.screens[to].id.clone();
                let command = click(COMPONENT, go(&target));
                self.component = Some(target);
                (vec![command], "component link")
            }
            Action::LinkInstance(to) => {
                let target = self.screens[to].id.clone();
                let command = click(INSTANCE, go(&target));
                self.instance = Own::Set(Some(target));
                (vec![command], "instance link")
            }
            Action::MuteInstance => {
                self.instance = Own::Set(None);
                (vec![click(INSTANCE, Value::Null)], "muted instance")
            }
            Action::ResetInstance => {
                self.instance = Own::Inherited;
                let command = Command::Reset {
                    id: INSTANCE.into(),
                    target: Some(COMPONENT.into()),
                };
                (vec![command], "reset instance")
            }
            Action::Detach => {
                let link = match &self.instance {
                    Own::Inherited => self.component.clone(),
                    Own::Set(link) | Own::Detached(link) => link.clone(),
                };
                self.instance = Own::Detached(link);
                let command = Command::Detach {
                    id: INSTANCE.into(),
                };
                (vec![command], "detach")
            }
            Action::Click => {
                let scene = self.scene();
                let document = self.engine.document();
                let view = View::new(document, &scene, self.session.shot())
                    .map_err(|e| Failure::assert("lift", e))?
                    .into();
                let stage = Stage {
                    document,
                    scene: &scene,
                    view: &view,
                };
                let point = Point { x: 50., y: 50. };
                self.session.press(&stage, point);
                let step = self.session.release(&stage, point);
                let screen = self.screens.iter().find(|screen| screen.id == self.here);
                let link = screen.and_then(|screen| screen.link.clone());
                let Some(link) = link else {
                    expect_eq!("idle-click", step.problem, Some(Problem::NoInteraction));
                    return Ok("idle click");
                };
                if !self.exists(&link) {
                    expect_eq!(
                        "broken-click",
                        step.problem,
                        Some(Problem::MissingScreen { to: link })
                    );
                    return Ok("broken click");
                }
                expect_eq!("click-note", step.problem, None::<Problem>);
                if link == self.here {
                    expect_eq!("self-link", step.moved, None::<Move>);
                    return Ok("link to itself");
                }
                self.before.push(std::mem::replace(&mut self.here, link));
                return Ok("click");
            }
            Action::Back => {
                let scene = self.scene();
                let step = self.session.back(&scene);
                while let Some(screen) = self.before.pop() {
                    if self.exists(&screen) && screen != self.here {
                        self.here = screen;
                        expect_eq!("back-note", step.problem, None::<Problem>);
                        return Ok("back");
                    }
                }
                expect_eq!("first-note", step.problem, Some(Problem::NothingBefore));
                return Ok("nothing before");
            }
            Action::Restart => {
                self.session.restart();
                self.here = "cart".into();
                self.before.clear();
                return Ok("restart");
            }
        };
        commit(&mut self.engine, batch("agent", step, revision, commands))?;
        Ok(label)
    }

    fn observe(&self) -> Value {
        let doc = self.engine.document();
        let links = |id: &String| doc.nodes.get(id).map(ink_model::Node::links);
        json!({"revision": doc.revision, "here": self.session.screen(),
            "links": self.screens.iter().map(|s| (&s.id, links(&s.button))).collect::<Vec<_>>()})
    }

    fn check(&self) -> Result<(), Failure> {
        let doc = self.engine.document();
        let mut broken = 0;
        for (_, screen) in self.alive() {
            expect_eq!("screen-link", self.leads(&screen.button)?, screen.link);
            broken += usize::from(screen.link.as_ref().is_some_and(|to| !self.exists(to)));
        }
        expect_eq!("component-link", self.leads(COMPONENT)?, self.component);
        let (own, stored) = match &self.instance {
            Own::Inherited => (self.component.clone(), None),
            Own::Set(link) | Own::Detached(link) => (link.clone(), link.clone()),
        };
        expect_eq!("instance-link", self.leads(INSTANCE)?, own);
        for link in [&self.component, &stored].into_iter().flatten() {
            broken += usize::from(!self.exists(link));
        }
        expect_eq!("broken-links", doc.broken_prototype_links().len(), broken);
        expect_eq!("current-screen", self.session.screen(), self.here.as_str());
        let history: Vec<&str> = self.session.history().collect();
        expect_eq!("history", history, self.before);
        Ok(())
    }
}
