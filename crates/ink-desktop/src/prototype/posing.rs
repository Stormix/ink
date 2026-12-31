//! Editing an owner and the layers in it as they look in one of its states. The canvas shows them
//! that way, and edits are stored with the state instead of on the layers.

use std::{collections::HashSet, sync::Arc};

use crate::widgets::Button;
use ink_model::{Command, Document, IN, Node, Patch, Point, SECTIONS, STATE_FIELDS, merge_patch};
use rune::{El, row, text};
use serde_json::{Value, json};

use crate::{
    chrome::panel_top,
    settings::{t, tf},
    state::{Ink, Shown, patch},
    theme::kit,
    widgets::surface,
};

/// The state that is being edited, in the tab that shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posing {
    pub owner: String,
    pub state: String,
    pub tab: u64,
}

pub fn current(s: &Ink) -> Option<&Posing> {
    let posing = s.ext.prototype.posing.as_ref();
    posing.filter(|posing| posing.tab == s.tab_id)
}

/// Shows an owner in one of its states and edits that from now on.
pub fn begin(s: &mut Ink, owner: &str, state: &str) {
    if current(s).is_some_and(|now| now.owner == owner && now.state == state) || !s.finish_drafts()
    {
        return;
    }
    if !declares(s.committed(), owner, state) {
        return;
    }
    crate::canvas::cancel(s);
    s.ext.prototype.posing = Some(Posing {
        owner: owner.into(),
        state: state.into(),
        tab: s.tab_id,
    });
    s.reload();
}

/// Returns to how the layers look at rest.
pub fn end(s: &mut Ink) {
    if current(s).is_none() || !s.finish_drafts() {
        return;
    }
    crate::canvas::cancel(s);
    leave(s);
}

/// Returns to rest without finishing anything, for a tab that is about to go.
pub fn leave(s: &mut Ink) {
    if current(s).is_some() {
        s.ext.prototype.posing = None;
        s.reload();
    }
}

/// Forgets a state that is no longer on screen. False when none was being edited.
pub fn forget(s: &mut Ink) -> bool {
    current(s).is_some() && s.ext.prototype.posing.take().is_some()
}

/// Escape ends it once there is nothing inside the owner to step out of.
pub fn escape(s: &mut Ink) -> bool {
    let Some(posing) = current(s) else {
        return false;
    };
    let at_owner = match s.selection.as_slice() {
        [] => true,
        [id] => *id == posing.owner,
        _ => false,
    };
    if at_owner {
        end(s);
    }
    at_owner
}

fn declares(shown: &Shown, owner: &str, state: &str) -> bool {
    let node = shown.node(owner);
    node.is_some_and(|node| node.design.states().contains_key(state))
}

/// The page in the state. Nothing when no state is edited, or when the page lacks it.
pub fn posed(s: &Ink, page: &Shown) -> Option<Shown> {
    let posing = current(s)?;
    declares(page, &posing.owner, &posing.state).then(|| layout(s, page.document.clone()))
}

/// Lays a page out for the canvas, in the state that is being edited.
pub fn layout(s: &Ink, document: Arc<Document>) -> Shown {
    let scene = match current(s) {
        Some(posing) => ink_scene::resolve_posed(&document, &posing.owner, &posing.state),
        None => ink_scene::resolve_for_editor(&document),
    };
    Shown::new(document, Arc::new(scene))
}

// Edits

/// The owner and the layers in it that the state is about.
fn covered(s: &Ink, posing: &Posing) -> HashSet<String> {
    let nodes = &s.committed().expanded.nodes;
    let mut inside = HashSet::new();
    let mut stack = vec![&posing.owner];
    while let Some(id) = stack.pop() {
        let Some(node) = nodes.get(id) else {
            continue;
        };
        if *id != posing.owner && node.design.states().contains_key(&posing.state) {
            continue;
        }
        inside.insert(id.clone());
        stack.extend(&node.children);
    }
    inside
}

