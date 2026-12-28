//! Named effect recipes: fills, strokes, effects, finishes and motion saved together.
//!
//! A layer gets a copy of a recipe's values, so it looks the same without the recipe. It remembers
//! which one it used and a mark of each part as the recipe had it. The marks tell whether the
//! layer, the recipe or both changed since.

use super::library::hash;
use super::usage::held_layers;
use super::*;
use serde_json::json;

pub const MAX_RECIPES: usize = 1024;

/// What the keys of animations start with in `RecipeUse::marks`.
const MOTION: &str = "motion.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipePart {
    /// Every fill, with its shaders, pictures and patterns.
    Fills,
    Stroke,
    /// Shadows, glows, bevel, glass, blurs, shader effects and brightness.
    Effects,
    /// Blend mode, adjustments, texture, fades and motion blur.
    Finish,
    /// Named animations.
    Motion,
}

/// A look that can be put on any layer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recipe {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What it sets. It leaves the other parts of a layer alone.
    pub parts: BTreeSet<RecipePart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    pub appearance: Appearance,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub motion: Animations,
    /// Variable names by layer property. The value beside it is used when a variable is gone.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, String>,
}

/// The recipe a layer used last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RecipeUse {
    pub id: String,
    /// Identifies each part as the recipe had it then: `fills`, or `motion.NAME` for an animation.
    pub marks: BTreeMap<String, String>,
}

/// What to do with parts that were changed on the layer itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeChoice {
    Keep,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeState {
    /// The layer shows what the recipe has.
    Current,
    /// The recipe changed.
    Outdated,
    /// The layer changed.
    Changed,
    /// Both changed.
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecipeStatus {
    pub id: String,
    pub name: String,
    /// The state of each part, by the keys of `RecipeUse::marks`.
    pub parts: BTreeMap<String, RecipeState>,
}

/// Parts of a layer that a recipe would replace although they came from somewhere else.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecipeClash {
    pub layer: String,
    pub name: String,
    /// By the keys of `RecipeUse::marks`.
    pub parts: Vec<String>,
}

impl RecipeStatus {
    /// The state of the layer as a whole.
    pub fn state(&self) -> RecipeState {
        let has = |state: RecipeState| self.parts.values().any(|own| *own == state);
        if has(RecipeState::Conflict) {
            return RecipeState::Conflict;
        }
        match (has(RecipeState::Outdated), has(RecipeState::Changed)) {
            (true, _) => RecipeState::Outdated,
            (false, true) => RecipeState::Changed,
            (false, false) => RecipeState::Current,
        }
    }

    /// The keys of parts in a state.
    pub fn having(&self, state: RecipeState) -> impl Iterator<Item = &str> {
        let parts = self.parts.iter().filter(move |(_, own)| **own == state);
        parts.map(|(key, _)| key.as_str())
    }
}

