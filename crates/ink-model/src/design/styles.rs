//! Named type and effect styles that layers share.
//!
//! A layer names at most one style of each kind. The style is written over the layer's own values
//! before its variables are, so a variable on the layer wins over the style, and properties listed
//! in `NodeDesign::local` keep what the layer says.

use super::*;
use crate::appearance::effects_patch;
use serde_json::json;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum StyleKind {
    /// Family, size, weight, line height, letter spacing and decoration.
    #[default]
    Text,
    /// Shadows, blurs and glass.
    Effects,
}

/// A look that layers share by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    pub kind: StyleKind,
    /// What a text style sets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextLook>,
    /// What an effect style sets, from back to front.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// Variable names by property: `font_size` or `typography.line_height` in a text style, and
    /// `0.color` for the color of the first effect.
    pub bindings: BTreeMap<String, String>,
    pub description: String,
    /// The name it had at first, when it was renamed since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextLook {
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: Option<f32>,
    pub letter_spacing: f32,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

impl Default for TextLook {
    fn default() -> Self {
        Self::of(&Node::default())
    }
}

/// The layer properties a text style sets.
pub const TEXT_PROPERTIES: [&str; 8] = [
    "font_family",
    "font_size",
    "font_weight",
    "typography.line_height",
    "typography.letter_spacing",
    "typography.italic",
    "typography.underline",
    "typography.strikethrough",
];

/// Stands for every effect of a layer in `NodeDesign::local`, since a style sets them together.
pub const EFFECTS: &str = "effects";

impl StyleKind {
    pub const ALL: [Self; 2] = [Self::Text, Self::Effects];

    fn key(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Effects => "effects",
        }
    }

    /// The names `NodeDesign::local` can hold for a style of this kind.
    pub fn properties(self) -> &'static [&'static str] {
        match self {
            Self::Text => &TEXT_PROPERTIES,
            Self::Effects => &[EFFECTS],
        }
    }

    /// The entry of `properties` that a layer's property belongs to.
    pub fn covering(self, path: &str) -> Option<&'static str> {
        match self {
            Self::Text => TEXT_PROPERTIES.into_iter().find(|own| *own == path),
            Self::Effects => (path == "shadow"
                || path.starts_with("shadow.")
                || path.starts_with("appearance.shadow")
                || path.starts_with("appearance.effects"))
            .then_some(EFFECTS),
        }
    }
}

impl TextLook {
    pub fn of(node: &Node) -> Self {
        Self {
            font_family: node.font_family.clone(),
            font_size: node.font_size,
            font_weight: node.font_weight,
            line_height: node.typography.line_height,
            letter_spacing: node.typography.letter_spacing,
            italic: node.typography.italic,
            underline: node.typography.underline,
            strikethrough: node.typography.strikethrough,
        }
    }

    fn write(&self, node: &mut Node, path: &str) {
        let kind = &mut node.typography;
        match path {
            "font_family" => node.font_family.clone_from(&self.font_family),
            "font_size" => node.font_size = self.font_size,
            "font_weight" => node.font_weight = self.font_weight,
            "typography.line_height" => kind.line_height = self.line_height,
            "typography.letter_spacing" => kind.letter_spacing = self.letter_spacing,
            "typography.italic" => kind.italic = self.italic,
            "typography.underline" => kind.underline = self.underline,
            "typography.strikethrough" => kind.strikethrough = self.strikethrough,
            _ => {}
        }
    }
}

impl Style {
    /// The style a layer shows, with the variables it follows. Pass the resolved layer.
    pub fn of(node: &Node, kind: StyleKind, system: &DesignSystem) -> Self {
        let mut style = Self {
            kind,
            ..Self::default()
        };
        // What the layer inherits from its present style stays linked to the same variables.
        let used = node.design.styles.get(&kind);
        if let Some(used) = used.and_then(|name| system.styles.get(name)) {
            let mine = |path: &str| {
                let own = match kind {
                    StyleKind::Text => path,
                    StyleKind::Effects => EFFECTS,
                };
                node.design.local.get(own) == Some(&true)
            };
            let kept = used.bindings.iter().filter(|(path, _)| !mine(path));
            style.bindings = kept.map(|(p, name)| (p.clone(), name.clone())).collect();
        }
        match kind {
            StyleKind::Text => {
                style.text = Some(TextLook::of(node));
                let own = node.design.bindings.iter();
                let own = own.filter(|(path, _)| kind.covering(path).is_some());
                style
                    .bindings
                    .extend(own.map(|(path, name)| (path.clone(), name.clone())));
            }
            StyleKind::Effects => {
                style.effects = node.effect_list();
                let own = node.design.bindings.iter().filter_map(|(path, name)| {
                    let (index, part) = node.effect_part(path)?;
                    Some((format!("{index}.{part}"), name.clone()))
                });
                style.bindings.extend(own);
            }
        }
        style
    }

