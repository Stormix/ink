//! States drawn on the layers themselves, and click-throughs that were recorded as tests.

use super::*;
use serde_json::json;

/// Before the name of a state, for what a layer looks like in it: `design.prototype["in:Hover"]`.
pub const IN: &str = "in:";
/// In place of a word in `design.prototype.pair`, for a layer that belongs to no other.
pub const NO_PAIR: &str = "-";

/// Properties that a state can change. Everything else is the same in every state.
pub const STATE_FIELDS: &[&str] = &[
    "x",
    "y",
    "width",
    "height",
    "width_mode",
    "height_mode",
    "rotation",
    "flip_x",
    "flip_y",
    "opacity",
    "visible",
    "clip",
    "radius",
    "fill",
    "stroke",
    "shadow",
    "text",
    "font_size",
    "font_family",
    "font_weight",
    "layout",
    "appearance",
    "shape",
    "typography",
];

/// When a state shows by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// While the pointer is over the layer.
    Hover,
    /// While the layer is held down.
    Press,
}

/// A state of a layer and what is in it. It shows at its moment, or while its tests pass.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct State {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<Moment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<Test>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
    /// How it comes and goes. Without one it is there at once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
}

impl State {
    /// Whether values make it show.
    pub fn passes(&self, read: &impl Fn(&str) -> Option<Scalar>) -> bool {
        let tests = Tests {
            tests: self.tests.clone(),
            any: self.any,
        };
        !self.tests.is_empty() && tests.pass(read)
    }
}

/// One thing someone did while they recorded a test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    Click,
    Hover,
    Leave,
    Press,
    Release,
    /// Drags a layer to where it came to rest.
    Drag,
    /// A click outside the top frame that closes then. One that closes several is as many steps.
    Outside,
    Fill,
    Key,
    Wait,
    Back,
}

/// `to` is the expanded path of the layer, as everywhere else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recorded {
    #[serde(rename = "do")]
    pub doing: Doing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// What was typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<f32>,
    /// How far a layer was dragged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<[f32; 2]>,
}

/// How things have to be after the last step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ending {
    /// The screen it ends on.
    pub to: String,
    /// Values by name, looked up from that screen.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Scalar>,
}

/// A click-through that has to keep working, stored on the frame it starts from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recording {
    pub steps: Vec<Recorded>,
    pub ends: Ending,
}

impl NodeDesign {
    pub fn states(&self) -> BTreeMap<String, State> {
        self.setting("states").unwrap_or_default()
    }

    /// What the layer looks like in a state, as a patch of `STATE_FIELDS`.
    pub fn changes_in(&self, state: &str) -> Option<Patch> {
        match self.prototype.get(&format!("{IN}{state}"))? {
            Value::Object(patch) => Some(patch.clone()),
            _ => None,
        }
    }

    /// Tests that start on this frame, by name.
    pub fn recordings(&self) -> BTreeMap<String, Recording> {
        self.setting("tests").unwrap_or_default()
    }

    /// Layers with the same word here are the same layer to a transition that moves them.
    pub fn pair(&self) -> Option<String> {
        self.setting("pair").filter(|word| word != NO_PAIR)
    }

    /// Whether the layer never counts as another one, whatever they have in common.
    pub fn is_unpaired(&self) -> bool {
        self.setting::<String>("pair").as_deref() == Some(NO_PAIR)
    }
}

/// The changes of every state among the settings of a layer.
fn changes_among<'a>(
    settings: impl Iterator<Item = (&'a String, &'a mut Value)>,
) -> impl Iterator<Item = &'a mut Patch> {
    settings
        .filter(|(name, _)| name.starts_with(IN))
        .filter_map(|(_, changes)| changes.as_object_mut())
}

fn shift(changes: &mut Patch, by: [(&str, f32); 3]) {
    for (key, by) in by.into_iter().filter(|(_, by)| *by != 0.) {
        if let Some(place) = changes.get_mut(key)
            && let Some(was) = place.as_f64()
        {
            *place = json!(was as f32 + by);
        }
    }
}

/// Makes what states say about the box of a component fit an instance of it. They move it from
/// where the instance is, and leave a size alone that the two do not share.
pub(crate) fn fit_states<'a>(
    settings: impl Iterator<Item = (&'a String, &'a mut Value)>,
    component: &Node,
    instance: &Node,
) {
    let by = [
        ("x", instance.x - component.x),
        ("y", instance.y - component.y),
        ("rotation", instance.rotation - component.rotation),
    ];
    let sides = |node: &Node| {
        [
            (node.width, node.width_mode),
            (node.height, node.height_mode),
        ]
    };
    let ([width, height], [own_width, own_height]) = (sides(component), sides(instance));
    for changes in changes_among(settings) {
        shift(changes, by);
        if width != own_width {
            changes.remove("width");
            changes.remove("width_mode");
        }
        if height != own_height {
            changes.remove("height");
            changes.remove("height_mode");
        }
    }
}

fn says_place(changes: &Value) -> bool {
    ["x", "y"].iter().any(|key| changes.get(key).is_some())
}

impl Node {
    /// Puts the layer somewhere else, along with where its states show it.
    pub fn move_to(&mut self, to: Point) {
        self.shift_states(Point {
            x: to.x - self.x,
            y: to.y - self.y,
        });
        (self.x, self.y) = (to.x, to.y);
    }

