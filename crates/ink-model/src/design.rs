use super::*;
use std::collections::BTreeSet;

pub mod css;
mod edits;
pub mod library;
mod motion_styles;
mod paths;
mod properties;
mod recipes;
mod review;
mod shader_paths;
pub mod starters;
mod styles;
pub mod tokens;
mod usage;

pub use edits::*;
pub use paths::{Bindable, bindable, is_unitless, property_kind, property_value};
pub(crate) use paths::{peek, put, same};
pub use properties::*;
pub use recipes::*;
pub use shader_paths::{
    is_shader_setting, shader_parts, shader_setting, shader_setting_kind,
};
pub(crate) use styles::{apply_styles, sets};
pub use styles::*;
pub use usage::*;

/// Axis names and the value chosen on each, such as `mode: dark`.
pub type Theme = BTreeMap<String, String>;

/// How a layer takes part in the document's design system.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NodeDesign {
    /// Variable names by property path, such as `fill`, `layout.gap` or `stroke.color`.
    pub bindings: BTreeMap<String, String>,
    /// Theme choices for this layer and everything inside it. Other axes are inherited.
    pub theme: Theme,
    /// Marks a frame in a component as a place where instances put their own layers.
    pub slot: Option<ComponentSlot>,
    /// Content an instance uses instead of its component's, by layer path.
    pub replacements: BTreeMap<String, Replacement>,
    /// Styles this layer shares with others, one of each kind.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<StyleKind, String>,
    /// Properties this layer sets itself although its style has them, such as `font_size`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub local: BTreeMap<String, bool>,
    /// What instances of this component can set by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, ComponentProperty>,
    /// What the layer does in a prototype, by trigger.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub interactions: Interactions,
    /// How the layer behaves in a prototype. Entries this version does not know are kept.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub prototype: BTreeMap<String, Value>,
    /// How the layer moves, by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub motion: Animations,
    /// The effect recipe this layer used last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe: Option<RecipeUse>,
    /// Which of those come from motion styles. Only resolved layers have it, and no file does.
    #[serde(skip)]
    pub shared_motion: SharedMotion,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ComponentSlot {
    pub name: String,
    /// Components offered first when filling the slot.
    pub suggestions: Vec<String>,
}

/// A small layer tree held by an instance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Replacement {
    /// Replaces the layer itself with the only root, instead of replacing its children.
    pub whole: bool,
    pub roots: Vec<String>,
    pub nodes: BTreeMap<String, Node>,
}

/// The document's variables, themes, styles, variant families and linked libraries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesignSystem {
    /// Theme axes and their values. The first value is the default.
    pub themes: BTreeMap<String, Vec<String>>,
    /// Values used where no layer chooses, instead of each axis's first.
    pub theme: Theme,
    pub variables: BTreeMap<String, Variable>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<String, Style>,
    /// Fills, effects and motion to put on layers together, by ID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub recipes: BTreeMap<String, Recipe>,
    /// Animations that layers share by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub motion_styles: MotionStyles,
    pub families: BTreeMap<String, VariantFamily>,
    pub libraries: BTreeMap<String, LibraryLink>,
    /// The light that layers can follow. Without one they all keep their own directions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Light>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableKind {
    #[default]
    Color,
    Number,
    Text,
    Boolean,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Variable {
    pub kind: VariableKind,
    /// The last value whose theme matches applies, so general values come first.
    pub values: Vec<ThemedValue>,
    pub description: String,
    /// A number that CSS writes without `px`, such as a weight or a ratio. Numbers that only drive
    /// such properties count as unitless without this.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unitless: bool,
    /// The name it had at first, when it was renamed since. Documents that use this one as a
    /// library find their copy by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemedValue {
    pub value: Term,
    /// Every axis named here has to match. Empty always matches.
    pub theme: Theme,
}

/// A literal, or a reference to another variable written as `{"alias": "blue"}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Term {
    Alias(Alias),
    Boolean(bool),
    Number(f32),
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alias {
    pub alias: String,
}

impl Default for Term {
    fn default() -> Self {
        Self::Text(String::new())
    }
}

/// Components that are versions of one another, such as a button's sizes and states.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VariantFamily {
    pub name: String,
    pub properties: Vec<VariantProperty>,
    /// The value of each property, by component ID.
    pub variants: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VariantProperty {
    pub name: String,
    pub values: Vec<String>,
}