    /// The type of variable a property of this style takes.
    pub fn property_kind(&self, path: &str) -> Option<VariableKind> {
        match self.kind {
            StyleKind::Text => self.kind.covering(path).and_then(property_kind),
            StyleKind::Effects => {
                let (index, part) = path.split_once('.')?;
                let effect = self.effects.get(index.parse::<usize>().ok()?)?;
                if let EffectKind::Shader(shader) = &effect.kind
                    && let Some(kind) = shader_paths::part_kind(shader, part)
                {
                    return Some(kind);
                }
                let shown = serde_json::to_value(&effect.kind).ok()?;
                Some(match shown.get(part)? {
                    Value::Number(_) => VariableKind::Number,
                    Value::String(_) if matches!(part, "color" | "tint") => VariableKind::Color,
                    _ => return None,
                })
            }
        }
    }

    /// A layer that has only this style's values.
    fn sample(&self) -> Node {
        let mut node = Node {
            kind: Kind::Text,
            ..Node::default()
        };
        match self.kind {
            StyleKind::Text => {
                let look = self.text.clone().unwrap_or_default();
                for path in TEXT_PROPERTIES {
                    look.write(&mut node, path);
                }
            }
            StyleKind::Effects => node.set_effects(self.effects.clone()),
        }
        node
    }

    /// Where a property of this style is on a layer that has its effects.
    fn place(&self, node: &Node, path: &str) -> Option<String> {
        match self.kind {
            StyleKind::Text => Some(path.to_owned()),
            StyleKind::Effects => {
                let (index, part) = path.split_once('.')?;
                Some(node.effect_property(index.parse().ok()?, part))
            }
        }
    }

    /// The style's look on a layer of its own, with variables as they are in a theme.
    pub fn resolved(&self, system: &DesignSystem, theme: &Theme) -> Result<Node, String> {
        let mut node = self.sample();
        for (path, name) in &self.bindings {
            if let Some(place) = self.place(&node, path) {
                put(&mut node, &place, system.resolve(name, theme)?)?;
            }
        }
        Ok(node)
    }

    /// Sets one property to a value of its own, and stops following a variable for it.
    pub fn set(&mut self, path: &str, value: &Term) -> Result<(), String> {
        let mut node = self.sample();
        let place = self
            .place(&node, path)
            .ok_or_else(|| format!("A style has no property {path}"))?;
        put(&mut node, &place, value)?;
        match self.kind {
            StyleKind::Text => self.text = Some(TextLook::of(&node)),
            StyleKind::Effects => self.effects = node.effect_list(),
        }
        self.bindings.remove(path);
        Ok(())
    }

    pub(super) fn validate(&self, system: &DesignSystem) -> Result<(), String> {
        for (path, name) in &self.bindings {
            let variable = system
                .variables
                .get(name)
                .ok_or_else(|| format!("{path} follows {name}, which is missing"))?;
            if self.property_kind(path) != Some(variable.kind) {
                return Err(format!("{name} does not fit {path}"));
            }
        }
        if self.effects.len() > MAX_EFFECTS {
            return Err(format!("it can have at most {MAX_EFFECTS} effects"));
        }
        // Every value has to be one a layer accepts, including those of variables.
        let node = self.resolved(system, &system.base_theme())?;
        node.appearance.validate()?;
        node.typography.validate()?;
        if families(&node.font_family).next().is_none()
            || !(0.1..=4096.).contains(&node.font_size)
            || !(1..=1000).contains(&node.font_weight)
        {
            return Err("it needs a font, a size from 0.1 to 4096 and a weight up to 1000".into());
        }
        Ok(())
    }
}