impl RecipePart {
    pub const ALL: [Self; 5] = [
        Self::Fills,
        Self::Stroke,
        Self::Effects,
        Self::Finish,
        Self::Motion,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Fills => "fills",
            Self::Stroke => "stroke",
            Self::Effects => "effects",
            Self::Finish => "finish",
            Self::Motion => "motion",
        }
    }

    fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.key() == key)
    }

    /// The properties of a layer it covers, and those inside `appearance`. `copy` has the same.
    fn fields(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Self::Fills => (&["fill"], &["fill", "fills"]),
            Self::Stroke => (&["stroke"], &["stroke"]),
            Self::Effects => (
                &["shadow"],
                &[
                    "shadow",
                    "effects",
                    "outer_glow",
                    "inner_glow",
                    "bevel",
                    "headroom",
                ],
            ),
            Self::Finish => (
                &[],
                &[
                    "blend",
                    "motion_blur",
                    "noise",
                    "rough_edge",
                    "adjust",
                    "fade",
                    "dissolve",
                    "soft_edge",
                ],
            ),
            Self::Motion => (&[], &[]),
        }
    }

    fn copy(self, from: &Node, to: &mut Node) {
        let (look, out) = (&from.appearance, &mut to.appearance);
        match self {
            Self::Fills => {
                to.fill.clone_from(&from.fill);
                out.fill = look.fill;
                out.fills.clone_from(&look.fills);
            }
            Self::Stroke => {
                to.stroke.clone_from(&from.stroke);
                out.stroke.clone_from(&look.stroke);
            }
            Self::Effects => {
                to.shadow.clone_from(&from.shadow);
                out.shadow = look.shadow;
                out.effects.clone_from(&look.effects);
                out.outer_glow.clone_from(&look.outer_glow);
                out.inner_glow.clone_from(&look.inner_glow);
                out.bevel.clone_from(&look.bevel);
                out.headroom = look.headroom;
            }
            Self::Finish => {
                out.blend = look.blend;
                out.motion_blur = look.motion_blur;
                out.noise.clone_from(&look.noise);
                out.rough_edge = look.rough_edge;
                out.adjust = look.adjust;
                out.fade = look.fade;
                out.dissolve = look.dissolve;
                out.soft_edge = look.soft_edge;
            }
            Self::Motion => to.design.motion.clone_from(&from.design.motion),
        }
    }

    /// Whether a layer has anything of this kind.
    pub fn is_used(self, node: &Node) -> bool {
        match self {
            Self::Fills => node.fill.is_some() || !node.appearance.fills.is_empty(),
            Self::Stroke => node.stroke.is_some(),
            _ => {
                let mut blank = Node::default();
                self.copy(node, &mut blank);
                blank != Node::default()
            }
        }
    }

    /// Whether it covers a property that a variable is bound to.
    fn covers(self, path: &str) -> bool {
        let (own, look) = self.fields();
        own.iter().any(|field| inside(path, field))
            || path
                .strip_prefix("appearance.")
                .is_some_and(|path| look.iter().any(|field| inside(path, field)))
    }
}

fn inside(path: &str, field: &str) -> bool {
    let rest = path.strip_prefix(field);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Where a bound value is in a serialized layer. A shader setting counts as a whole, because its
/// coordinates are bound one by one.
fn place(path: &str) -> String {
    const SETTINGS: &str = ".uniforms.";
    let end = path.find(SETTINGS).map(|at| {
        let name = at + SETTINGS.len();
        path[name..].find('.').map_or(path.len(), |dot| name + dot)
    });
    format!("/{}", path[..end.unwrap_or(path.len())].replace('.', "/"))
}

/// Identifies one part of a layer. A property that follows a variable counts as that variable, so
/// neither another theme nor a new value makes it look edited. `None` when an animation is absent.
fn mark(node: &Node, bindings: &BTreeMap<String, String>, key: &str) -> Option<String> {
    if let Some(name) = key.strip_prefix(MOTION) {
        return Some(hash(&json!(node.design.motion.get(name)?).to_string()));
    }
    let part = RecipePart::of_key(key)?;
    let mut only = Node::default();
    part.copy(node, &mut only);
    let mut shown = json!({
        "fill": only.fill,
        "stroke": only.stroke,
        "shadow": only.shadow,
        "appearance": only.appearance,
        "space": node.appearance.color_space,
    });
    let bound: BTreeMap<_, _> = bindings
        .iter()
        .filter(|(path, _)| part.covers(path))
        .collect();
    for path in bound.keys() {
        if let Some(value) = shown.pointer_mut(&place(path)) {
            *value = Value::Null;
        }
    }
    shown["bindings"] = json!(bound);
    Some(hash(&shown.to_string()))
}

/// The keys of what a layer or recipe has in these parts.
fn keys(parts: &BTreeSet<RecipePart>, motion: &Animations) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for part in parts {
        if *part == RecipePart::Motion {
            out.extend(motion.keys().map(|name| format!("{MOTION}{name}")));
        } else {
            out.insert(part.key().to_owned());
        }
    }
    out
}

/// A recipe as a layer of a color space would have it.
struct Placed {
    node: Node,
    bindings: BTreeMap<String, String>,
    marks: BTreeMap<String, String>,
}

impl Recipe {
    /// A layer with nothing but this look.
    pub fn sample(&self) -> Node {
        let mut node = Node {
            id: self.name.clone(),
            fill: self.fill.clone(),
            stroke: self.stroke.clone(),
            shadow: self.shadow.clone(),
            appearance: self.appearance.clone(),
            ..Node::default()
        };
        node.design.motion.clone_from(&self.motion);
        node
    }

