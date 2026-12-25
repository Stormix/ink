//! What a layer does when someone uses the design, and how links between screens are kept.

use super::*;
use std::borrow::Cow;

/// What a layer does, by trigger, such as `click`.
pub type Interactions = BTreeMap<String, Open<Interaction>>;

pub const CLICK: &str = "click";
/// While the pointer is over the layer.
pub const HOVER: &str = "hover";
/// While the layer is held down.
pub const PRESS: &str = "press";

/// The triggers this version plays. Files can hold others, which a newer Ink wrote.
pub const TRIGGERS: &[&str] = &[CLICK, HOVER, PRESS];
/// Triggers that last for a while. What they do is undone when they end.
pub const HELD: &[&str] = &[HOVER, PRESS];

/// The longest transition people and agents can set, in milliseconds.
pub const LONGEST_TRANSITION: f32 = 10_000.;

/// Something this version understands, or what a newer one wrote in its place.
///
/// Every known type inside needs `deny_unknown_fields`. Without it a newer field would be dropped
/// on the next save instead of keeping the whole value as it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Open<T> {
    Known(T),
    Later(Value),
}

impl<T: Default> Default for Open<T> {
    fn default() -> Self {
        Self::Known(T::default())
    }
}

impl<T> Open<T> {
    pub fn known(&self) -> Option<&T> {
        match self {
            Self::Known(value) => Some(value),
            Self::Later(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    /// What happens, in order.
    pub actions: Vec<Open<Action>>,
}

/// In every action, present or future, `to` holds the ID of a layer and nothing else. Copying
/// relies on that to follow links in actions it does not know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Shows another screen.
    Go {
        to: String,
        #[serde(default)]
        transition: Open<Transition>,
    },
    /// Returns to the screen before this one.
    Back {},
    /// Shows another variant of the component the layer is in.
    Change { to: String },
}

/// What the layer that an action names has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Screen,
    Component,
    /// The action comes from a newer Ink.
    Unknown,
}

impl Wants {
    fn of(action: &Value) -> Self {
        match action.get("type").and_then(Value::as_str) {
            Some("go") => Self::Screen,
            Some("change") => Self::Component,
            _ => Self::Unknown,
        }
    }
}

/// A layer that an interaction names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub trigger: String,
    pub to: String,
    pub wants: Wants,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transition {
    pub kind: Motion,
    /// The side the next screen comes from, for the kinds that move.
    pub from: Edge,
    pub ms: f32,
    pub easing: Easing,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            kind: Motion::Dissolve,
            from: Edge::Right,
            ms: 200.,
            easing: Easing::EaseOut,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    Instant,
    Dissolve,
    /// Both screens move together.
    Push,
    /// The next screen moves over this one.
    Slide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

impl Interaction {
    pub fn go(to: impl Into<String>, transition: Transition) -> Self {
        Self {
            actions: vec![Open::Known(Action::Go {
                to: to.into(),
                transition: Open::Known(transition),
            })],
        }
    }

    pub fn back() -> Self {
        Self {
            actions: vec![Open::Known(Action::Back {})],
        }
    }

    pub fn change(to: impl Into<String>) -> Self {
        Self {
            actions: vec![Open::Known(Action::Change { to: to.into() })],
        }
    }
}

/// Reads one interaction the way an author writes it. Files are read more leniently, so a
/// misspelled action would otherwise be taken for one from a newer Ink.
fn check_interaction(trigger: &str, value: &Value) -> Result<(), String> {
    if !TRIGGERS.contains(&trigger) {
        return Err(format!(
            "There is no trigger {trigger}. Use {}",
            TRIGGERS.join(", ")
        ));
    }
    let fail = |reason: String| format!("The {trigger} interaction is invalid: {reason}");
    let fields = value
        .as_object()
        .ok_or_else(|| fail("it must be an object with actions".into()))?;
    if let Some(other) = fields.keys().find(|key| *key != "actions") {
        return Err(fail(format!("it has no field {other}")));
    }
    let actions = fields.get("actions").and_then(Value::as_array);
    let actions = actions.ok_or_else(|| fail("it needs a list of actions".into()))?;
    if actions.is_empty() {
        return Err(fail("it has no actions".into()));
    }
    for action in actions {
        let known: Action =
            serde_json::from_value(action.clone()).map_err(|e| fail(e.to_string()))?;
        if HELD.contains(&trigger) && !matches!(known, Action::Change { .. }) {
            return Err(fail(
                "it ends by itself, so it can only change the variant. Use click for the rest"
                    .into(),
            ));
        }
        let transition = match known {
            Action::Go { transition, .. } => transition,
            // Whether the component exists shows once the whole edit is in.
            Action::Change { to } if to.is_empty() => {
                return Err(fail("change needs a component in to".into()));
            }
            Action::Change { .. } | Action::Back {} => continue,
        };
        match transition {
            Open::Known(transition) => {
                if !(0. ..=LONGEST_TRANSITION).contains(&transition.ms) {
                    return Err(fail(format!("ms must be from 0 to {LONGEST_TRANSITION}")));
                }
            }
            Open::Later(value) => {
                let error = serde_json::from_value::<Transition>(value).err();
                let reason = error.map_or_else(String::new, |e| e.to_string());
                return Err(fail(format!("transition: {reason}")));
            }
        }
    }
    Ok(())
}

/// Checks what a command writes for prototypes, including in layers it holds.
///
/// Whatever a layer of the document already has passes unchanged, so an edit can carry along what
/// a newer Ink wrote.
pub fn check_command(document: &Document, command: &Command) -> Result<(), String> {
    let (id, value, patches) = match command {
        Command::Create { node, .. } => {
            let plain = node.design.interactions.is_empty()
                && node.design.prototype.is_empty()
                && node.design.replacements.is_empty()
                && node.overrides.is_empty();
            if plain {
                return Ok(());
            }
            let value = serde_json::to_value(node).unwrap_or_default();
            (&node.id, value, false)
        }
        Command::Update { id, patch } | Command::Override { id, patch, .. }
            if patch.contains_key("design") =>
        {
            (id, Value::Object(patch.clone()), true)
        }
        _ => return Ok(()),
    };
    check_written(document, &value, patches).map_err(|reason| format!("{id}: {reason}"))
}

/// Checks a layer, or a patch where null removes an entry.
fn check_written(document: &Document, value: &Value, patches: bool) -> Result<(), String> {
    let Some(design) = value.get("design") else {
        return Ok(());
    };
    let entries = |section: &str| design.get(section).and_then(Value::as_object);
    let removes = |value: &Value| patches && value.is_null();
    let interactions = design.get("interactions");
    if interactions.is_some_and(|value| !value.is_object() && !removes(value)) {
        return Err("interactions must be an object with triggers as keys".into());
    }
    for (trigger, value) in entries("interactions").into_iter().flatten() {
        if removes(value) {
            continue;
        }
        if value.is_null() {
            return Err(format!(
                "Leave {trigger} out of a new layer that does nothing"
            ));
        }
        if let Err(reason) = check_interaction(trigger, value)
            && !document.has_design_entry("interactions", trigger, value)
        {
            return Err(reason);
        }
    }
    for (setting, value) in entries("prototype").into_iter().flatten() {
        if !removes(value) && !document.has_design_entry("prototype", setting, value) {
            return Err(format!(
                "There is no prototype setting {setting}. Links are design.interactions"
            ));
        }
    }
    for content in entries("replacements").into_iter().flat_map(|c| c.values()) {
        let nodes = content.get("nodes").and_then(Value::as_object);
        for node in nodes.into_iter().flat_map(|nodes| nodes.values()) {
            check_written(document, node, false)?;
        }
    }
    let overrides = value.get("overrides").and_then(Value::as_object);
    for patch in overrides.into_iter().flat_map(|patches| patches.values()) {
        check_written(document, patch, true)?;
    }
    Ok(())
}

/// Whether a layer, or one it holds or overrides, has this entry in its design.
fn has_entry(node: &Node, section: &str, key: &str, value: &Value) -> bool {
    let own = match section {
        "interactions" => node
            .design
            .interactions
            .get(key)
            .and_then(|entry| serde_json::to_value(entry).ok()),
        _ => node.design.prototype.get(key).cloned(),
    };
    own.as_ref() == Some(value)
        || node.overrides.values().any(|patch| {
            let entry = patch
                .get("design")
                .and_then(|design| design.get(section)?.get(key));
            entry == Some(value)
        })
        || node.design.replacements.values().any(|content| {
            let mut held = content.nodes.values();
            held.any(|node| has_entry(node, section, key, value))
        })
}

/// Every layer an action names, however deep it sits.
fn each_target(value: &mut Value, visit: &mut impl FnMut(&mut String)) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value {
                    Value::String(target) if key == "to" => visit(target),
                    value => each_target(value, visit),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| each_target(item, visit)),
        _ => {}
    }
}