/// Writes the styles a layer uses into its properties, except where the layer has its own.
pub(crate) fn apply_styles(
    node: &mut Node,
    system: &DesignSystem,
    theme: &Theme,
) -> Result<(), String> {
    if node.design.styles.is_empty() {
        return Ok(());
    }
    let fail = |id: &str, error: String| format!("{id}: {error}");
    for (kind, name) in node.design.styles.clone() {
        let style = system
            .styles
            .get(name.as_str())
            .filter(|style| style.kind == kind)
            .ok_or_else(|| fail(&node.id, format!("There is no style {name}")))?;
        let local = |path: &str| node.design.local.get(path) == Some(&true);
        match kind {
            StyleKind::Text if node.kind == Kind::Text => {
                let look = style.resolved(system, theme);
                let look = TextLook::of(&look.map_err(|error| fail(&node.id, error))?);
                let open = TEXT_PROPERTIES.into_iter().filter(|path| !local(path));
                for path in open.collect::<Vec<_>>() {
                    look.write(node, path);
                }
            }
            StyleKind::Effects if !local(EFFECTS) => {
                let look = style.resolved(system, theme);
                let look = look.map_err(|error| fail(&node.id, error))?;
                node.shadow = look.shadow;
                node.appearance.shadow = look.appearance.shadow;
                node.appearance.effects = look.appearance.effects;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Copies one property of a serialized layer into a patch, without its neighbours in a section.
pub(super) fn lift(patch: &mut Patch, shown: &Value, path: &str) {
    let mut parts = path.split('.');
    let head = parts.next().unwrap_or(path);
    let whole = shown.get(head).cloned().unwrap_or_default();
    match parts.next().filter(|_| SECTIONS.contains(&head)) {
        Some(part) => {
            let into = patch
                .entry(head)
                .or_insert_with(|| Value::Object(Patch::new()));
            if let Value::Object(into) = into {
                let value = whole.get(part).cloned().unwrap_or_default();
                into.insert(part.into(), value);
            }
        }
        None => {
            patch.insert(head.into(), whole);
        }
    }
}

/// What a layer needs to show the same without its style.
fn bake(patch: &mut Patch, node: &Node, shown: &Value, kind: StyleKind) {
    for path in kind.properties() {
        if *path == EFFECTS {
            merge_patch(patch, &effects_patch(node.effect_list()));
        } else {
            lift(patch, shown, path);
        }
    }
}

impl Node {
    /// Writes the values a resolved copy of this layer shows into its own properties, so it looks
    /// the same without the variables and styles it follows.
    pub fn bake(&mut self, resolved: &Node) -> Result<(), String> {
        let shown = serde_json::to_value(resolved).map_err(|e| e.to_string())?;
        let mut patch = Patch::new();
        for path in self.design.bindings.keys() {
            lift(&mut patch, &shown, path);
        }
        for kind in self.design.styles.keys() {
            bake(&mut patch, resolved, &shown, *kind);
        }
        *self = self.patched(&patch)?;
        Ok(())
    }
}

impl DesignSystem {
    /// Drops the variables and styles a layer names that are not here, or are of another type.
    pub fn forget_missing(&self, node: &mut Node) {
        let design = &mut node.design;
        design.bindings.retain(|path, name| {
            let kind = self.variables.get(name).map(|variable| variable.kind);
            kind.is_some() && property_kind(path).is_none_or(|wanted| Some(wanted) == kind)
        });
        design.styles.retain(|kind, name| {
            let style = self.styles.get(name);
            style.is_some_and(|style| style.kind == *kind)
        });
        let used = design.recipe.as_ref();
        if used.is_some_and(|used| !self.recipes.contains_key(&used.id)) {
            design.recipe = None;
        }
    }
}

impl Document {
    /// The properties of a layer that a patch sets by hand although a style has them. Effects the
    /// patch leaves out are added to it, because the layer's own were hidden by the style's.
    pub(super) fn release_styles(
        &self,
        node: &Node,
        shown: &Value,
        next: &Value,
        patch: &mut Patch,
    ) -> Vec<(String, Value)> {
        let mut own = Vec::new();
        for kind in node.design.styles.keys() {
            let named = |section: &str, key: &str| patch.get("design")?.get(section)?.get(key);
            if named("styles", kind.key()).is_some() {
                continue;
            }
            for path in kind.properties() {
                let follows = named("bindings", path).is_some_and(|name| !name.is_null());
                if node.design.local.get(*path) == Some(&true) || follows {
                    continue;
                }
                let changed = if *path == EFFECTS {
                    ["shadow", "appearance.shadow", "appearance.effects"]
                        .into_iter()
                        .any(|part| !same(peek(next, part), peek(shown, part)))
                } else {
                    !same(peek(next, path), peek(shown, path))
                };
                if changed {
                    own.push(((*path).to_owned(), json!(true)));
                }
            }
        }
        if own.iter().any(|(path, _)| path == EFFECTS) {
            let mut whole = effects_patch(node.effect_list());
            merge_patch(&mut whole, patch);
            *patch = whole;
        }
        own
    }

    fn style(&self, name: &str) -> Result<&Style, String> {
        self.design
            .styles
            .get(name)
            .ok_or_else(|| format!("There is no style {name}"))
    }

    fn resolved_layer(&self, id: &str) -> Result<Node, String> {
        self.expanded()?
            .nodes
            .remove(id)
            .ok_or_else(|| format!("There is no layer {id}"))
    }

    /// Makes a layer follow a style and drops what it set itself. Applying the style it already
    /// has puts every property back.
    pub fn apply_style(&self, id: &str, name: &str) -> Result<Vec<Command>, String> {
        let kind = self.style(name)?.kind;
        let node = self.resolved_layer(id)?;
        if kind == StyleKind::Text && node.kind != Kind::Text {
            return Err(format!("{} is not text", node.name));
        }
        Ok(self.follow_style(id, &node, kind, name))
    }

    fn follow_style(&self, id: &str, node: &Node, kind: StyleKind, name: &str) -> Vec<Command> {
        let covered = |path: &&String| kind.covering(path).is_some();
        let bindings = node.design.bindings.keys().filter(covered);
        let bindings: Patch = bindings.map(|path| (path.clone(), Value::Null)).collect();
        let local = kind.properties().iter();
        let local = local.filter(|path| node.design.local.contains_key(**path));
        let local: Patch = local
            .map(|path| ((*path).to_owned(), Value::Null))
            .collect();
        let command = set_layer(
            id,
            json!({ "design": {
                "styles": { kind.key(): name },
                "bindings": bindings,
                "local": local,
            } }),
        );
        let pins = self.style_pins(id, kind);
        if pins.is_empty() {
            return vec![command];
        }
        let mut commands = vec![Command::DocumentScope, command];
        commands.extend(pins);
        commands
    }

    /// Commands that keep what instances set by hand when their component's layer starts to follow
    /// a style.
    fn style_pins(&self, id: &str, kind: StyleKind) -> Vec<Command> {
        let mut commands = Vec::new();
        for (node, path, patch) in self.overrides_of(id) {
            let set = kind.properties().iter().filter(|own| sets(patch, own));
            let set: Patch = set.map(|own| ((*own).to_owned(), json!(true))).collect();
            if !set.is_empty() {
                commands.push(Command::Override {
                    id: node.into(),
                    target: path.into(),
                    patch: Patch::from_iter([("design".to_owned(), json!({ "local": set }))]),
                });
            }
        }
        commands
    }

    /// Stops following a style. The layer keeps its look and the variables behind it.
    pub fn detach_style(&self, id: &str, kind: StyleKind) -> Result<Vec<Command>, String> {
        let node = self.resolved_layer(id)?;
        let name = node
            .design
            .styles
            .get(&kind)
            .ok_or_else(|| format!("{} has no such style", node.name))?;
        let style = self.style(name)?;
        let shown = serde_json::to_value(&node).map_err(|e| e.to_string())?;
        let mut patch = Patch::new();
        bake(&mut patch, &node, &shown, kind);
        let mut bindings = Patch::new();
        let look = style.sample();
        for (path, variable) in &style.bindings {
            let Some(place) = style.place(&look, path) else {
                continue;
            };
            let own = kind.covering(&place).unwrap_or(EFFECTS);
            if node.design.local.get(own) != Some(&true) && !node.design.bindings.contains_key(&place)
            {
                bindings.insert(place, json!(variable));
            }
        }
        let local = kind.properties().iter();
        let local = local.filter(|path| node.design.local.contains_key(**path));
        let local: Patch = local
            .map(|path| ((*path).to_owned(), Value::Null))
            .collect();
        patch.insert(
            "design".into(),
            json!({ "styles": { kind.key(): null }, "bindings": bindings, "local": local }),
        );
        Ok(vec![set_layer(id, Value::Object(patch))])
    }

    /// Makes a style from how a layer looks, and makes the layer follow it.
    pub fn create_style(
        &self,
        id: &str,
        kind: StyleKind,
        name: &str,
    ) -> Result<Vec<Command>, String> {
        if self.design.styles.contains_key(name) {
            return Err(format!("There is already a style {name}"));
        }
        let node = self.resolved_layer(id)?;
        if kind == StyleKind::Text && node.kind != Kind::Text {
            return Err(format!("{} is not text", node.name));
        }
        let style = Style::of(&node, kind, &self.design);
        let mut commands = vec![set_design(json!({ "styles": { name: style } }))];
        commands.extend(self.follow_style(id, &node, kind, name));
        Ok(commands)
    }

    /// Gives a style the look of a layer. Everything else that follows the style changes too.
    pub fn update_style(&self, name: &str, id: &str) -> Result<Vec<Command>, String> {
        let old = self.style(name)?;
        let node = self.resolved_layer(id)?;
        let style = Style {
            description: old.description.clone(),
            origin: old.origin.clone(),
            ..Style::of(&node, old.kind, &self.design)
        };
        let mut commands = vec![set_design(json!({ "styles": { name: style } }))];
        commands.extend(self.follow_style(id, &node, old.kind, name));
        Ok(commands)
    }

    /// Renames a style everywhere it is used.
    pub fn rename_style(&self, from: &str, to: &str) -> Result<Vec<Command>, String> {
        let mut style = self.style(from)?.clone();
        if self.design.styles.contains_key(to) {
            return Err(format!("There is already a style {to}"));
        }
        renamed(&mut style.origin, from, to);
        let mut commands = vec![
            Command::DocumentScope,
            set_design(json!({ "styles": { from: null, to: style } })),
        ];
        for mention in self.mentions(Shared::Styles) {
            if mention.name == from && !mention.held {
                let styles = json!({ mention.property: to });
                let change = json!({ "design": { "styles": styles } });
                commands.push(set_layer(&mention.layer, change));
            }
        }
        commands.extend(self.rewrite_held(Shared::Styles, from, Some(to)));
        Ok(commands)
    }

    /// Deletes a style. Layers that used it keep their look and the variables behind it.
    pub fn delete_style(&self, name: &str) -> Result<Vec<Command>, String> {
        let kind = self.style(name)?.kind;
        let mut commands = vec![Command::DocumentScope];
        for mention in self.mentions(Shared::Styles) {
            if mention.name == name && !mention.held {
                commands.extend(self.detach_style(&mention.layer, kind)?);
            }
        }
        commands.extend(self.rewrite_held(Shared::Styles, name, None));
        commands.push(set_design(json!({ "styles": { name: null } })));
        self.keep_values(&mut commands, &|node| {
            let used = node.design.styles.get(&kind).is_some_and(|own| own == name);
            let paths = kind.properties().iter().filter(|_| used);
            paths.map(|path| (*path).to_owned()).collect()
        })?;
        Ok(commands)
    }

    /// The layers that follow a style, including those inside instances that say so themselves.
    pub fn style_uses(&self, name: &str) -> Vec<String> {
        let mentions = self.mentions(Shared::Styles).into_iter();
        mentions
            .filter(|mention| mention.name == name)
            .map(|mention| mention.layer)
            .collect()
    }
}

/// Records the first name of something that is renamed.
pub(super) fn renamed(origin: &mut Option<String>, from: &str, to: &str) {
    let first = origin.take().unwrap_or_else(|| from.to_owned());
    *origin = (first != to).then_some(first);
}

/// Whether a patch gives a property of its own to a layer.
pub(crate) fn sets(patch: &Patch, path: &str) -> bool {
    if path == EFFECTS {
        return ["shadow", "appearance.shadow", "appearance.effects"]
            .into_iter()
            .any(|part| sets(patch, part));
    }
    let mut parts = path.split('.');
    let Some(value) = parts.next().and_then(|head| patch.get(head)) else {
        return false;
    };
    let head = path.split('.').next().unwrap_or(path);
    match parts.next().filter(|_| SECTIONS.contains(&head)) {
        Some(part) => value.get(part).is_some(),
        None => true,
    }
}