    fn has_paint(&self) -> bool {
        self.parts.iter().any(|part| *part != RecipePart::Motion)
    }

    /// The images that have to be in the document.
    pub fn images(&self) -> Vec<String> {
        self.sample().images().map(str::to_owned).collect()
    }

    pub(super) fn check(&self, doc: &Document) -> Result<(), String> {
        if !named(&self.name) || self.description.len() > 4096 {
            return Err("A recipe needs a name of up to 256 characters".into());
        }
        let fail = |error: String| format!("Recipe {}: {error}", self.name);
        if self.parts.is_empty() {
            return Err(fail("it needs at least one part".into()));
        }
        for animation in self.motion.values().filter_map(Open::known) {
            animation.check().map_err(fail)?;
        }
        self.sample().check(doc).map_err(fail)
    }

    fn placed(&self, system: &DesignSystem, space: Option<ColorSpace>) -> Placed {
        let mut node = self.sample();
        // Only P3 can hold the colors of both, so an sRGB recipe adapts and a P3 one stays.
        if space.is_some() && node.appearance.color_space.is_none() {
            node.convert_colors(space);
            node.appearance.color_space = space;
        }
        let bindings = system.settled_bindings(&self.bindings);
        let origins = system.origins(&bindings);
        let marks = keys(&self.parts, &self.motion).into_iter();
        let marks = marks
            .filter_map(|key| Some((key.clone(), mark(&node, &origins, &key)?)))
            .collect();
        Placed {
            node,
            bindings,
            marks,
        }
    }
}

impl DesignSystem {
    /// Bindings to variables that are still here, by the names those have now.
    fn settled_bindings(&self, bindings: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (path, name) in bindings {
            let found = self.variables.get_key_value(name).or_else(|| {
                let mut renamed = self.variables.iter();
                renamed.find(|(_, own)| own.origin.as_ref() == Some(name))
            });
            if let Some((name, variable)) = found
                && property_kind(path).is_none_or(|kind| kind == variable.kind)
            {
                out.insert(path.clone(), name.clone());
            }
        }
        out
    }

    /// Bindings with the first name of each variable, which a rename leaves as it was.
    fn origins(&self, bindings: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let first = |name: &String| {
            let variable = self.variables.get(name);
            let origin = variable.and_then(|variable| variable.origin.clone());
            origin.unwrap_or_else(|| name.clone())
        };
        let bindings = bindings.iter();
        bindings
            .map(|(path, name)| (path.clone(), first(name)))
            .collect()
    }

    /// The variables behind a layer's looks, its effect style's included. Pass the resolved layer.
    fn look_bindings(&self, node: &Node) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if node.design.styles.contains_key(&StyleKind::Effects) {
            let style = Style::of(node, StyleKind::Effects, self);
            for (path, name) in style.bindings {
                let Some((index, part)) = path.split_once('.') else {
                    continue;
                };
                if let Ok(index) = index.parse::<usize>() {
                    out.insert(node.effect_property(index, part), name);
                }
            }
        }
        out.extend(node.design.bindings.clone());
        out.retain(|path, _| RecipePart::ALL.iter().any(|part| part.covers(path)));
        out
    }

    /// The ID and recipe that a name or an ID stands for.
    pub fn recipe(&self, wanted: &str) -> Result<(&str, &Recipe), String> {
        let found = self.recipes.get_key_value(wanted).or_else(|| {
            let mut named = self.recipes.iter();
            named.find(|(_, recipe)| recipe.name == wanted)
        });
        found
            .map(|(id, recipe)| (id.as_str(), recipe))
            .ok_or_else(|| format!("There is no recipe {wanted}"))
    }

    /// Changes to recipes that follow a variable, for when it gets another name or a fixed value.
    pub(super) fn recipes_without(
        &self,
        variable: &str,
        to: Option<&str>,
        value: Option<&Term>,
    ) -> Result<Patch, String> {
        let mut changes = Patch::new();
        for (id, recipe) in &self.recipes {
            let used = recipe.bindings.iter().filter(|(_, name)| *name == variable);
            let used: Vec<String> = used.map(|(path, _)| path.clone()).collect();
            if used.is_empty() {
                continue;
            }
            let mut recipe = recipe.clone();
            let mut node = recipe.sample();
            for path in used {
                match to {
                    Some(to) => {
                        recipe.bindings.insert(path, to.into());
                    }
                    None => {
                        if let Some(value) = value {
                            put(&mut node, &path, value)?;
                        }
                        recipe.bindings.remove(&path);
                    }
                }
            }
            recipe.fill = node.fill;
            recipe.stroke = node.stroke;
            recipe.shadow = node.shadow;
            recipe.appearance = node.appearance;
            changes.insert(id.clone(), json!(recipe));
        }
        Ok(changes)
    }
}