/// Every action in `interactions`, with its trigger.
fn each_action(interactions: &mut Value, visit: &mut impl FnMut(&str, &mut Value)) {
    for (trigger, value) in interactions.as_object_mut().into_iter().flatten() {
        let actions = value.get_mut("actions").and_then(Value::as_array_mut);
        for action in actions.into_iter().flatten() {
            visit(trigger, action);
        }
    }
}

/// Every `design.interactions` in an override patch, including in the layers it holds.
fn each_patched(value: &mut Value, visit: &mut impl FnMut(&mut Value)) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                if key == "design"
                    && let Some(interactions) = value.get_mut("interactions")
                {
                    visit(interactions);
                }
                each_patched(value, visit);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| each_patched(item, visit)),
        _ => {}
    }
}

/// Removes the actions that name a layer `keep` turns down, and triggers left with none.
fn drop_targets(interactions: &mut Value, keep: &impl Fn(Wants, &str) -> bool) -> usize {
    let Some(triggers) = interactions.as_object_mut() else {
        return 0;
    };
    let mut dropped = 0;
    triggers.retain(|_, interaction| {
        let Some(actions) = interaction.get_mut("actions").and_then(Value::as_array_mut) else {
            return true;
        };
        let before = actions.len();
        actions.retain_mut(|action| {
            let mut kept = true;
            let wants = Wants::of(action);
            each_target(action, &mut |target| kept &= keep(wants, target));
            kept
        });
        dropped += before - actions.len();
        before == actions.len() || !actions.is_empty()
    });
    dropped
}