/// Another design whose components and variables this document copied and can refresh.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryLink {
    pub name: String,
    /// A path to the design, relative to this one where possible, or `starter:NAME`.
    pub source: String,
    pub document: String,
    pub revision: u64,
    /// Identifies the copied content, so a refresh can tell whether anything changed.
    pub digest: String,
    pub page: String,
    /// Source component IDs by their ID here.
    pub components: BTreeMap<String, String>,
    pub variables: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<String>,
    /// Identifies each copy as the library had it, so edits made here can be told apart.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub marks: BTreeMap<String, String>,
    /// Copies kept because this document uses them, although the library removed them.
    pub retired: Vec<String>,
}

pub(crate) fn hex(s: &str) -> bool {
    s.starts_with('#') && matches!(s.len(), 7 | 9) && s[1..].bytes().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn named(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 256 && !name.contains(char::is_control)
}

impl Term {
    pub fn alias(name: impl Into<String>) -> Self {
        Self::Alias(Alias { alias: name.into() })
    }

    pub fn suits(&self, kind: VariableKind) -> bool {
        match (self, kind) {
            (Self::Alias(_), _) | (Self::Boolean(_), VariableKind::Boolean) => true,
            (Self::Number(value), VariableKind::Number) => value.is_finite(),
            (Self::Text(_), VariableKind::Text) => true,
            (Self::Text(value), VariableKind::Color) => hex(value),
            _ => false,
        }
    }
}

impl std::fmt::Display for Term {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Alias(target) => f.write_str(&target.alias),
            Self::Boolean(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
            Self::Text(value) => f.write_str(value),
        }
    }
}

impl Variable {
    pub fn new(kind: VariableKind, value: Term) -> Self {
        Self {
            kind,
            values: vec![ThemedValue {
                value,
                theme: Theme::new(),
            }],
            ..Self::default()
        }
    }

    pub fn pick(&self, theme: &Theme) -> Option<&Term> {
        self.values
            .iter()
            .rev()
            .find(|entry| {
                entry
                    .theme
                    .iter()
                    .all(|(axis, value)| theme.get(axis) == Some(value))
            })
            .map(|entry| &entry.value)
    }

    pub fn aliases(&self) -> impl Iterator<Item = &str> {
        self.values.iter().filter_map(|entry| match &entry.value {
            Term::Alias(target) => Some(target.alias.as_str()),
            _ => None,
        })
    }
}

impl DesignSystem {
    /// The theme of a layer without any choices of its own or around it.
    pub fn base_theme(&self) -> Theme {
        let mut theme: Theme = self
            .themes
            .iter()
            .filter_map(|(axis, values)| Some((axis.clone(), values.first()?.clone())))
            .collect();
        theme.extend(self.theme.clone());
        theme
    }