/// Whether edits to a layer go to the state.
pub fn covers(s: &Ink, id: &str) -> bool {
    let Some(posing) = current(s) else {
        return false;
    };
    let shown = s.committed();
    // The nearest layer outwards that has the state decides.
    let mut around = shown.ancestry(id);
    around.find(|id| *id == posing.owner || declares(shown, id, &posing.state))
        == Some(posing.owner.as_str())
}

/// Whether the state sets a property of a layer, which hides what the layer has itself.
pub fn sets(s: &Ink, node: &Node, field: &str) -> bool {
    let changes = current(s).and_then(|posing| node.design.changes_in(&posing.state));
    changes.is_some_and(|changes| changes.contains_key(field)) && covers(s, &node.id)
}

/// Commands that scale layers from the size they have in the state.
pub fn scaled(s: &Ink, layers: &[(String, Point)], by: f32) -> Vec<Command> {
    let Some(posing) = current(s).filter(|_| !layers.is_empty()) else {
        return vec![];
    };
    let inside = covered(s, posing);
    // Every layer of the expanded page stands for itself, with the look of the state.
    let commands = s.committed().expanded.scale(layers, by);
    let mut commands = commands.unwrap_or_default();
    commands.retain_mut(|command| {
        let id = match command {
            Command::Update { id, .. } => id.clone(),
            Command::Override { id, target, .. } => format!("{id}/{target}"),
            _ => return false,
        };
        if let Command::Update { patch, .. } | Command::Override { patch, .. } = command {
            patch.retain(|key, _| is_look(key));
        }
        inside.contains(&id)
    });
    commands
}

fn is_look(field: &str) -> bool {
    STATE_FIELDS.contains(&field)
}

/// Turns edits to how layers look into edits of the state on screen. Everything else is the same
/// in every state and stays as it is.
pub fn divert(s: &Ink, commands: Vec<Command>) -> Vec<Command> {
    let Some(posing) = current(s) else {
        return commands;
    };
    if is_wider(s, posing, &commands) {
        return from_rest(s, posing, commands);
    }
    let mut diversion = Diversion {
        s,
        state: &posing.state,
        owner: &posing.owner,
        inside: covered(s, posing),
        placed: HashSet::new(),
        layers: vec![],
        out: vec![],
    };
    for command in commands {
        diversion.take(command);
    }
    diversion.finish()
}

/// Edits to the design system, and to the size of something around the owner with all that is in
/// it. They change layers in the owner only to keep them in step.
fn is_wider(s: &Ink, posing: &Posing, commands: &[Command]) -> bool {
    let around: Vec<&str> = s.committed().ancestry(&posing.owner).skip(1).collect();
    commands.iter().any(|command| match command {
        Command::DocumentScope => true,
        Command::SetDocument { patch } => patch.contains_key("design"),
        Command::Update { id, patch } => {
            around.contains(&id.as_str())
                && (patch.contains_key("width") || patch.contains_key("height"))
        }
        _ => false,
    })
}

/// Stretching a group works out new places from what the state shows. This makes them places of the
/// layers at rest, whose states move along. Other wide edits start from rest already.
fn from_rest(s: &Ink, posing: &Posing, mut commands: Vec<Command>) -> Vec<Command> {
    let entry = format!("{IN}{}", posing.state);
    let says = |patch: &Patch| {
        let settings = patch
            .get("design")
            .and_then(|design| design.get("prototype"));
        settings.is_some_and(|settings| settings.get(&entry).is_some())
    };
    let is_ready = commands.iter().any(|command| match command {
        Command::DocumentScope | Command::SetDocument { .. } => true,
        Command::Update { patch, .. } | Command::Override { patch, .. } => says(patch),
        _ => false,
    });
    if is_ready {
        return commands;
    }
    for command in &mut commands {
        let (id, patch) = match command {
            Command::Update { id, patch } => (id.clone(), patch),
            Command::Override { id, target, patch } => (format!("{id}/{target}"), patch),
            _ => continue,
        };
        let rest = s.resting_node(&id);
        let Some((rest, posed)) = rest.zip(s.committed().node(&id)) else {
            continue;
        };
        shift(
            patch,
            Point {
                x: rest.x - posed.x,
                y: rest.y - posed.y,
            },
        );
    }
    commands
}