impl NodeDesign {
    fn edit_interactions(&mut self, edit: &mut impl FnMut(&mut Value)) {
        if self.interactions.is_empty() {
            return;
        }
        let Ok(mut value) = serde_json::to_value(&self.interactions) else {
            return;
        };
        edit(&mut value);
        if let Ok(edited) = serde_json::from_value(value) {
            self.interactions = edited;
        }
    }
}

impl Node {
    /// The layer without what it does in a prototype, which never shows.
    pub fn artwork(&self) -> Cow<'_, Self> {
        if self.design.interactions.is_empty() && self.design.prototype.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut node = self.clone();
        node.design.interactions.clear();
        node.design.prototype.clear();
        Cow::Owned(node)
    }

    /// Whether the layer itself draws something.
    pub fn paints(&self) -> bool {
        self.has_fill() || self.stroke_style().is_some()
    }

    /// Edits the interactions stored on this layer, in its overrides and in content it holds.
    fn edit_interactions(&mut self, edit: &mut impl FnMut(&mut Value)) {
        self.design.edit_interactions(edit);
        let overrides = self.overrides.values_mut();
        for design in overrides.filter_map(|patch| patch.get_mut("design")) {
            if let Some(interactions) = design.get_mut("interactions") {
                edit(interactions);
            }
            each_patched(design, edit);
        }
        for content in self.design.replacements.values_mut() {
            for node in content.nodes.values_mut() {
                node.edit_interactions(edit);
            }
        }
    }

    /// Points links at other layers. `find` returns the new target, or nothing to leave it.
    pub fn retarget(&mut self, find: &impl Fn(&str) -> Option<String>) {
        self.edit_interactions(&mut |interactions| {
            each_target(interactions, &mut |target| {
                if let Some(new) = find(target) {
                    *target = new;
                }
            });
        });
    }

    /// Removes links to layers that `keep` turns down. Returns how many there were.
    pub fn drop_links(&mut self, keep: &impl Fn(Wants, &str) -> bool) -> usize {
        let mut dropped = 0;
        self.edit_interactions(&mut |value| dropped += drop_targets(value, keep));
        dropped
    }

    /// What this layer's actions name, including through its overrides and content.
    pub fn targets(&self) -> Vec<Target> {
        let mut found = Vec::new();
        self.read_interactions(&mut |interactions| {
            each_action(interactions, &mut |trigger, action| {
                let wants = Wants::of(action);
                each_target(action, &mut |to| {
                    found.push(Target {
                        trigger: trigger.to_owned(),
                        to: to.clone(),
                        wants,
                    });
                });
            });
        });
        found
    }

    /// Every layer named in an interaction, by trigger, even where a newer Ink put it.
    pub fn links(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        self.read_interactions(&mut |interactions| {
            for (trigger, value) in interactions.as_object_mut().into_iter().flatten() {
                each_target(value, &mut |target| {
                    found.push((trigger.clone(), target.clone()));
                });
            }
        });
        found
    }

    fn read_interactions(&self, read: &mut impl FnMut(&mut Value)) {
        let design = &self.design;
        let bare = design.interactions.is_empty() && design.replacements.is_empty();
        if !(bare && self.overrides.is_empty()) {
            self.clone().edit_interactions(read);
        }
    }
}

