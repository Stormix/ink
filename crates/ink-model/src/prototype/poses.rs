//! States drawn on the layers themselves, and click-throughs that were recorded as tests.

use super::*;

/// Before the name of a state, for what a layer looks like in it: `design.prototype["in:Hover"]`.
pub const IN: &str = "in:";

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
        self.setting("pair")
    }
}

impl Node {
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
        if self.kind == Kind::Path && self.view_box.is_none() && (sets("width") || sets("height")) {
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
    Node::default().patched(patch).map(drop)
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
                Doing::Key => step.key.is_none(),
                Doing::Wait => step.ms.is_none(),
                Doing::Leave | Doing::Release | Doing::Back => false,
            };
            if missing {
                return Err(format!("a step of {name} lacks to, text, key or ms"));
            }
        }
    }
    Ok(())
}