/// Every layer that says itself which recipe it used, by its ID in the expanded document.
fn worn(node: &Node, at: &str, out: &mut Vec<(String, String)>) {
    if let Some(recipe) = &node.design.recipe {
        out.push((at.to_owned(), recipe.id.clone()));
    }
    for (target, patch) in &node.overrides {
        let id = patch
            .get("design")
            .and_then(|design| design.get("recipe")?.get("id")?.as_str());
        if let Some(id) = id {
            let layer = if Some(target) == node.master.as_ref() {
                at.to_owned()
            } else {
                format!("{at}/{target}")
            };
            out.push((layer, id.to_owned()));
        }
    }
    for (path, content) in &node.design.replacements {
        for (inner, place) in held_layers(content, &format!("{at}/{path}")) {
            worn(inner, &place, out);
        }
    }
}

/// What applying a recipe does to one layer.
struct Change {
    commands: Vec<Command>,
    /// Keys that need a choice.
    asks: Vec<String>,
}

impl Document {
    /// How a layer compares with the recipe it used. Pass the resolved layer.
    pub fn recipe_status(&self, node: &Node) -> Option<RecipeStatus> {
        let used = node.design.recipe.as_ref()?;
        let recipe = self.design.recipes.get(&used.id)?;
        let placed = recipe.placed(&self.design, node.appearance.color_space);
        Some(RecipeStatus {
            id: used.id.clone(),
            name: recipe.name.clone(),
            parts: self.compare(node, used, &placed),
        })
    }

    fn compare(
        &self,
        node: &Node,
        used: &RecipeUse,
        placed: &Placed,
    ) -> BTreeMap<String, RecipeState> {
        let own = self.design.origins(&self.design.look_bindings(node));
        let all: BTreeSet<_> = placed.marks.keys().chain(used.marks.keys()).collect();
        let state = |key: &String| {
            let shown = mark(node, &own, key);
            let (now, then) = (placed.marks.get(key), used.marks.get(key));
            if shown.as_ref() == now {
                return now.is_some().then_some(RecipeState::Current);
            }
            Some(match then {
                Some(_) if shown.as_ref() == then => RecipeState::Outdated,
                Some(_) if now == then || now.is_none() => RecipeState::Changed,
                None if self.is_blank(node, key) => RecipeState::Outdated,
                _ => RecipeState::Conflict,
            })
        };
        all.into_iter()
            .filter_map(|key| Some((key.clone(), state(key)?)))
            .collect()
    }

    /// Whether a layer has nothing where a recipe has a part.
    fn is_blank(&self, node: &Node, key: &str) -> bool {
        match key.strip_prefix(MOTION) {
            Some(name) => !node.design.motion.contains_key(name),
            None => RecipePart::of_key(key).is_some_and(|part| !part.is_used(node)),
        }
    }

    /// Reads a recipe off a resolved layer. Without `parts` it takes everything the layer has.
    fn read_recipe(
        &self,
        node: &Node,
        name: &str,
        parts: Option<&BTreeSet<RecipePart>>,
    ) -> Result<Recipe, String> {
        let used = RecipePart::ALL
            .into_iter()
            .filter(|part| part.is_used(node));
        let parts = parts.cloned().unwrap_or_else(|| used.collect());
        if parts.is_empty() {
            return Err(format!(
                "{} has no fill, stroke, effect or motion to save",
                node.name
            ));
        }
        let mut only = Node::default();
        for part in &parts {
            part.copy(node, &mut only);
        }
        let mut bindings = self.design.look_bindings(node);
        bindings.retain(|path, _| parts.iter().any(|part| part.covers(path)));
        let mut recipe = Recipe {
            name: name.trim().to_owned(),
            description: String::new(),
            parts,
            fill: only.fill,
            stroke: only.stroke,
            shadow: only.shadow,
            appearance: only.appearance,
            motion: only.design.motion,
            bindings,
        };
        if recipe.has_paint() {
            recipe.appearance.color_space = node.appearance.color_space;
        }
        recipe.check(self)?;
        Ok(recipe)
    }