    /// Follows aliases to the literal a variable has in a theme.
    pub fn resolve(&self, name: &str, theme: &Theme) -> Result<&Term, String> {
        let mut current = name;
        for _ in 0..=self.variables.len() {
            let variable = self
                .variables
                .get(current)
                .ok_or_else(|| format!("There is no variable {current}"))?;
            match variable.pick(theme) {
                Some(Term::Alias(target)) => current = &target.alias,
                Some(value) => return Ok(value),
                None => return Err(format!("Variable {current} has no value for this theme")),
            }
        }
        Err(format!("Variable {name} refers to itself"))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.variables.len() > 20_000
            || self.styles.len() > 4096
            || self.themes.len() > 64
            || self.families.len() > 4096
        {
            return Err("The design system exceeds its limits".into());
        }
        self.light.as_ref().map_or(Ok(()), Light::validate)?;
        for (axis, values) in &self.themes {
            let distinct: BTreeSet<_> = values.iter().collect();
            if !named(axis) || values.is_empty() || distinct.len() != values.len() {
                return Err(format!("Theme {axis} needs a name and distinct values"));
            }
            if !values.iter().all(|value| named(value)) {
                return Err(format!("Theme {axis} has an unnamed value"));
            }
        }
        let known = |theme: &Theme| {
            theme.iter().all(|(axis, value)| {
                self.themes
                    .get(axis)
                    .is_some_and(|values| values.contains(value))
            })
        };
        if !known(&self.theme) {
            return Err("The document's theme uses a value that does not exist".into());
        }
        for (name, variable) in &self.variables {
            if !named(name) {
                return Err("Variables need a name of up to 256 characters".into());
            }
            if !variable
                .values
                .first()
                .is_some_and(|entry| entry.theme.is_empty())
            {
                return Err(format!("Variable {name} needs a default value first"));
            }
            for entry in &variable.values {
                if !entry.value.suits(variable.kind) {
                    return Err(format!(
                        "Variable {name} has a value of the wrong type: {}",
                        entry.value
                    ));
                }
                if !known(&entry.theme) {
                    return Err(format!("Variable {name} uses a theme that does not exist"));
                }
            }
            for alias in variable.aliases() {
                let target = self
                    .variables
                    .get(alias)
                    .ok_or_else(|| format!("Variable {name} refers to {alias}, which is missing"))?;
                if target.kind != variable.kind {
                    return Err(format!("Variables {name} and {alias} have different types"));
                }
            }
        }
        self.reject_cycles()?;
        for (name, style) in &self.styles {
            if !named(name) {
                return Err("Styles need a name of up to 256 characters".into());
            }
            style
                .validate(self)
                .map_err(|error| format!("Style {name}: {error}"))?;
        }
        crate::motion::validate_styles(&self.motion_styles)?;
        for family in self.families.values() {
            if family.name.trim().is_empty() {
                return Err("A variant family needs a name".into());
            }
            let distinct: BTreeSet<_> = family.properties.iter().map(|p| &p.name).collect();
            if distinct.len() != family.properties.len() || !distinct.iter().all(|name| named(name))
            {
                return Err(format!("{} needs distinct property names", family.name));
            }
            for choice in family.variants.values().flatten() {
                let known = family
                    .properties
                    .iter()
                    .any(|p| p.name == *choice.0 && p.values.contains(choice.1));
                if !known {
                    return Err(format!(
                        "{} has no {} called {}",
                        family.name, choice.0, choice.1
                    ));
                }
            }
        }
        Ok(())
    }

    /// Any alias counts, whichever theme it belongs to, so no theme can hide a cycle.
    fn reject_cycles(&self) -> Result<(), String> {
        let mut settled = BTreeSet::new();
        for start in self.variables.keys() {
            let mut open = BTreeSet::new();
            let mut stack = vec![(start.as_str(), false)];
            while let Some((name, done)) = stack.pop() {
                if done {
                    open.remove(name);
                    settled.insert(name);
                    continue;
                }
                if settled.contains(name) {
                    continue;
                }
                if !open.insert(name) {
                    return Err(format!("Variable {name} refers to itself"));
                }
                stack.push((name, true));
                for alias in self.variables[name].aliases() {
                    if open.contains(alias) {
                        return Err(format!("Variables {name} and {alias} refer to each other"));
                    }
                    stack.push((alias, false));
                }
            }
        }
        Ok(())
    }
}

impl NodeDesign {
    pub fn validate(&self) -> Result<(), String> {
        if !self
            .bindings
            .iter()
            .all(|(path, name)| named(path) && named(name))
        {
            return Err("A binding needs a property and a variable".into());
        }
        if !self.styles.values().all(|name| named(name)) {
            return Err("A layer names a style without a name".into());
        }
        for (name, property) in &self.properties {
            if !named(name) || property.target.split('/').any(str::is_empty) {
                return Err("A component property needs a name and a layer".into());
            }
        }
        if !self
            .interactions
            .keys()
            .chain(self.prototype.keys())
            .all(|name| named(name))
        {
            return Err("An interaction needs a trigger".into());
        }
        if !self.motion.keys().all(|name| named(name)) {
            return Err("An animation needs a name".into());
        }
        if self.recipe.as_ref().is_some_and(|used| !named(&used.id)) {
            return Err("A layer names a recipe without an ID".into());
        }
        self.replacements
            .iter()
            .try_for_each(|(path, content)| content.validate(path))
    }
}

impl Replacement {
    fn validate(&self, path: &str) -> Result<(), String> {
        let fail = |reason: &str| Err(format!("The content at {path} {reason}"));
        if path.split('/').any(str::is_empty) {
            return fail("has an invalid path");
        }
        if self.whole && self.roots.len() != 1 {
            return fail("must be a single layer");
        }
        if self.nodes.len() > 10_000 {
            return fail("has too many layers");
        }
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&String> = self.roots.iter().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                return fail(&format!("is missing layer {id}"));
            };
            if !named(id) || id.contains('/') || node.id != *id {
                return fail(&format!("has an invalid layer ID {id}"));
            }
            if !seen.insert(id) {
                return fail(&format!("lists {id} twice"));
            }
            let instance = node.kind == Kind::Instance;
            if node.component || instance != node.master.is_some() {
                return fail("can hold layers and instances, but not components");
            }
            if !node.children.is_empty() && !matches!(node.kind, Kind::Frame | Kind::Group) {
                return fail(&format!("has layers inside {id}, which cannot hold any"));
            }
            node.design.validate()?;
            stack.extend(&node.children);
        }
        if seen.len() != self.nodes.len() {
            return fail("has unreachable layers");
        }
        Ok(())
    }
}