fn number(patch: &Patch, key: &str) -> Option<f32> {
    patch.get(key)?.as_f64().map(|value| value as f32)
}

/// Moves the place that a patch names, if it names one.
fn shift(patch: &mut Patch, by: Point) {
    for (key, by) in [("x", by.x), ("y", by.y)] {
        if let Some(was) = number(patch, key).filter(|_| by != 0.) {
            patch.insert(key.into(), json!(was + by));
        }
    }
}

/// What a layer changes in the state, without and with the edits so far. Both follow the layer when
/// it moves, as they do in the document.
struct Layer {
    id: String,
    rest: Node,
    before: Patch,
    now: Patch,
}

enum Step {
    Pass(Command),
    /// Where the changes of a layer go, by its place in `layers`.
    Change(usize),
}

struct Diversion<'a> {
    s: &'a Ink,
    state: &'a str,
    owner: &'a str,
    inside: HashSet<String>,
    /// Layers that these commands give another place, which holds for every state.
    placed: HashSet<String>,
    layers: Vec<Layer>,
    out: Vec<Step>,
}

impl Diversion<'_> {
    fn take(&mut self, command: Command) {
        match command {
            Command::Update { id, patch } => {
                let rest = self.edit(&id, patch);
                let layer = id.clone();
                self.pass(rest, &layer, |patch| Command::Update { id, patch });
            }
            Command::Override { id, target, patch } => {
                let node = self.s.committed().document.nodes.get(&id);
                let is_root = node.is_some_and(|node| node.master.as_ref() == Some(&target));
                let layer = if is_root {
                    id.clone()
                } else {
                    format!("{id}/{target}")
                };
                let rest = self.edit(&layer, patch);
                self.pass(rest, &layer, |patch| Command::Override {
                    id,
                    target,
                    patch,
                });
            }
            command => {
                self.follow(&command);
                self.out.push(Step::Pass(command));
            }
        }
    }

    /// Passes on what is not about the state. What is comes after it, since moving a layer moves
    /// its states.
    fn pass(&mut self, patch: Patch, layer: &str, command: impl FnOnce(Patch) -> Command) {
        if !patch.is_empty() {
            self.out.push(Step::Pass(command(patch)));
        }
        if let Some(at) = self.layers.iter().position(|known| known.id == layer) {
            let is_same = |step: &Step| matches!(step, Step::Change(other) if *other == at);
            self.out.retain(|step| !is_same(step));
            self.out.push(Step::Change(at));
        }
    }

    /// Keeps track of what is in the owner while layers are made and moved.
    fn follow(&mut self, command: &Command) {
        let is_inside = |parent: &Option<String>| {
            let parent = parent.as_ref();
            parent.is_some_and(|parent| self.inside.contains(parent))
        };
        match command {
            Command::Create { node, parent, .. } if is_inside(parent) => {
                self.inside.insert(node.id.clone());
            }
            Command::Reparent { id, parent, .. } if self.inside.contains(id) => {
                if id == self.owner || is_inside(parent) {
                    self.placed.insert(id.clone());
                } else {
                    self.inside.remove(id);
                }
            }
            _ => {}
        }
    }

    /// The entry for a layer, or nothing when these commands made it.
    fn layer(&mut self, id: &str) -> Option<usize> {
        if let Some(at) = self.layers.iter().position(|layer| layer.id == id) {
            return Some(at);
        }
        let rest = self.s.resting_node(id)?.clone();
        let before = rest.design.changes_in(self.state).unwrap_or_default();
        self.layers.push(Layer {
            id: id.into(),
            rest,
            now: before.clone(),
            before,
        });
        Some(self.layers.len() - 1)
    }

    /// Adds what a patch says about looks to the state, and returns the rest of it.
    fn edit(&mut self, id: &str, patch: Patch) -> Patch {
        // A drawing is the same in every state, and so is the box it was drawn in.
        if !self.inside.contains(id) || patch.contains_key("path") || links(&patch) {
            return patch;
        }
        let (mut looks, mut others): (Patch, Patch) =
            patch.into_iter().partition(|(key, _)| is_look(key));
        if looks.is_empty() {
            return others;
        }
        let Some(at) = self.layer(id) else {
            others.extend(looks);
            return others;
        };
        let released = release(&mut others);
        let layer = &mut self.layers[at];
        if self.placed.contains(id) {
            others.extend(layer.place(&mut looks));
        }
        layer.merge(&looks, &released);
        others
    }

    fn finish(self) -> Vec<Command> {
        let mut commands = vec![];
        for step in self.out {
            match step {
                Step::Pass(command) => commands.push(command),
                Step::Change(at) => {
                    let layer = &self.layers[at];
                    if layer.now != layer.before {
                        commands.extend(store(self.s, &layer.id, self.state, &layer.now));
                    }
                }
            }
        }
        commands
    }
}