    /// What the layer a recipe was read from says about it.
    fn wear(&self, layer: &str, node: &Node, id: &str, recipe: &Recipe) -> Command {
        let marks = recipe
            .placed(&self.design, node.appearance.color_space)
            .marks;
        set_layer(
            layer,
            json!({ "design": { "recipe": { "id": id, "marks": marks } } }),
        )
    }

    /// Saves the look of a layer under a new name. Returns the recipe's ID with the commands.
    pub fn save_recipe(
        &self,
        layer: &str,
        name: &str,
        parts: Option<&BTreeSet<RecipePart>>,
    ) -> Result<(String, Vec<Command>), String> {
        let name = name.trim();
        if self
            .design
            .recipes
            .values()
            .any(|recipe| recipe.name == name)
        {
            return Err(format!(
                "There is already a recipe {name}. Update it or choose another name"
            ));
        }
        if self.design.recipes.len() >= MAX_RECIPES {
            return Err(format!("A document can have up to {MAX_RECIPES} recipes"));
        }
        let expanded = self.expanded()?;
        let node = expanded.nodes.get(layer);
        let node = node.ok_or_else(|| format!("There is no layer {layer}"))?;
        let recipe = self.read_recipe(node, name, parts)?;
        let id = self.recipe_id(name);
        let wear = self.wear(layer, node, &id, &recipe);
        let commands = vec![
            set_design(json!({ "recipes": { id.as_str(): recipe } })),
            wear,
        ];
        Ok((id, commands))
    }

    /// An ID that no recipe has and no layer still mentions. It differs between documents, so a
    /// pasted layer never picks up another recipe.
    fn recipe_id(&self, name: &str) -> String {
        let mut taken: BTreeSet<String> = self.design.recipes.keys().cloned().collect();
        taken.extend(self.recipe_layers().into_iter().map(|(_, id)| id));
        let ids = (0..).map(|count| hash(&format!("{}/{name}/{count}", self.id)));
        let mut free = ids.filter(|id| !taken.contains(id));
        free.next().unwrap_or_default()
    }

    /// Gives a recipe the look of a layer. Other layers keep theirs until they are refreshed.
    /// Without `parts` it keeps the recipe's and adds what the layer has.
    pub fn update_recipe(
        &self,
        wanted: &str,
        layer: &str,
        parts: Option<&BTreeSet<RecipePart>>,
    ) -> Result<Vec<Command>, String> {
        let (id, old) = self.design.recipe(wanted)?;
        let expanded = self.expanded()?;
        let node = expanded.nodes.get(layer);
        let node = node.ok_or_else(|| format!("There is no layer {layer}"))?;
        let used = RecipePart::ALL
            .into_iter()
            .filter(|part| part.is_used(node));
        let parts = parts.cloned().unwrap_or_else(|| {
            let mut parts = old.parts.clone();
            parts.extend(used);
            parts
        });
        let recipe = Recipe {
            description: old.description.clone(),
            ..self.read_recipe(node, &old.name, Some(&parts))?
        };
        let wear = self.wear(layer, node, id, &recipe);
        Ok(vec![set_design(json!({ "recipes": { id: recipe } })), wear])
    }

    /// Puts a recipe on layers. A layer that uses it already gets back what differs.
    ///
    /// Without a choice it refuses when that would lose something changed on a layer since, or an
    /// animation of its own with the same name.
    pub fn apply_recipe(
        &self,
        layers: &[String],
        wanted: &str,
        choice: Option<RecipeChoice>,
    ) -> Result<Vec<Command>, String> {
        settled(self.put_recipe(layers, wanted, choice, false)?)
    }