/// Applies a patch to a `design` value, one entry of one section at a time. Null removes.
pub fn merge_design(current: &Value, patch: &Value) -> Result<Value, String> {
    let mut out = current.as_object().cloned().unwrap_or_default();
    let sections = patch.as_object().ok_or("design must be an object")?;
    for (section, change) in sections {
        match change {
            Value::Null => {
                out.remove(section);
            }
            Value::Object(entries) => {
                let into = out
                    .entry(section.clone())
                    .or_insert_with(|| Value::Object(Patch::new()));
                if !into.is_object() {
                    *into = Value::Object(Patch::new());
                }
                if let Value::Object(into) = into {
                    for (key, value) in entries {
                        if value.is_null() {
                            into.remove(key);
                            continue;
                        }
                        let mut value = value.clone();
                        // Whoever writes a whole variable or style may not know it was renamed.
                        if matches!(section.as_str(), "variables" | "styles" | "motion_styles")
                            && let Some(origin) = into.get(key).and_then(|old| old.get("origin"))
                            && let Some(new) = value.as_object_mut()
                        {
                            new.entry("origin").or_insert_with(|| origin.clone());
                        }
                        into.insert(key.clone(), value);
                    }
                }
            }
            other => {
                out.insert(section.clone(), other.clone());
            }
        }
    }
    Ok(Value::Object(out))
}

/// A property that takes its value from a variable, with the value it has now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bound {
    pub property: String,
    pub variable: String,
    pub value: Term,
}

/// Something in the design system that needs attention but does not stop it from working.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DesignIssue {
    /// A layer, component or library.
    pub id: String,
    pub message: String,
    #[serde(skip)]
    pub property: String,
    #[serde(skip)]
    pub interaction: String,
}

impl Document {
    /// The theme in effect at a layer. Pass the expanded document for layers inside instances.
    pub fn theme_at(&self, id: &str) -> Theme {
        let parents: BTreeMap<&str, &str> = self
            .nodes
            .values()
            .flat_map(|node| node.children.iter().map(|c| (c.as_str(), node.id.as_str())))
            .collect();
        let mut chain: Vec<_> =
            std::iter::successors(Some(id), |id| parents.get(id).copied()).collect();
        chain.reverse();
        let mut theme = self.design.base_theme();
        for node in chain.into_iter().filter_map(|id| self.nodes.get(id)) {
            theme.extend(node.design.theme.clone());
        }
        theme
    }

    /// What a layer's bindings resolve to. Pass the expanded document.
    pub fn bound(&self, id: &str) -> Vec<Bound> {
        let Some(node) = self.nodes.get(id).filter(|n| !n.design.bindings.is_empty()) else {
            return Vec::new();
        };
        let theme = self.theme_at(id);
        node.design
            .bindings
            .iter()
            .filter_map(|(property, variable)| {
                Some(Bound {
                    property: property.clone(),
                    variable: variable.clone(),
                    value: self.design.resolve(variable, &theme).ok()?.clone(),
                })
            })
            .collect()
    }