impl Document {
    /// Whether a layer can fill the player.
    pub fn is_screen(&self, id: &str) -> bool {
        self.component_base(id)
            .is_some_and(|base| base.kind == Kind::Frame)
    }

    pub fn is_component(&self, id: &str) -> bool {
        self.nodes.get(id).is_some_and(|node| node.component)
    }

    /// Whether an instance of a component can show another one while someone plays. They are
    /// variants of one set, or the component itself changes into it, as in a copied set. A
    /// component built on another one can do what that one can.
    pub fn can_change(&self, component: &str, to: &str) -> bool {
        self.built_on(component).any(|id| self.changes(id, to))
    }

    /// A component and those it is an instance of, one after the other.
    pub fn built_on<'a>(&'a self, component: &'a str) -> impl Iterator<Item = &'a str> {
        let chain = self.nodes.get(component);
        let chain = chain.and_then(|node| Some(self.component_chain(node).ok()?.0));
        let masters = chain.into_iter().flatten();
        std::iter::once(component).chain(masters.filter_map(|node| node.master.as_deref()))
    }

    pub(crate) fn changes(&self, component: &str, to: &str) -> bool {
        let family = |id: &str| self.family_of(id).map(|(family, _)| family);
        if family(to).is_some_and(|set| family(component) == Some(set)) {
            return true;
        }
        let mut inside = vec![component];
        while let Some(node) = inside.pop().and_then(|id| self.nodes.get(id)) {
            let mut targets = node.targets().into_iter();
            if targets.any(|target| target.wants == Wants::Component && target.to == to) {
                return true;
            }
            inside.extend(node.children.iter().map(String::as_str));
        }
        false
    }

    fn has_design_entry(&self, section: &str, key: &str, value: &Value) -> bool {
        let mut nodes = self.nodes.values();
        nodes.any(|node| has_entry(node, section, key, value))
    }

    /// What interactions name that is gone or of the wrong kind, with the layer they are on.
    pub fn broken_prototype_links(&self) -> Vec<(String, Target)> {
        let mut found = Vec::new();
        for (id, node) in &self.nodes {
            for target in node.targets() {
                let fits = match target.wants {
                    Wants::Screen => self.is_screen(&target.to),
                    Wants::Component => self.is_component(&target.to),
                    Wants::Unknown => true,
                };
                if !fits {
                    found.push((id.clone(), target));
                }
            }
        }
        found
    }
}