    /// What needs a choice before a recipe goes on these layers, or without any before every layer
    /// that uses it is refreshed.
    pub fn recipe_clashes(
        &self,
        layers: Option<&[String]>,
        wanted: &str,
    ) -> Result<Vec<RecipeClash>, String> {
        let (_, clashes) = match layers {
            Some(layers) => self.put_recipe(layers, wanted, None, false)?,
            None => self.put_recipe(&self.recipe_uses(wanted)?, wanted, None, true)?,
        };
        Ok(clashes)
    }

    /// Brings every layer that uses a recipe up to date. Parts that only the layer changed stay,
    /// unless the choice is to replace them.
    pub fn refresh_recipe(
        &self,
        wanted: &str,
        choice: Option<RecipeChoice>,
    ) -> Result<Vec<Command>, String> {
        let layers = self.recipe_uses(wanted)?;
        settled(self.put_recipe(&layers, wanted, choice, true)?)
    }

    fn put_recipe(
        &self,
        layers: &[String],
        wanted: &str,
        choice: Option<RecipeChoice>,
        refresh: bool,
    ) -> Result<(Vec<Command>, Vec<RecipeClash>), String> {
        let (id, recipe) = self.design.recipe(wanted)?;
        let expanded = self.expanded()?;
        let (mut commands, mut clashes, mut pages) = (Vec::new(), Vec::new(), BTreeSet::new());
        let mut seen = BTreeSet::new();
        for layer in layers.iter().filter(|layer| seen.insert(layer.as_str())) {
            let node = expanded.nodes.get(layer);
            let node = node.ok_or_else(|| format!("There is no layer {layer}"))?;
            let looped = recipe.appearance.patterns();
            if looped
                .into_iter()
                .any(|own| self.pattern_loops(layer, &own.layer))
            {
                return Err(format!(
                    "{} is part of the pattern in {}, so it can't use that recipe",
                    node.name, recipe.name
                ));
            }
            let change = self.put_on(layer, node, id, recipe, choice, refresh)?;
            if !change.asks.is_empty() {
                clashes.push(RecipeClash {
                    layer: layer.clone(),
                    name: node.name.clone(),
                    parts: change.asks,
                });
                continue;
            }
            if !change.commands.is_empty() {
                pages.insert(self.page_of(layer));
                commands.extend(change.commands);
            }
        }
        if pages.len() > 1 {
            commands.insert(0, Command::DocumentScope);
        }
        Ok((commands, clashes))
    }

    fn put_on(
        &self,
        layer: &str,
        node: &Node,
        id: &str,
        recipe: &Recipe,
        choice: Option<RecipeChoice>,
        refresh: bool,
    ) -> Result<Change, String> {
        let placed = recipe.placed(&self.design, node.appearance.color_space);
        let none = RecipeUse::default();
        let used = node.design.recipe.as_ref().unwrap_or(&none);
        let again = used.id == id;
        let own = self.design.origins(&self.design.look_bindings(node));
        let states = if again {
            self.compare(node, used, &placed)
        } else {
            // A first use replaces looks. Animations of the layer's own can only clash by name.
            let states = placed.marks.iter().map(|(key, now)| {
                let shown = mark(node, &own, key);
                let same = shown.as_ref() == Some(now);
                let clash = key.starts_with(MOTION)
                    && shown.is_some()
                    && shown.as_ref() != used.marks.get(key);
                let state = match (same, clash) {
                    (true, _) => RecipeState::Current,
                    (_, true) => RecipeState::Conflict,
                    _ => RecipeState::Outdated,
                };
                (key.clone(), state)
            });
            let mut states: BTreeMap<_, _> = states.collect();
            // Animations that came with the recipe before this one leave with it.
            if recipe.parts.contains(&RecipePart::Motion) {
                for (key, then) in used.marks.iter().filter(|(key, _)| key.starts_with(MOTION)) {
                    if mark(node, &own, key).as_ref() == Some(then) {
                        states.entry(key.clone()).or_insert(RecipeState::Outdated);
                    }
                }
            }
            states
        };
        let mut asks = Vec::new();
        let mut write = BTreeSet::new();
        for (key, state) in &states {
            let write_it = match state {
                RecipeState::Current => false,
                RecipeState::Outdated => true,
                RecipeState::Changed if refresh => choice == Some(RecipeChoice::Replace),
                RecipeState::Changed | RecipeState::Conflict => {
                    if choice.is_none() {
                        asks.push(key.clone());
                    }
                    choice == Some(RecipeChoice::Replace)
                }
            };
            if write_it {
                write.insert(key.clone());
            }
        }
        let mut change = Change {
            commands: Vec::new(),
            asks,
        };
        if !change.asks.is_empty() {
            return Ok(change);
        }
        let mut patch = self.recipe_patch(node, &placed, &write)?;
        if write.is_empty() && again && used.marks == placed.marks {
            return Ok(change);
        }
        let used = json!({ "id": id, "marks": placed.marks });
        note_design_value(&mut patch, "recipe", used);
        change.commands.push(set_layer(layer, Value::Object(patch)));
        let parts = write.iter().filter_map(|key| RecipePart::of_key(key));
        let parts: Vec<_> = parts.collect();
        let mut pins = Vec::new();
        for path in placed.bindings.keys() {
            if parts.iter().any(|part| part.covers(path)) {
                pins.extend(self.pins(layer, path));
            }
        }
        if !pins.is_empty() {
            change.commands.insert(0, Command::DocumentScope);
            change.commands.extend(pins);
        }
        Ok(change)
    }

