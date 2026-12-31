//! What a layer does when someone uses the design, and how links between screens are kept.

use super::*;
use std::borrow::Cow;

mod poses;
mod reactions;
mod settings;
pub use poses::*;
pub use reactions::*;
pub use settings::*;

/// What a layer does, by trigger, such as `click`.
pub type Interactions = BTreeMap<String, Open<Interaction>>;

pub const CLICK: &str = "click";
/// While the pointer is over the layer.
pub const HOVER: &str = "hover";
/// While the layer is held down.
pub const PRESS: &str = "press";
/// When the pointer comes onto the layer, and when it goes.
pub const ENTER: &str = "enter";
pub const LEAVE: &str = "leave";
/// Some time after the layer shows.
pub const DELAY: &str = "delay";
/// When someone types into the layer, which the value it is tied to follows.
pub const TYPE: &str = "type";
/// Before the name of a key, as in `key:Enter`.
pub const KEY: &str = "key:";
/// Keys with a name. Any other is the character it types, in lower case.
pub const KEYS: &[&str] = &[
    "Enter",
    "Escape",
    "Space",
    "Backspace",
    "Delete",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "ArrowDown",
    "Home",
    "End",
    "PageUp",
    "PageDown",
];

/// Whether this version plays a trigger. Files can hold others, which a newer Ink wrote.
pub fn is_trigger(name: &str) -> bool {
    TRIGGERS.contains(&name) || name.strip_prefix(KEY).is_some_and(is_key)
}

/// Whether a key can be a trigger. Tab always leaves the player.
pub fn is_key(name: &str) -> bool {
    let mut letters = name.chars();
    let letter = letters.next().filter(|_| letters.next().is_none());
    KEYS.contains(&name)
        || letter.is_some_and(|letter| {
            !letter.is_whitespace() && !letter.is_control() && !letter.is_uppercase()
        })
}

/// The triggers this version plays, apart from keys.
pub const TRIGGERS: &[&str] = &[CLICK, HOVER, PRESS, ENTER, LEAVE, TYPE, DROP, DELAY];
/// Triggers that last for a while. What they do is undone when they end.
pub const HELD: &[&str] = &[HOVER, PRESS];

/// The longest transition people and agents can set, in milliseconds.
pub const LONGEST_TRANSITION: f32 = 10_000.;
/// The longest delay people and agents can set, in milliseconds.
pub const LONGEST_DELAY: f32 = 60_000.;
/// Actions that one trigger can have.
pub const MOST_ACTIONS: usize = 20;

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
    /// How long a `delay` waits, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_ms: Option<f32>,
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
    Change {
        to: String,
        /// Moves its layers to their new places instead of showing it at once.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transition: Option<Open<Transition>>,
    },
    /// Shows a frame on top of the screen.
    Open(Overlay),
    /// Closes what is on top, or the frame that the layer is in when that is on top.
    Close {},
    /// Opens a frame, or closes it when it is open.
    Toggle(Overlay),
    /// Changes a value.
    Set(Set),
    /// Does one thing or another, going by values.
    When(When),
}

/// How a frame shows on top of a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overlay {
    pub to: String,
    #[serde(default)]
    pub place: Open<Place>,
    #[serde(default)]
    pub dismiss: Open<Dismiss>,
    /// Darkens what is behind it.
    #[serde(default)]
    pub dim: bool,
    #[serde(default)]
    pub transition: Open<Transition>,
}

impl Overlay {
    pub fn new(to: impl Into<String>) -> Self {
        Self {
            to: to.into(),
            place: Open::default(),
            dismiss: Open::default(),
            dim: false,
            transition: Open::default(),
        }
    }