impl Layer {
    /// Takes the new place of the layer out of `looks`, for every state. One that the state moves
    /// stays as far from it as it was.
    fn place(&mut self, looks: &mut Patch) -> Patch {
        let mut out = Patch::new();
        for key in ["flip_x", "flip_y"] {
            if !self.now.contains_key(key)
                && let Some(value) = looks.remove(key)
            {
                out.insert(key.into(), value);
            }
        }
        for (key, rest) in [
            ("x", self.rest.x),
            ("y", self.rest.y),
            ("rotation", self.rest.rotation),
        ] {
            let Some(to) = number(looks, key) else {
                continue;
            };
            let posed = number(&self.now, key);
            // States turn by themselves, but the document moves them along.
            if key != "rotation" || posed.is_none() {
                looks.remove(key);
            }
            out.insert(
                key.into(),
                json!(to + posed.map_or(0., |posed| rest - posed)),
            );
        }
        if let Ok(rest) = self.rest.patched(&out) {
            let by = Point {
                x: rest.x - self.rest.x,
                y: rest.y - self.rest.y,
            };
            shift(&mut self.before, by);
            shift(&mut self.now, by);
            self.rest = rest;
        }
        out
    }

    /// Adds properties to the state. One that ends up as it is at rest is taken out again, unless
    /// it was `released` from a variable, which only the value itself can say.
    fn merge(&mut self, looks: &Patch, released: &[String]) {
        merge_patch(&mut self.now, looks);
        let Ok(posed) = self.rest.patched(&self.now) else {
            return;
        };
        let (old, new) = (json!(self.rest), json!(posed));
        for (key, value) in looks {
            let parts = value
                .as_object()
                .filter(|_| SECTIONS.contains(&key.as_str()));
            let Some(parts) = parts else {
                if old[key] == new[key] && !is_released(released, key, None) {
                    self.now.remove(key);
                }
                continue;
            };
            let Some(Value::Object(section)) = self.now.get_mut(key) else {
                continue;
            };
            section.retain(|part, _| {
                !parts.contains_key(part)
                    || old[key].get(part) != new[key].get(part)
                    || is_released(released, key, Some(part))
            });
            if section.is_empty() {
                self.now.remove(key);
            }
        }
    }
}

fn is_released(released: &[String], key: &str, part: Option<&str>) -> bool {
    released.iter().any(|path| {
        let mut own = path.split('.');
        own.next() == Some(key) && part.is_none_or(|part| own.next() == Some(part))
    })
}

/// Whether a patch makes a layer follow a style or a variable, or stop following a style. A state
/// holds only values.
fn links(patch: &Patch) -> bool {
    let Some(design) = patch.get("design") else {
        return false;
    };
    let bindings = design.get("bindings").and_then(Value::as_object);
    design.get("styles").is_some()
        || bindings.into_iter().flatten().any(|(path, variable)| {
            let head = path.split('.').next().unwrap_or(path);
            !variable.is_null() && !patch.contains_key(head)
        })
}