    /// The change that gives a layer some parts of a recipe.
    fn recipe_patch(
        &self,
        node: &Node,
        placed: &Placed,
        write: &BTreeSet<String>,
    ) -> Result<Patch, String> {
        let parts: BTreeSet<_> = write
            .iter()
            .filter_map(|key| RecipePart::of_key(key))
            .collect();
        let mut next = node.clone();
        let (space, wanted) = (
            node.appearance.color_space,
            placed.node.appearance.color_space,
        );
        // A layer has one color space, so what it keeps moves along and looks the same.
        let moves = !parts.is_empty() && space != wanted;
        if moves {
            next.convert_colors(wanted);
            next.appearance.color_space = wanted;
        }
        for part in &parts {
            part.copy(&placed.node, &mut next);
        }
        let read = |node: &Node| serde_json::to_value(node).map_err(|e| e.to_string());
        let (before, after) = (read(node)?, read(&next)?);
        let mut patch = Patch::new();
        let mut look = Patch::new();
        for part in RecipePart::ALL {
            let (own, fields) = part.fields();
            for field in own {
                if parts.contains(&part) || before[*field] != after[*field] {
                    patch.insert((*field).into(), after[*field].clone());
                }
            }
            for field in fields {
                let (before, after) = (&before["appearance"], &after["appearance"]);
                if parts.contains(&part) || before.get(*field) != after.get(*field) {
                    look.insert(
                        (*field).into(),
                        after.get(*field).cloned().unwrap_or_default(),
                    );
                }
            }
        }
        if moves {
            look.insert("color_space".into(), json!(wanted));
            if before["typography"] != after["typography"] {
                let spans = json!({ "spans": next.typography.spans });
                patch.insert("typography".into(), spans);
            }
        }
        if !look.is_empty() {
            patch.insert("appearance".into(), Value::Object(look));
        }
        let written = |path: &str| parts.iter().any(|part| part.covers(path));
        let own = node
            .design
            .bindings
            .keys()
            .filter(|path| written(path.as_str()));
        let mut bindings: Patch = own.map(|path| (path.clone(), Value::Null)).collect();
        for (path, name) in placed
            .bindings
            .iter()
            .filter(|(path, _)| written(path.as_str()))
        {
            bindings.insert(path.clone(), json!(name));
        }
        if !bindings.is_empty() {
            note_design_value(&mut patch, "bindings", Value::Object(bindings));
        }
        if parts.contains(&RecipePart::Effects) {
            if node.design.styles.contains_key(&StyleKind::Effects) {
                note_design_value(&mut patch, "styles", json!({ "effects": null }));
            }
            if node.design.local.contains_key(EFFECTS) {
                note_design_value(&mut patch, "local", json!({ EFFECTS: null }));
            }
        }
        let motion = write.iter().filter_map(|key| key.strip_prefix(MOTION));
        let motion: Patch = motion
            .map(|name| (name.to_owned(), json!(placed.node.design.motion.get(name))))
            .collect();
        if !motion.is_empty() {
            note_design_value(&mut patch, "motion", Value::Object(motion));
        }
        Ok(patch)
    }