    /// Whether a state puts the layer, or one it says something about, in another place.
    pub fn moves_in_states(&self) -> bool {
        let said = self.overrides.values().filter_map(|patch| {
            let settings = patch.get("design")?.get("prototype")?;
            settings.as_object()
        });
        let mut settings = self.design.prototype.iter().chain(said.flatten());
        let contents = self.design.replacements.values();
        settings.any(|(name, changes)| name.starts_with(IN) && says_place(changes))
            || contents
                .flat_map(|content| content.nodes.values())
                .any(Self::moves_in_states)
    }

    /// Moves the layer in its states by as much as it was moved itself.
    pub fn shift_states(&mut self, by: Point) {
        let master = self.master.as_ref();
        let said = master
            .and_then(|master| self.overrides.get_mut(master))
            .and_then(|root| root.get_mut("design")?.get_mut("prototype")?.as_object_mut());
        let by = [("x", by.x), ("y", by.y), ("rotation", 0.)];
        let own = changes_among(self.design.prototype.iter_mut());
        let said = said.into_iter().flat_map(|said| changes_among(said.iter_mut()));
        own.chain(said).for_each(|changes| shift(changes, by));
    }

    /// What the layer changes elsewhere: in the parts of its component, in its own states and in
    /// the states of those parts.
    pub fn changes(&self) -> impl Iterator<Item = &Patch> {
        let parts = self.overrides.values();
        let said = parts
            .clone()
            .filter_map(|patch| patch.get("design")?.get("prototype")?.as_object())
            .flatten();
        let states = said
            .chain(&self.design.prototype)
            .filter(|(name, _)| name.starts_with(IN))
            .filter_map(|(_, changes)| changes.as_object());
        parts.chain(states)
    }

    /// Images of the layer in its states, along with those it always has.
    pub(crate) fn state_images(&self) -> Vec<String> {
        let settings = self.design.prototype.keys();
        let states = settings.filter_map(|name| name.strip_prefix(IN));
        let posed = states.filter_map(|state| self.in_state(state));
        posed
            .flat_map(|posed| posed.images().map(str::to_owned).collect::<Vec<_>>())
            .collect()
    }

    /// The layer in a state, or nothing when it looks the same there.
    pub fn in_state(&self, state: &str) -> Option<Self> {
        let patch = self.design.changes_in(state)?;
        let mut posed = self.patched(&patch).ok()?;
        let sets = |path: &str| crate::design::sets(&patch, path);
        // Variables and styles no longer decide what the state sets itself.
        posed.design.bindings.retain(|path, _| !sets(path));
        let styled = self.design.styles.keys().flat_map(|kind| kind.properties());
        let own = styled.filter(|path| sets(path));
        let own = own.map(|path| ((*path).to_owned(), true));
        posed.design.local.extend(own);
        // Curves only follow the size of a layer that says what size they were drawn at.
        if self.draws_path() && self.view_box.is_none() && (sets("width") || sets("height")) {
            posed.view_box = Some(Rect {
                x: 0.,
                y: 0.,
                width: self.width,
                height: self.height,
            });
        }
        Some(posed)
    }
}

impl Document {
    /// An expanded document with a layer and what is in it in one of its states. A layer inside
    /// that has a state of the same name itself is left out, with everything in it.
    pub fn pose(&mut self, owner: &str, state: &str) {
        let mut stack = vec![owner.to_owned()];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            if id != owner && node.design.states().contains_key(state) {
                continue;
            }
            stack.extend(node.children.iter().cloned());
            if let Some(posed) = node.in_state(state) {
                self.nodes.insert(id, posed);
            }
        }
    }
}

pub(super) fn check_changes(value: &Value) -> Result<(), String> {
    let patch = value.as_object().ok_or("it must be an object")?;
    if let Some(other) = patch
        .keys()
        .find(|key| !STATE_FIELDS.contains(&key.as_str()))
    {
        return Err(format!("a state can't change {other}"));
    }
    let layer = Node {
        id: "this state".into(),
        ..Node::default()
    };
    layer.patched(patch)?.check_values()
}

pub(super) fn check_states(states: &BTreeMap<String, State>) -> Result<(), String> {
    for (name, state) in states {
        super::settings::check_name(name)?;
        if !state.tests.is_empty() {
            super::settings::check_tests(&state.tests)?;
        }
        if state.on.is_some() == !state.tests.is_empty() {
            return Err(format!("{name} needs either on or tests"));
        }
        if let Some(transition) = &state.transition {
            check_ease(transition).map_err(|reason| format!("{name}: {reason}"))?;
        }
    }
    Ok(())
}

pub(super) fn check_recordings(tests: &BTreeMap<String, Recording>) -> Result<(), String> {
    for (name, test) in tests {
        super::settings::check_name(name)?;
        if test.steps.is_empty() || test.steps.len() > 500 || test.ends.to.is_empty() {
            return Err(format!(
                "{name} needs 1 to 500 steps and a screen it ends on"
            ));
        }
        for step in &test.steps {
            let missing = match step.doing {
                Doing::Click | Doing::Hover | Doing::Press => step.to.is_none(),
                Doing::Fill => step.to.is_none() || step.text.is_none(),
                Doing::Drag => step.to.is_none() || step.by.is_none(),
                Doing::Key => step.key.is_none(),
                Doing::Wait => step.ms.is_none(),
                Doing::Leave | Doing::Release | Doing::Outside | Doing::Back => false,
            };
            if missing {
                return Err(format!("a step of {name} lacks to, text, key, ms or by"));
            }
        }
    }
    Ok(())
}