    /// Links that no longer lead anywhere, and library content kept after its removal.
    pub fn design_issues(&self) -> Vec<DesignIssue> {
        let mut issues = Vec::new();
        let mut note = |id: &str, property: String, interaction: &str, message: String| {
            issues.push(DesignIssue {
                id: id.into(),
                message,
                property,
                interaction: interaction.into(),
            });
        };
        for node in self.nodes.values() {
            for (axis, value) in &node.design.theme {
                let known = self
                    .design
                    .themes
                    .get(axis)
                    .is_some_and(|values| values.contains(value));
                if !known {
                    note(&node.id, format!("theme.{axis}"), "", format!("Theme {axis}: {value} does not exist"));
                }
            }
            for missing in node
                .design
                .slot
                .iter()
                .flat_map(|slot| &slot.suggestions)
                .filter(|id| !self.is_component(id))
            {
                note(&node.id, format!("slot.suggestions.{missing}"), "", format!("Suggested component {missing} is gone"));
            }
            if node.kind != Kind::Instance {
                for (path, name) in &node.design.bindings {
                    let variable = self.design.variables.get(name);
                    let problem = variable.and_then(|v| shader_paths::problem(node, path, v));
                    if let Some(message) = problem {
                        note(&node.id, path.clone(), "", message);
                    }
                }
            }
            for (name, property) in &node.design.properties {
                if self.property_path(node, &property.target).is_none() {
                    note(&node.id, format!("properties.{name}"), "", format!("The layer of property {name} is gone"));
                }
            }
        }
        for (id, Target { trigger, to, wants }) in self.broken_prototype_links() {
            let kind = match wants {
                Wants::Component => "component",
                Wants::Screen | Wants::Unknown => "frame",
            };
            note(
                &id,
                format!("interactions.{trigger}.{to}"),
                &trigger,
                format!("The {trigger} link goes to {to}, which is gone or not a {kind}"),
            );
        }
        for family in self.design.families.values() {
            for missing in family.variants.keys().filter(|id| !self.is_component(id)) {
                note(missing, format!("families.{}", family.name), "", format!("{} lists a missing component", family.name));
            }
        }
        for link in self.design.libraries.values() {
            for id in &link.retired {
                note(id, format!("libraries.{}", link.name), "", format!("{} no longer includes this", link.name));
            }
        }
        issues
    }

    /// Lets a value set by hand replace the variable or the style it came from.
    ///
    /// Both stay when the patch repeats what they already resolve to, since an edit to one part of
    /// a layout or stroke writes the whole of it.
    pub fn release_bindings(&self, id: &str, patch: &mut Patch) -> Result<(), String> {
        let plain = self.design.variables.is_empty() && self.design.styles.is_empty();
        if plain || patch.keys().all(|key| key == "design") {
            return Ok(());
        }
        let stored = self.nodes.get(id);
        if stored.is_some_and(|n| {
            n.kind != Kind::Instance && n.design.bindings.is_empty() && n.design.styles.is_empty()
        }) {
            return Ok(());
        }
        // Halfway through a batch the document may not resolve yet.
        let expanded = self.expanded().ok();
        let Some(node) = expanded.as_ref().and_then(|e| e.nodes.get(id)).or(stored) else {
            return Ok(());
        };
        let shown = serde_json::to_value(node).map_err(|e| e.to_string())?;
        let mut next = shown.as_object().cloned().unwrap_or_default();
        merge_patch(&mut next, patch);
        let next = Value::Object(next);
        let released: Vec<_> = node
            .design
            .bindings
            .keys()
            .filter(|path| !same(peek(&next, path), peek(&shown, path)))
            .map(|path| (path.clone(), Value::Null))
            .collect();
        let own = self.release_styles(node, &shown, &next, patch);
        note_design(patch, "bindings", released);
        note_design(patch, "local", own);
        Ok(())
    }
}

/// Adds entries to a section of a patch's `design`, except those it already has.
pub(crate) fn note_design(patch: &mut Patch, section: &str, entries: Vec<(String, Value)>) {
    if entries.is_empty() {
        return;
    }
    let empty = || Value::Object(Patch::new());
    let design = patch.entry("design").or_insert_with(empty);
    let section = design
        .as_object_mut()
        .map(|design| design.entry(section).or_insert_with(empty));
    if let Some(Value::Object(section)) = section {
        for (key, value) in entries {
            section.entry(key).or_insert(value);
        }
    }
}

/// Writes the values of a layer's variables into its properties.
pub(crate) fn apply_bindings(
    node: &mut Node,
    system: &DesignSystem,
    theme: &Theme,
) -> Result<(), String> {
    let bindings = std::mem::take(&mut node.design.bindings);
    let mut settings = Vec::new();
    for (path, name) in &bindings {
        let value = system
            .resolve(name, theme)
            .map_err(|error| format!("{} ({path}): {error}", node.id))?;
        if let Some(setting) = shader_paths::Setting::parse(path) {
            settings.push((setting, value));
            continue;
        }
        put(node, path, value).map_err(|error| format!("{} ({path}): {error}", node.id))?;
    }
    shader_paths::write(node, settings);
    node.design.bindings = bindings;
    Ok(())
}