    /// Layers forget the recipe they used and keep their look.
    pub fn detach_recipe(&self, layers: &[String]) -> Result<Vec<Command>, String> {
        let expanded = self.expanded()?;
        let mut commands = Vec::new();
        let mut pages = BTreeSet::new();
        for layer in layers {
            let node = expanded.nodes.get(layer);
            let node = node.ok_or_else(|| format!("There is no layer {layer}"))?;
            if node.design.recipe.is_some() {
                pages.insert(self.page_of(layer));
                commands.push(set_layer(layer, json!({ "design": { "recipe": null } })));
            }
        }
        if pages.len() > 1 {
            commands.insert(0, Command::DocumentScope);
        }
        Ok(commands)
    }

    /// Renames a recipe. Layers know it by its ID, so none of them change.
    pub fn rename_recipe(&self, wanted: &str, to: &str) -> Result<Vec<Command>, String> {
        let (id, recipe) = self.design.recipe(wanted)?;
        let to = to.trim();
        let mut others = self.design.recipes.iter().filter(|(other, _)| *other != id);
        if others.any(|(_, other)| other.name == to) {
            return Err(format!("There is already a recipe {to}"));
        }
        let recipe = Recipe {
            name: to.into(),
            ..recipe.clone()
        };
        Ok(vec![set_design(json!({ "recipes": { id: recipe } }))])
    }

    /// Deletes a recipe. The layers that used it keep their look.
    pub fn delete_recipe(&self, wanted: &str) -> Result<Vec<Command>, String> {
        let (id, _) = self.design.recipe(wanted)?;
        let mut commands = vec![Command::DocumentScope];
        commands.extend(self.detach_recipe(&self.recipe_uses(id)?)?);
        commands.push(set_design(json!({ "recipes": { id: null } })));
        Ok(commands)
    }

    fn recipe_layers(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for node in self.nodes.values() {
            worn(node, &node.id, &mut out);
        }
        out
    }

    /// The layers that used a recipe last. Instances follow their component, so they only count
    /// when they say so themselves.
    pub fn recipe_uses(&self, wanted: &str) -> Result<Vec<String>, String> {
        let (id, _) = self.design.recipe(wanted)?;
        let layers = self.recipe_layers().into_iter();
        let layers: BTreeSet<_> = layers
            .filter(|(_, own)| own == id)
            .map(|(layer, _)| layer)
            .collect();
        Ok(layers.into_iter().collect())
    }

    pub(crate) fn check_recipes(&self) -> Result<(), String> {
        let recipes = &self.design.recipes;
        if recipes.len() > MAX_RECIPES {
            return Err(format!("A document can have up to {MAX_RECIPES} recipes"));
        }
        let mut names = BTreeSet::new();
        for (id, recipe) in recipes {
            if !named(id) || !names.insert(recipe.name.as_str()) {
                return Err(format!(
                    "Recipe {} needs an ID and a name of its own",
                    recipe.name
                ));
            }
            recipe.check(self)?;
        }
        Ok(())
    }
}

/// The commands of a plan that leaves no question open.
fn settled((commands, clashes): (Vec<Command>, Vec<RecipeClash>)) -> Result<Vec<Command>, String> {
    if clashes.is_empty() {
        return Ok(commands);
    }
    let layers = clashes.iter();
    let layers = layers.map(|clash| format!("{} ({})", clash.name, clash.parts.join(", ")));
    Err(format!(
        "Choose whether to keep or replace what these layers have of their own: {}",
        layers.collect::<Vec<_>>().join(", ")
    ))
}

/// Sets a whole section of a patch's `design`.
fn note_design_value(patch: &mut Patch, section: &str, value: Value) {
    let design = patch.entry("design").or_insert_with(|| json!({}));
    if let Some(design) = design.as_object_mut() {
        design.insert(section.into(), value);
    }
}