/// Takes out what a patch says about variables and styles because it sets a property by hand.
/// Returns the properties that stopped following a variable.
fn release(patch: &mut Patch) -> Vec<String> {
    let Some(Value::Object(design)) = patch.get_mut("design") else {
        return vec![];
    };
    design.remove("local");
    let bindings = design.remove("bindings");
    if design.is_empty() {
        patch.remove("design");
    }
    let bindings = bindings.as_ref().and_then(Value::as_object);
    let gone = bindings.into_iter().flatten();
    gone.filter(|(_, variable)| variable.is_null())
        .map(|(path, _)| path.clone())
        .collect()
}

/// Commands that store what a layer changes in a state.
fn store(s: &Ink, id: &str, state: &str, changes: &Patch) -> Vec<Command> {
    let changes = (!changes.is_empty()).then_some(changes);
    let design = json!({ "prototype": { format!("{IN}{state}"): changes } });
    s.set(id, patch([("design", design)]))
}

/// Makes a property of a layer the same in a state as it is at rest, or all of them. `field` can
/// name a part of a section, such as `typography.line_height`.
pub fn reset(s: &mut Ink, id: &str, state: &str, field: Option<&str>) {
    if !s.finish_drafts() {
        return;
    }
    let node = s.committed().node(id);
    let Some(before) = node.and_then(|node| node.design.changes_in(state)) else {
        return;
    };
    let mut now = before.clone();
    match field.map(|field| field.split_once('.').unwrap_or((field, ""))) {
        None => now.clear(),
        Some((field, "")) => {
            now.remove(field);
        }
        Some((section, part)) => {
            if let Some(Value::Object(parts)) = now.get_mut(section) {
                parts.remove(part);
                if parts.is_empty() {
                    now.remove(section);
                }
            }
        }
    }
    if now != before {
        let commands = store(s, id, state, &now);
        s.apply("Reset state", commands);
    }
}

fn reset_state(s: &mut Ink) {
    if !s.finish_drafts() {
        return;
    }
    let Some(posing) = current(s) else { return };
    let mut ids: Vec<_> = covered(s, posing).into_iter().collect();
    ids.sort();
    let mut commands = vec![];
    for id in ids {
        if s.committed()
            .node(&id)
            .is_some_and(|node| node.design.changes_in(&posing.state).is_some())
        {
            commands.extend(store(s, &id, &posing.state, &Patch::new()));
        }
    }
    if !commands.is_empty() {
        s.apply("Reset state", commands);
    }
}

/// Says which state is being edited, above the canvas between the panels.
pub fn banner(s: &Ink) -> Option<El> {
    let posing = current(s)?;
    let k = &*kit();
    let name = s.shown().node(&posing.owner)?.name.as_str();
    let [left, _, right, _] = s.insets();
    let label = tf("Editing {0} on {1}", &[&posing.state, name]);
    let wet = crate::theme::ink().wet.is_some();
    let bar = surface(row().key("posing"))
        .h(if wet { 50. } else { 38. })
        .min_w(0.)
        .max_w((s.view.size[0] - left - right).max(0.))
        .pl(16.)
        .pr(6.)
        .gap(12.)
        .items_center()
        .role("status")
        .child(
            text(label)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(wet.then(|| {
            Button::new(t("Reset state"))
                .variant(rune_kit::ButtonVariant::Ghost)
                .on_press(reset_state)
                .build(k)
                .key("posing/reset")
                .shrink_by(0.)
        }))
        .child(
            Button::new(t("Done"))
                .on_press(|s: &mut Ink| end(s))
                .build(k)
                .key("posing/done")
                .shrink_by(0.),
        );
    Some(
        row()
            .key("posing-place")
            .pin(Some(left), Some(panel_top()), Some(right), None)
            .justify_center()
            .child(bar),
    )
}
