//! What can happen on a screen: where it leads and which components its instances can show.

use crate::play::tied;
use ink_model::{Action, Document, HELD, IN, Look, Looks, Node, Open};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Ways to lay out one screen before a design counts as too much for a file.
pub const MOST_LOOKS: usize = 4_000;

#[derive(Default)]
pub struct Found {
    /// What an instance can show, by its expanded path.
    pub turns: BTreeMap<String, Turns>,
    pub leads: Vec<Lead>,
}

#[derive(Clone, Default)]
pub struct Turns {
    /// Components that stay, with the one it starts with.
    pub lasting: BTreeSet<String>,
    /// Components that show for a moment, after the one that rests there meanwhile.
    pub held: BTreeSet<(String, String)>,
}

impl Turns {
    /// Every component, with how the instance is laid out to draw it. One that only shows for a
    /// moment is drawn over what rests there, so its layers keep their paths and what they do. That
    /// takes a single one that rests.
    pub fn looks(&self) -> BTreeMap<&str, Look> {
        let mut looks: BTreeMap<&str, Look> = BTreeMap::new();
        for (rest, to) in &self.held {
            let over = Look {
                lasting: Some(rest.clone()),
                held: Some(to.clone()),
            };
            let known = looks.entry(to).or_insert_with(|| over.clone());
            if *known != over {
                *known = look(to);
            }
        }
        looks.extend(self.lasting.iter().map(|id| (id.as_str(), look(id))));
        looks
    }
}

/// An instance that shows another component.
struct Turn {
    instance: String,
    to: String,
    /// What rests there, when it only shows for a moment.
    over: Option<String>,
}

/// A link to another frame.
#[derive(PartialEq)]
pub struct Lead {
    pub to: String,
    /// The name of the layer it is on.
    pub from: String,
    pub on_top: bool,
}

impl Found {
    /// Follows every change from how a screen is drawn.
    pub fn on(document: &Document, screen: &str) -> Result<Self, String> {
        let mut found = Self::default();
        let mut waiting = vec![Looks::new()];
        let mut count = 0;
        while let Some(looks) = waiting.pop() {
            count += 1;
            if count > MOST_LOOKS {
                return Err(too_many(document, screen));
            }
            let staged = document.staged(screen, &looks)?;
            let parents = parents(&staged.nodes);
            let around = |id: &str| -> Vec<String> {
                let id = Some(id);
                let chain = std::iter::successors(id, |id| parents.get(id).copied());
                chain.map(str::to_owned).collect()
            };
            let look_of = |id: &str| staged.instances.get(id);
            let mut next: Vec<Turn> = vec![];
            let is_gone = |id: &str| {
                let around = around(id).into_iter().filter(|id| id != screen);
                let mut nodes = around.filter_map(|id| staged.nodes.get(&id));
                nodes.any(|node| !can_show(node))
            };
            for (id, node) in &staged.nodes {
                let design = &node.design;
                let does = !design.interactions.is_empty() || design.prototype.contains_key("tie");
                if !does || is_gone(id) {
                    continue;
                }
                let lasting = look_of(id).and_then(|look| look.lasting.as_deref());
                if let (Some(tie), Some(now)) = (node.design.tie(), lasting) {
                    let to = [true, false].map(|on| tied(document, now, &tie, on));
                    next.extend(to.into_iter().flatten().map(|to| Turn {
                        instance: id.clone(),
                        to: to.to_owned(),
                        over: None,
                    }));
                }
                for (trigger, entry) in &node.design.interactions {
                    let Some(entry) = entry.known() else { continue };
                    let is_held = HELD.contains(&trigger.as_str());
                    each(&entry.actions, &mut |action| {
                        if let Action::Change { to, .. } = action {
                            let can = |id: &String| {
                                let own = look_of(id).into_iter();
                                let mut own = own.flat_map(|look| [&look.held, &look.lasting]);
                                own.any(|own| {
                                    own.as_ref().is_some_and(|own| document.can_change(own, to))
                                })
                            };
                            let mut around = around(id).into_iter();
                            let Some(instance) =
                                around.find(can).filter(|_| document.is_component(to))
                            else {
                                return;
                            };
                            let rest = look_of(&instance).and_then(|look| look.lasting.clone());
                            next.push(Turn {
                                instance,
                                to: to.clone(),
                                over: rest.filter(|_| is_held),
                            });
                        } else if let Some(to) = action.to() {
                            let lead = Lead {
                                to: to.into(),
                                from: name(node).into(),
                                on_top: !matches!(action, Action::Go { .. }),
                            };
                            if !found.leads.contains(&lead) {
                                found.leads.push(lead);
                            }
                        }
                    });
                }
            }
            for turn in next {
                let Some(own) = look_of(&turn.instance).and_then(|look| look.lasting.clone())
                else {
                    continue;
                };
                let instance = turn.instance.as_str();
                let known = found.turns.entry(instance.into()).or_default();
                known.lasting.insert(own);
                let is_new = match &turn.over {
                    Some(rest) => known.held.insert((rest.clone(), turn.to.clone())),
                    None => known.lasting.insert(turn.to.clone()),
                };
                let around = around(instance);
                let mut outer = around.iter().skip(1);
                let shown = |id: &String| look_of(id).and_then(Look::shown);
                if !is_new || outer.any(|id| shown(id) == Some(&turn.to)) {
                    continue;
                }
                let mut looks = looks.clone();
                looks.retain(|id, _| around.contains(id));
                if turn.over.is_some() {
                    let held = Look {
                        lasting: turn.over,
                        held: Some(turn.to.clone()),
                    };
                    let mut looks = looks.clone();
                    looks.insert(turn.instance.clone(), held);
                    waiting.push(looks);
                }
                looks.insert(turn.instance, look(&turn.to));
                waiting.push(looks);
            }
        }
        Ok(found)
    }
}

/// Whether a layer shows, or values or a state can bring it.
fn can_show(node: &Node) -> bool {
    let mut settings = node.design.prototype.iter();
    node.visible
        || node.design.shows_when().is_some()
        || settings.any(|(name, patch)| name.starts_with(IN) && patch["visible"] == true)
}

pub fn look(component: &str) -> Look {
    Look {
        lasting: Some(component.into()),
        held: None,
    }
}

pub fn too_many(document: &Document, screen: &str) -> String {
    let screen = document.nodes.get(screen).map_or(screen, name);
    format!("{screen} has too many variants and states inside each other for one file")
}

pub fn name(node: &Node) -> &str {
    let name = node.name.trim();
    if name.is_empty() { &node.id } else { name }
}

/// The layer that each layer is in.
pub fn parents(nodes: &BTreeMap<String, Node>) -> HashMap<&str, &str> {
    let mut parents = HashMap::new();
    for (id, node) in nodes {
        for child in &node.children {
            parents.insert(child.as_str(), id.as_str());
        }
    }
    parents
}

/// Every action this version knows, also in conditions.
pub fn each<'a>(actions: &'a [Open<Action>], visit: &mut impl FnMut(&'a Action)) {
    for action in actions.iter().filter_map(Open::known) {
        match action {
            Action::When(when) => {
                each(&when.then, visit);
                each(&when.otherwise, visit);
            }
            action => visit(action),
        }
    }
}
