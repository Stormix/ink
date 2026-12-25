use std::collections::BTreeMap;

use ink_engine::Engine;
use ink_model::{Command, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::*};

#[derive(Serialize, Deserialize)]
pub enum Action {
    Create(String),
    DuplicatePair(String),
    Move { id: String, to: String },
    Front(String),
    Delete(String),
    Cycle { parent: String, child: String },
    Undo,
    Redo,
}

// The empty key holds the document roots. Each other key is a frame, including empty ones.
type Tree = BTreeMap<String, Vec<String>>;

pub struct Layers {
    engine: Engine,
    tree: Tree,
    undo: Vec<(u64, Tree)>,
    redo: Vec<(u64, Tree)>,
}

fn parent(tree: &Tree, id: &str) -> String {
    tree.iter()
        .find(|(_, children)| children.iter().any(|c| c == id))
        .unwrap()
        .0
        .clone()
}

fn ancestors(tree: &Tree, id: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = id.to_owned();
    while !current.is_empty() {
        current = parent(tree, &current);
        result.push(current.clone());
    }
    result
}

fn observed(engine: &Engine) -> Tree {
    let doc = engine.document();
    let mut tree = Tree::from([(String::new(), doc.roots.clone())]);
    tree.extend(
        doc.nodes
            .iter()
            .map(|(id, node)| (id.clone(), node.children.clone())),
    );
    tree
}

impl Scenario for Layers {
    const ID: &'static str = "ink-layers";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        let engine = start(vec![
            create("panel", Kind::Frame, None),
            create("card", Kind::Frame, Some("panel")),
            create("footer", Kind::Frame, None),
        ])?;
        let tree = BTreeMap::from([
            (String::new(), vec!["panel".into(), "footer".into()]),
            ("panel".into(), vec!["card".into()]),
            ("card".into(), vec![]),
            ("footer".into(), vec![]),
        ]);
        Ok(Self {
            engine,
            tree,
            undo: vec![],
            redo: vec![],
        })
    }

    fn choices(&self) -> Vec<Action> {
        let mut choices = Vec::new();
        for (to, children) in &self.tree {
            if self.tree.len() <= 7 {
                choices.push(Action::Create(to.clone()));
                if !to.is_empty() && children.is_empty() && self.tree[""].contains(to) {
                    choices.push(Action::DuplicatePair(to.clone()));
                }
            }
            for child in children.iter().skip(1) {
                choices.push(Action::Front(child.clone()));
            }
            if !to.is_empty() {
                choices.push(Action::Delete(to.clone()));
            }
            let chain = ancestors(&self.tree, to);
            for id in self.tree.keys().filter(|id| !id.is_empty() && *id != to) {
                if chain.contains(id) {
                    choices.push(Action::Cycle {
                        parent: id.clone(),
                        child: to.clone(),
                    });
                } else if !children.contains(id) {
                    choices.push(Action::Move {
                        id: id.clone(),
                        to: to.clone(),
                    });
                }
            }
        }
        if !self.undo.is_empty() {
            choices.push(Action::Undo);
        }
        if !self.redo.is_empty() {
            choices.push(Action::Redo);
        }
        choices
    }

    fn apply(&mut self, action: Action, step: usize) -> Result<&'static str, Failure> {
        let base = self.engine.document().revision;
        let before = self.tree.clone();
        let (command, label) = match action {
            Action::DuplicatePair(id) => {
                let mut commands = Vec::new();
                for i in 1..=2 {
                    let copy = format!("version-{step}-{i}");
                    let roots = self.tree.get_mut("").unwrap();
                    let at = roots.iter().position(|root| root == &id).unwrap() + 1;
                    roots.insert(at, copy.clone());
                    self.tree.insert(copy.clone(), vec![]);
                    commands.push(Command::Duplicate {
                        id: id.clone(),
                        new_id: copy,
                        offset: ink_model::Point {
                            x: 140. * i as f32,
                            y: 0.,
                        },
                    });
                }
                let change = commit(&mut self.engine, batch("editor", step, base, commands))?;
                self.undo.push((change.revision, before));
                self.redo.clear();
                return Ok("duplicate pair");
            }
            Action::Create(to) => {
                let id = format!("layer-{step}");
                self.tree.get_mut(&to).unwrap().push(id.clone());
                self.tree.insert(id.clone(), vec![]);
                (
                    create(&id, Kind::Frame, (!to.is_empty()).then_some(to.as_str())),
                    "create",
                )
            }
            Action::Move { id, to } => {
                let from = parent(&self.tree, &id);
                self.tree
                    .get_mut(&from)
                    .unwrap()
                    .retain(|child| child != &id);
                self.tree.get_mut(&to).unwrap().push(id.clone());
                (
                    Command::Reparent {
                        id,
                        parent: (!to.is_empty()).then_some(to),
                        index: None,
                    },
                    "reparent",
                )
            }
            Action::Front(id) => {
                let from = parent(&self.tree, &id);
                let children = self.tree.get_mut(&from).unwrap();
                children.retain(|child| child != &id);
                children.insert(0, id.clone());
                (Command::Reorder { id, index: 0 }, "reorder")
            }
            Action::Delete(id) => {
                let from = parent(&self.tree, &id);
                self.tree
                    .get_mut(&from)
                    .unwrap()
                    .retain(|child| child != &id);
                let mut pending = vec![id.clone()];
                let subtree = !self.tree[&id].is_empty();
                while let Some(layer) = pending.pop() {
                    pending.extend(self.tree.remove(&layer).unwrap());
                }
                (
                    Command::Delete { id },
                    if subtree {
                        "delete subtree"
                    } else {
                        "delete leaf"
                    },
                )
            }
            Action::Cycle { parent, child } => {
                let commands = vec![
                    update(&parent, "name", "must roll back"),
                    Command::Reparent {
                        id: parent,
                        parent: Some(child),
                        index: None,
                    },
                ];
                reject(
                    &mut self.engine,
                    batch("editor", step, base, commands),
                    false,
                )?;
                return Ok("cycle rejected");
            }
            Action::Undo | Action::Redo => {
                let undo = matches!(action, Action::Undo);
                let (from, to) = if undo {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                let (target, tree) = from.pop().unwrap();
                let id = format!("history-{step}");
                let change = if undo {
                    self.engine.undo("editor", &id, Some(target), false)
                } else {
                    self.engine.redo("editor", &id, Some(target), false)
                }
                .map_err(|e| Failure::assert("tree-history", e.to_string()))?;
                expect_eq!("history-revision", change.revision, base + 1);
                expect_eq!(
                    "tree-revision",
                    self.engine.document().revision,
                    change.revision
                );
                self.tree = tree;
                to.push((target, before));
                return Ok(if undo { "undo" } else { "redo" });
            }
        };
        let change = commit(&mut self.engine, batch("editor", step, base, vec![command]))?;
        self.undo.push((change.revision, before));
        self.redo.clear();
        Ok(label)
    }

    fn observe(&self) -> Value {
        json!({"revision": self.engine.document().revision, "children": observed(&self.engine)})
    }

    fn check(&self) -> Result<(), Failure> {
        self.engine
            .document()
            .validate()
            .map_err(|e| Failure::assert("invalid-tree", e))?;
        expect_eq!("tree-order", observed(&self.engine), self.tree);
        Ok(())
    }
}