    pub fn is_dismissed_outside(&self) -> bool {
        self.dismiss.known().copied().unwrap_or_default() == Dismiss::Outside
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    #[default]
    Center,
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// Next to the layer that opened it.
    Beside(Beside),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Beside {
    pub side: Edge,
    pub align: Along,
    pub gap: f32,
}

impl Default for Beside {
    fn default() -> Self {
        Self {
            side: Edge::Bottom,
            align: Along::Start,
            gap: 4.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Along {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dismiss {
    /// A click outside closes it, and does nothing else.
    #[default]
    Outside,
    Never,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    /// The name of the value, which the nearest layer around this one has that declares it.
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub be: Option<Operand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    pub tests: Vec<Test>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
    pub then: Vec<Open<Action>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub otherwise: Vec<Open<Action>>,
}

impl Action {
    /// The layer it names.
    pub fn to(&self) -> Option<&str> {
        match self {
            Self::Go { to, .. } | Self::Change { to, .. } => Some(to),
            Self::Open(overlay) | Self::Toggle(overlay) => Some(&overlay.to),
            Self::Back {} | Self::Close {} | Self::Set(_) | Self::When(_) => None,
        }
    }

    pub fn transition(&self) -> Option<&Open<Transition>> {
        match self {
            Self::Go { transition, .. } => Some(transition),
            Self::Change { transition, .. } => transition.as_ref(),
            Self::Open(overlay) | Self::Toggle(overlay) => Some(&overlay.transition),
            _ => None,
        }
    }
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
            Some("go" | "open" | "toggle") => Self::Screen,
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
    /// A wave reveals the next screen from the chosen side.
    Ink,
    /// Layers that are in both move to their new places, and the rest fades.
    Morph,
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

impl From<Action> for Interaction {
    fn from(action: Action) -> Self {
        Self {
            actions: vec![Open::Known(action)],
            after_ms: None,
        }
    }
}

impl Interaction {
    pub fn go(to: impl Into<String>, transition: Transition) -> Self {
        let to = to.into();
        let transition = Open::Known(transition);
        Action::Go { to, transition }.into()
    }

    pub fn back() -> Self {
        Action::Back {}.into()
    }

    pub fn change(to: impl Into<String>) -> Self {
        Action::Change {
            to: to.into(),
            transition: None,
        }
        .into()
    }
}

/// Reads one interaction the way an author writes it. Files are read more leniently, so a
/// misspelled action would otherwise be taken for one from a newer Ink.
fn check_interaction(trigger: &str, value: &Value) -> Result<(), String> {
    if let Some(key) = trigger.strip_prefix(KEY).filter(|key| !is_key(key)) {
        let known = KEYS.join(", ");
        return Err(format!(
            "There is no key {key}. Use a character in lower case or one of {known}"
        ));
    }
    if !is_trigger(trigger) {
        return Err(format!(
            "There is no trigger {trigger}. Use {} or a key such as key:Enter",
            TRIGGERS.join(", ")
        ));
    }
    let fail = |reason: String| format!("The {trigger} interaction is invalid: {reason}");
    let fields = value
        .as_object()
        .ok_or_else(|| fail("it must be an object with actions".into()))?;
    let known = ["actions", "after_ms"];
    if let Some(other) = fields.keys().find(|key| !known.contains(&key.as_str())) {
        return Err(fail(format!("it has no field {other}")));
    }
    match fields.get("after_ms") {
        None if trigger == DELAY => return Err(fail("it needs after_ms".into())),
        Some(_) if trigger != DELAY => {
            return Err(fail("only delay can have after_ms".into()));
        }
        Some(ms)
            if !ms
                .as_f64()
                .is_some_and(|ms| (0. ..=f64::from(LONGEST_DELAY)).contains(&ms)) =>
        {
            return Err(fail(format!("after_ms must be from 0 to {LONGEST_DELAY}")));
        }
        _ => {}
    }
    let actions = fields.get("actions").and_then(Value::as_array);
    let actions = actions.ok_or_else(|| fail("it needs a list of actions".into()))?;
    if actions.is_empty() || actions.len() > MOST_ACTIONS {
        return Err(fail(format!("it needs 1 to {MOST_ACTIONS} actions")));
    }
    check_actions(trigger, actions, 0).map_err(fail)
}

/// Conditions inside conditions stay readable up to this.
const DEEPEST: usize = 4;

fn check_actions(trigger: &str, actions: &[Value], depth: usize) -> Result<(), String> {
    for action in actions {
        let known: Action = serde_json::from_value(action.clone()).map_err(|e| e.to_string())?;
        if HELD.contains(&trigger) && !matches!(known, Action::Change { .. } | Action::Open(_)) {
            return Err(
                "it ends by itself, so it can only change the variant or open a frame. Use click \
                 for the rest"
                    .into(),
            );
        }
        // Whether the layer exists shows once the whole edit is in.
        if known.to().is_some_and(str::is_empty) {
            return Err("it needs a layer in to".into());
        }
        if let Some(transition) = known.transition() {
            match transition {
                Open::Known(known) if !(0. ..=LONGEST_TRANSITION).contains(&known.ms) => {
                    return Err(format!("ms must be from 0 to {LONGEST_TRANSITION}"));
                }
                Open::Known(_) => {}
                Open::Later(value) => return Err(misread::<Transition>("transition", value)),
            }
        }
        match known {
            Action::Open(overlay) | Action::Toggle(overlay) => {
                if let Open::Later(value) = &overlay.place {
                    return Err(misread::<Place>("place", value));
                }
                if let Open::Later(value) = &overlay.dismiss {
                    return Err(misread::<Dismiss>("dismiss", value));
                }
                if let Open::Known(Place::Beside(beside)) = overlay.place
                    && !(-1000. ..=1000.).contains(&beside.gap)
                {
                    return Err("gap must be from -1000 to 1000".into());
                }
                match overlay.transition.known().map(|known| known.kind) {
                    Some(Motion::Push) => {
                        return Err(
                            "push moves both screens. Use slide for something on top".into()
                        );
                    }
                    Some(Motion::Ink) => {
                        return Err("ink changes screens. Use slide for something on top".into());
                    }
                    Some(Motion::Morph) => {
                        return Err(
                            "morph is for go and change, because nothing on top was there before"
                                .into(),
                        );
                    }
                    _ => {}
                }
            }
            Action::Change {
                transition: Some(Open::Known(transition)),
                ..
            } => check_ease(&transition)?,
            Action::Set(set) => check_set(&set)?,
            Action::When(when) => {
                check_tests(&when.tests)?;
                if depth == DEEPEST {
                    return Err(format!("conditions can be {DEEPEST} deep at most"));
                }
                if when.then.is_empty() && when.otherwise.is_empty() {
                    return Err("a condition needs actions in then or otherwise".into());
                }
                for list in ["then", "otherwise"] {
                    let inner = action.get(list).and_then(Value::as_array);
                    check_actions(trigger, inner.map_or(&[], Vec::as_slice), depth + 1)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Checks how something changes in place.
fn check_ease(transition: &Transition) -> Result<(), String> {
    if !(0. ..=LONGEST_TRANSITION).contains(&transition.ms) {
        return Err(format!("ms must be from 0 to {LONGEST_TRANSITION}"));
    }
    if matches!(transition.kind, Motion::Push | Motion::Slide | Motion::Ink) {
        return Err("the screen stays, so use morph, dissolve or instant".into());
    }
    Ok(())
}

fn misread<T: serde::de::DeserializeOwned>(what: &str, value: &Value) -> String {
    let error = serde_json::from_value::<T>(value.clone()).err();
    let reason = error.map_or_else(String::new, |e| e.to_string());
    format!("{what}: {reason}")
}

/// Checks what a command writes for prototypes and motion, including in layers it holds.
///
/// Whatever a layer of the document already has passes unchanged, so an edit can carry along what
/// a newer Ink wrote.
pub fn check_command(document: &Document, command: &Command) -> Result<(), String> {
    if let Command::SetDocument { patch } = command {
        return crate::motion::check_styles(document, patch);
    }
    let (id, value, patches) = match command {
        Command::Create { node, .. } => {
            let plain = node.design.interactions.is_empty()
                && node.design.prototype.is_empty()
                && node.design.motion.is_empty()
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
        if !removes(value)
            && let Err(reason) = check_setting(setting, value)
            && !document.has_design_entry("prototype", setting, value)
        {
            return Err(reason);
        }
    }
    if design
        .get("motion")
        .is_some_and(|value| !value.is_object() && !removes(value))
    {
        return Err("motion must be an object with names as keys".into());
    }
    for (name, value) in entries("motion").into_iter().flatten() {
        if !removes(value)
            && let Err(reason) = check_animation(name, value)
            && !document.has_design_entry("motion", name, value)
        {
            return Err(reason);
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
        "motion" => node
            .design
            .motion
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

/// Every action in `interactions`, with its trigger, including those of conditions.
fn each_action(interactions: &mut Value, visit: &mut impl FnMut(&str, &mut Value)) {
    fn walk(trigger: &str, actions: &mut Value, visit: &mut impl FnMut(&str, &mut Value)) {
        for action in actions.as_array_mut().into_iter().flatten() {
            for branch in BRANCHES {
                if let Some(actions) = action.get_mut(branch) {
                    walk(trigger, actions, visit);
                }
            }
            visit(trigger, action);
        }
    }
    for (trigger, value) in interactions.as_object_mut().into_iter().flatten() {
        if let Some(actions) = value.get_mut("actions") {
            walk(trigger, actions, visit);
        }
    }
}

/// Where a condition has its actions.
const BRANCHES: [&str; 2] = ["then", "otherwise"];

fn is_condition(action: &Value) -> bool {
    BRANCHES.iter().any(|branch| action.get(branch).is_some())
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

/// Removes the actions that name a layer `keep` turns down, and what is left with none.
fn drop_targets(interactions: &mut Value, keep: &impl Fn(Wants, &str) -> bool) -> usize {
    fn walk(actions: &mut Vec<Value>, keep: &impl Fn(Wants, &str) -> bool) -> usize {
        let mut dropped = 0;
        actions.retain_mut(|action| {
            if is_condition(action) {
                let mut left = false;
                for branch in BRANCHES {
                    let actions = action.get_mut(branch).and_then(Value::as_array_mut);
                    if let Some(actions) = actions {
                        dropped += walk(actions, keep);
                        left |= !actions.is_empty();
                    }
                }
                return left;
            }
            let mut kept = true;
            let wants = Wants::of(action);
            each_target(action, &mut |target| kept &= keep(wants, target));
            dropped += usize::from(!kept);
            kept
        });
        dropped
    }
    let Some(triggers) = interactions.as_object_mut() else {
        return 0;
    };
    let mut dropped = 0;
    triggers.retain(|_, interaction| {
        let Some(actions) = interaction.get_mut("actions").and_then(Value::as_array_mut) else {
            return true;
        };
        let before = dropped;
        dropped += walk(actions, keep);
        before == dropped || !actions.is_empty()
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

/// The setting that holds the tests recorded on a frame.
const RECORDED: &str = "tests";

/// Every layer that a recorded test names.
fn each_recorded(test: &mut Value, visit: &mut impl FnMut(&mut String)) {
    let steps = test.get_mut("steps").and_then(Value::as_array_mut);
    for step in steps.into_iter().flatten() {
        if let Some(Value::String(to)) = step.get_mut("to") {
            visit(to);
        }
    }
    if let Some(Value::String(to)) = test.get_mut("ends").and_then(|ends| ends.get_mut("to")) {
        visit(to);
    }
}

/// Removes an entry, and the objects around it that are left empty.
fn prune(fields: &mut Patch, path: &[&str]) {
    let [key, rest @ ..] = path else {
        return;
    };
    if !rest.is_empty() {
        let Some(Value::Object(inner)) = fields.get_mut(*key) else {
            return;
        };
        prune(inner, rest);
        if !inner.is_empty() {
            return;
        }
    }
    fields.remove(*key);
}

impl Node {
    /// The tests recorded on this frame, as stored. An instance keeps them with what it says about
    /// its root, and never takes them from its component.
    pub fn own_tests(&self) -> Option<&Value> {
        let said = || {
            let root = self.overrides.get(self.master.as_ref()?)?;
            root.get("design")?.get("prototype")?.get(RECORDED)
        };
        self.design.prototype.get(RECORDED).or_else(said)
    }

    /// `own_tests` by name, without those that only a newer Ink understands.
    pub fn own_recordings(&self) -> BTreeMap<String, Recording> {
        let tests = self.own_tests().and_then(Value::as_object);
        let known = tests.into_iter().flatten().filter_map(|(name, test)| {
            let test = serde_json::from_value(test.clone()).ok()?;
            Some((name.clone(), test))
        });
        known.collect()
    }

    /// Removes the tests recorded on this frame.
    pub fn forget_tests(&mut self) {
        self.design.prototype.remove(RECORDED);
        let Some(master) = &self.master else {
            return;
        };
        if let Some(root) = self.overrides.get_mut(master) {
            prune(root, &["design", "prototype", RECORDED]);
            if root.is_empty() {
                self.overrides.remove(master);
            }
        }
    }

    fn edit_tests(&mut self, edit: &mut impl FnMut(&mut Patch)) {
        let master = self.master.as_ref();
        let said = master
            .and_then(|master| self.overrides.get_mut(master))
            .and_then(|root| {
                root.get_mut("design")?
                    .get_mut("prototype")?
                    .get_mut(RECORDED)
            });
        let own = self.design.prototype.get_mut(RECORDED);
        for tests in own.into_iter().chain(said) {
            if let Value::Object(tests) = tests {
                edit(tests);
            }
        }
    }

    /// `retarget` for the layers that recorded tests name by their expanded path. Where `find`
    /// doesn't know the path, it is asked for the stored layer the path begins with.
    pub fn retarget_tests(&mut self, find: &impl Fn(&str) -> Option<String>) {
        self.edit_tests(&mut |tests| {
            for test in tests.values_mut() {
                each_recorded(test, &mut |path| {
                    let begins = || {
                        let (first, rest) = path.split_once('/')?;
                        Some(format!("{}/{rest}", find(first)?))
                    };
                    if let Some(new) = find(path).or_else(begins) {
                        *path = new;
                    }
                });
            }
        });
    }

    /// Removes tests that name a layer `keep` turns down, because they can't pass without it.
    fn drop_tests(&mut self, keep: &impl Fn(Wants, &str) -> bool) {
        let mut empty = false;
        self.edit_tests(&mut |tests| {
            tests.retain(|_, test| {
                let mut kept = true;
                each_recorded(test, &mut |path| {
                    let first = path.split('/').next().unwrap_or(path);
                    kept &= keep(Wants::Screen, first);
                });
                kept
            });
            empty |= tests.is_empty();
        });
        if empty {
            self.forget_tests();
        }
    }

    /// The layer without what it does in a prototype, which never shows.
    pub fn artwork(&self) -> Cow<'_, Self> {
        let design = &self.design;
        if design.interactions.is_empty() && design.prototype.is_empty() && design.motion.is_empty()
        {
            return Cow::Borrowed(self);
        }
        let mut node = self.clone();
        node.design.interactions.clear();
        node.design.prototype.clear();
        node.design.motion.clear();
        node.design.shared_motion.clear();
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

    /// Points links, patterns and recorded tests at other layers. `find` returns the new target, or
    /// nothing to leave it.
    pub fn retarget(&mut self, find: &impl Fn(&str) -> Option<String>) {
        self.edit_interactions(&mut |interactions| {
            each_target(interactions, &mut |target| {
                if let Some(new) = find(target) {
                    *target = new;
                }
            });
        });
        self.retarget_patterns(find);
        self.retarget_tests(find);
    }

    /// Removes links to layers that `keep` turns down. Returns how many there were. Recorded tests
    /// that name such a layer go too, without being counted.
    pub fn drop_links(&mut self, keep: &impl Fn(Wants, &str) -> bool) -> usize {
        let mut dropped = 0;
        self.edit_interactions(&mut |value| dropped += drop_targets(value, keep));
        self.drop_tests(keep);
        dropped
    }

    /// What this layer's actions name, including through its overrides and content.
    pub fn targets(&self) -> Vec<Target> {
        let mut found = Vec::new();
        self.read_interactions(&mut |interactions| {
            each_action(interactions, &mut |trigger, action| {
                if is_condition(action) {
                    return;
                }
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
