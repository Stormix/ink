//! Design edits expressed as ordinary commands, so they share conflicts, undo and agent access.

use super::styles::{lift, renamed, sets};
use super::*;
use crate::components::supersede;
use serde_json::json;

/// Commands for a component switch, with the names of overridden layers that found no match.
#[derive(Clone, Debug, Default)]
pub struct Swap {
    pub commands: Vec<Command>,
    pub lost: Vec<String>,
}

/// Where an override path of an instance leads, split at each instance it enters.
pub struct Trace<'a> {
    /// The first level is the instance the path belongs to.
    pub levels: Vec<Level>,
    /// The layer at the end, before what the instances around it change.
    pub node: &'a Node,
    /// Whether the end is a layer of a component, rather than of content an instance holds.
    pub stored: bool,
}

/// The part of a path inside one instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    /// The instance and the components it is built on, nearest first. An instance held as content
    /// has an empty ID here, because it is not a layer of the document.
    pub chain: Vec<String>,
    /// The component the instance names.
    pub master: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The deepest component layer the path reaches. The layers above it can be found again.
    Layer(String),
    /// Content an instance holds, which restructuring a component cannot move.
    Held {
        /// The holder and the instances between it and the owner of the path level.
        by: Vec<String>,
        /// The path as the holder sees it.
        path: String,
        /// The part of it that is below the replaced layer.
        segments: Vec<String>,
    },
}

/// Something to put into a slot.
#[derive(Clone, Debug)]
pub enum SlotContent {
    /// A new instance of a component.
    Component(String),
    /// Copies of layers in the document, each with where its box starts in a space they share.
    Layers(Vec<(String, Point)>),
}

#[derive(Clone, Debug)]
pub enum ThemeChange {
    /// Adds an axis or replaces its values.
    Axis {
        name: String,
        values: Vec<String>,
    },
    RemoveAxis {
        name: String,
    },
    RenameAxis {
        from: String,
        to: String,
    },
    RenameValue {
        axis: String,
        from: String,
        to: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ComponentHit {
    pub id: String,
    pub name: String,
    pub library: Option<String>,
    pub family: Option<String>,
}

/// A layer inside a component, with its path from the component's base.
pub(super) struct Part<'a> {
    pub(super) node: &'a Node,
    pub(super) path: Vec<&'a str>,
    /// The names along the path, counted among siblings that share one.
    place: Vec<(&'a str, usize)>,
}

fn object(fields: Value) -> Patch {
    match fields {
        Value::Object(map) => map,
        _ => Patch::new(),
    }
}

fn section_of<'a>(patch: &'a Patch, section: &str) -> Option<&'a Value> {
    patch.get("design")?.get(section)
}

/// Writes entries over others. Null for one stays, because it says that there is none.
fn settle(out: &mut Patch, entries: Option<&Value>) {
    if entries.is_some_and(Value::is_null) {
        out.clear();
    }
    for (key, value) in entries.and_then(Value::as_object).into_iter().flatten() {
        out.insert(key.clone(), value.clone());
    }
}

/// Leaves out layers that both versions of a component have.
fn unshared<'a, 'b>(
    mut old: Vec<Part<'a>>,
    mut new: Vec<Part<'b>>,
) -> (Vec<Part<'a>>, Vec<Part<'b>>) {
    let kinds = |parts: &[Part]| -> BTreeMap<String, Kind> {
        let kinds = parts
            .iter()
            .map(|part| (part.node.id.clone(), part.node.kind));
        kinds.collect()
    };
    let (was, is) = (kinds(&old), kinds(&new));
    old.retain(|part| is.get(&part.node.id) != Some(&part.node.kind));
    new.retain(|part| was.get(&part.node.id) != Some(&part.node.kind));
    (old, new)
}

/// Changes part of the document's design system, leaving the rest as it is.
pub fn set_design(change: Value) -> Command {
    Command::SetDocument {
        patch: object(json!({ "design": change })),
    }
}

/// Sets properties on a layer, including one inside an instance such as `card/title`.
pub fn set_layer(id: &str, fields: Value) -> Command {
    let patch = object(fields);
    match id.split_once('/') {
        Some((instance, target)) => Command::Override {
            id: instance.into(),
            target: target.into(),
            patch,
        },
        None => Command::Update {
            id: id.into(),
            patch,
        },
    }
}

fn below<'a>(path: &'a str, target: &str) -> Option<&'a str> {
    path.strip_prefix(target)?.strip_prefix('/')
}

fn split_instance(id: &str) -> Result<(&str, &str), String> {
    id.split_once('/')
        .ok_or_else(|| format!("{id} is not inside an instance"))
}

/// The top left corner of several places.
fn corner(places: impl Iterator<Item = Point>) -> Option<Point> {
    places.reduce(|a, b| Point {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
    })
}

/// An unused ID for a layer that content gains.
fn unused(nodes: &BTreeMap<String, Node>, wanted: &str) -> String {
    let mut base: String = wanted.chars().filter(|c| *c != '/').collect();
    while base.len() > 200 {
        base.pop();
    }
    let mut id = base.clone();
    let mut count = 2;
    while nodes.contains_key(&id) {
        id = format!("{base}-{count}");
        count += 1;
    }
    id
}

impl Replacement {
    fn remove(&mut self, id: &str) {
        self.roots.retain(|root| root != id);
        let mut stack = vec![id.to_owned()];
        while let Some(id) = stack.pop() {
            if let Some(node) = self.nodes.remove(&id) {
                stack.extend(node.children);
            }
        }
    }
}

impl VariantFamily {
    /// What a variant is called in lists: its values, such as `Hover, Large`.
    pub fn label(&self, component: &str) -> Option<String> {
        let values = self.variants.get(component)?;
        let named = self.properties.iter();
        let shown: Vec<&str> = named
            .filter_map(|property| Some(values.get(&property.name)?.as_str()))
            .collect();
        (!shown.is_empty()).then(|| shown.join(", "))
    }

    /// The variant with this value that shares the most other values with `current`.
    pub fn switch(&self, current: &str, property: &str, value: &str) -> Option<&str> {
        let from = self.variants.get(current);
        self.variants
            .iter()
            .filter(|(_, choice)| choice.get(property).is_some_and(|v| v == value))
            .max_by_key(|(id, choice)| {
                let shared = choice
                    .iter()
                    .filter(|(name, value)| from.and_then(|from| from.get(*name)) == Some(value))
                    .count();
                (shared, std::cmp::Reverse(*id))
            })
            .map(|(id, _)| id.as_str())
    }

    /// Reads properties out of component names, such as `Button/Primary/Large` or
    /// `State=Hover, Size=Large`.
    pub fn from_names(name: &str, components: &[(String, String)]) -> Self {
        let pairs = |name: &str| -> Option<Vec<(String, String)>> {
            let name = name.rsplit('/').next().unwrap_or(name);
            name.split(',')
                .map(|part| {
                    let (key, value) = part.split_once('=')?;
                    let (key, value) = (key.trim(), value.trim());
                    (!key.is_empty() && !value.is_empty())
                        .then(|| (key.to_owned(), value.to_owned()))
                })
                .collect()
        };
        let split: Vec<Vec<&str>> = components
            .iter()
            .map(|(_, name)| name.split('/').map(str::trim).collect())
            .collect();
        let shared = split.first().map_or(0, |first| {
            (0..first.len())
                .take_while(|&i| split.iter().all(|parts| parts.get(i) == Some(&first[i])))
                .count()
        });
        let depth = split.first().map_or(0, Vec::len);
        let level = depth > shared && split.iter().all(|parts| parts.len() == depth);
        let named: Option<Vec<_>> = components.iter().map(|(_, name)| pairs(name)).collect();

        let mut family = Self {
            name: name.into(),
            ..Self::default()
        };
        for (index, (id, full)) in components.iter().enumerate() {
            let choices = if let Some(named) = &named {
                named[index].clone()
            } else if level {
                split[index][shared..]
                    .iter()
                    .enumerate()
                    .map(|(i, value)| {
                        let label = match (depth - shared, i) {
                            (1, _) => "Variant".into(),
                            _ => format!("Property {}", i + 1),
                        };
                        (label, (*value).to_owned())
                    })
                    .collect()
            } else {
                vec![("Variant".into(), full.clone())]
            };
            for (property, value) in &choices {
                let value = if value.is_empty() { full } else { value };
                let slot = match family.properties.iter().position(|p| p.name == *property) {
                    Some(at) => &mut family.properties[at],
                    None => {
                        family.properties.push(VariantProperty {
                            name: property.clone(),
                            values: Vec::new(),
                        });
                        family.properties.last_mut().expect("just added")
                    }
                };
                if !slot.values.contains(value) {
                    slot.values.push(value.clone());
                }
                family
                    .variants
                    .entry(id.clone())
                    .or_default()
                    .insert(property.clone(), value.clone());
            }
        }
        family
    }
}

impl Document {
    // Components

    pub fn family_of(&self, component: &str) -> Option<(&str, &VariantFamily)> {
        self.design
            .families
            .iter()
            .find(|(_, family)| family.variants.contains_key(component))
            .map(|(id, family)| (id.as_str(), family))
    }

    pub fn library_of(&self, component: &str) -> Option<(&str, &LibraryLink)> {
        self.design
            .libraries
            .iter()
            .find(|(_, link)| link.components.contains_key(component))
            .map(|(id, link)| (id.as_str(), link))
    }

    /// Components whose name, family or library contains every word of the query.
    pub fn search_components(&self, query: &str) -> Vec<ComponentHit> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<(bool, ComponentHit)> = self
            .nodes
            .values()
            .filter(|node| node.component)
            .filter_map(|node| {
                let library = self.library_of(&node.id).map(|(_, link)| link.name.clone());
                let family = self.family_of(&node.id).map(|(_, f)| f.name.clone());
                let name = node.name.to_lowercase();
                let text = [Some(&node.name), family.as_ref(), library.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(|part| part.to_lowercase())
                    .collect::<Vec<_>>()
                    .join("\n");
                let leads = words
                    .first()
                    .is_none_or(|word| name.starts_with(word.as_str()));
                words
                    .iter()
                    .all(|word| text.contains(word.as_str()))
                    .then(|| {
                        let hit = ComponentHit {
                            id: node.id.clone(),
                            name: node.name.clone(),
                            library,
                            family,
                        };
                        (leads, hit)
                    })
            })
            .collect();
        hits.sort_by_cached_key(|(leads, hit)| {
            (
                !*leads,
                hit.library.clone(),
                hit.name.to_lowercase(),
                hit.id.clone(),
            )
        });
        hits.into_iter().map(|(_, hit)| hit).collect()
    }

    /// An instance that refers straight to the layer its component chain ends at.
    pub fn flattened(&self, instance: &Node) -> Result<Node, String> {
        self.flattened_to(instance, |_| false)
    }

    /// The same, but it stops at the first component that `last` picks.
    pub(crate) fn flattened_to(
        &self,
        instance: &Node,
        last: impl Fn(&str) -> bool,
    ) -> Result<Node, String> {
        let (mut chain, mut base) = self.component_chain(instance)?;
        let picked = |level: &&Node| level.master.as_deref().is_some_and(&last);
        if let Some(at) = chain.iter().position(picked) {
            base = chain.get(at + 1).copied().unwrap_or(base);
            chain.truncate(at + 1);
        }
        if chain.len() <= 1 {
            return Ok(instance.clone());
        }
        let mut out = instance.clone();
        out.master = Some(base.id.clone());
        out.overrides.clear();
        out.design = NodeDesign::default();
        let mut root = Patch::new();
        let mut component: Option<&Node> = None;
        for level in chain.iter().rev() {
            if let Some(component) = component.replace(level) {
                fit_states(out.design.prototype.iter_mut(), component, level);
                let said = root
                    .get_mut("design")
                    .and_then(|design| design.get_mut("prototype")?.as_object_mut());
                if let Some(said) = said {
                    fit_states(said.iter_mut(), component, level);
                }
            }
            if let Some(opacity) = root.get("opacity").and_then(Value::as_f64) {
                root.insert("opacity".into(), json!(opacity as f32 * level.opacity));
            } else if !std::ptr::eq(*level, instance) {
                out.opacity *= level.opacity;
            }
            out.design.bindings.extend(level.design.bindings.clone());
            out.design.theme.extend(level.design.theme.clone());
            out.design.styles.extend(level.design.styles.clone());
            out.design.local.extend(level.design.local.clone());
            let interactions = level.design.interactions.clone();
            out.design.interactions.extend(interactions);
            out.design.prototype.extend(level.design.prototype.clone());
            out.design.motion.extend(level.design.motion.clone());
            if level.design.recipe.is_some() {
                out.design.recipe.clone_from(&level.design.recipe);
            }
            supersede(
                &level.design.replacements,
                &mut out.overrides,
                &mut out.design.replacements,
            );
            out.design
                .replacements
                .extend(level.design.replacements.clone());
            for (target, patch) in &level.overrides {
                if Some(target) == level.master.as_ref() {
                    merge_patch(&mut root, patch);
                } else {
                    merge_patch(out.overrides.entry(target.clone()).or_default(), patch);
                }
            }
        }
        if root.contains_key("opacity") {
            out.opacity = 1.;
        }
        if !root.is_empty() {
            out.overrides.insert(base.id.clone(), root);
        }
        Ok(out)
    }

    /// The stored layer behind an ID, with what outer instances say folded into it when it is an
    /// instance itself.
    pub fn nested(&self, id: &str) -> Result<Node, String> {
        let missing = || format!("There is no layer {id}");
        let Some((root, target)) = id.split_once('/') else {
            return self.nodes.get(id).cloned().ok_or_else(missing);
        };
        let mut owner = self.flattened(self.nodes.get(root).ok_or_else(missing)?)?;
        let mut path = String::new();
        let mut pool: Option<Replacement> = None;
        let mut found = None;
        for segment in target.split('/') {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(segment);
            let content = owner.design.replacements.get(&path).cloned();
            let node = match content {
                Some(content) if content.whole => {
                    let node = content.roots.first().and_then(|id| content.nodes.get(id));
                    let node = node.cloned().ok_or_else(missing)?;
                    pool = Some(content);
                    node
                }
                content => {
                    let node = match &pool {
                        Some(pool) => pool.nodes.get(segment),
                        None => self.nodes.get(segment),
                    };
                    let node = node.cloned().ok_or_else(missing)?;
                    if content.is_some() {
                        pool = content;
                    }
                    node
                }
            };
            if node.kind == Kind::Instance {
                let mut inner = node.clone();
                inner.fold(&owner, &path)?;
                found = Some(inner.clone());
                owner = self.flattened(&inner)?;
                path.clear();
                pool = None;
            } else {
                found = Some(node);
            }
        }
        found.ok_or_else(missing)
    }

    fn component(&self, id: &str) -> Result<&Node, String> {
        self.nodes
            .get(id)
            .filter(|node| node.component)
            .ok_or_else(|| format!("{id} is not a component"))
    }

    fn instance_of(&self, master: &str, id: String) -> Result<Node, String> {
        let source = self.component(master)?;
        Ok(Node {
            id,
            name: source.name.clone(),
            kind: Kind::Instance,
            master: Some(master.into()),
            width: source.width,
            height: source.height,
            width_mode: source.width_mode,
            height_mode: source.height_mode,
            ..Node::default()
        })
    }

    /// Every layer below a component's base, outer layers first.
    pub(super) fn parts<'a>(&'a self, base: &'a Node) -> Vec<Part<'a>> {
        let mut parts: Vec<Part> = Vec::new();
        let mut stack = vec![(base, Vec::new(), Vec::new())];
        while let Some((node, path, place)) = stack.pop() {
            let mut inside = Vec::new();
            let mut named: BTreeMap<&str, usize> = BTreeMap::new();
            for child in node.children.iter().filter_map(|id| self.nodes.get(id)) {
                let count = named.entry(child.name.as_str()).or_default();
                let ordinal = *count;
                *count += 1;
                let (mut path, mut place) = (path.clone(), place.clone());
                path.push(child.id.as_str());
                place.push((child.name.as_str(), ordinal));
                inside.push((child, path, place));
            }
            stack.extend(inside.into_iter().rev());
            if !path.is_empty() {
                parts.push(Part { node, path, place });
            }
        }
        parts
    }

    /// The layer that plays the same part in another version of a component: the same ID, the
    /// same names around it, or the only one like it.
    pub(super) fn counterpart<'a>(
        &self,
        base: &Node,
        id: &str,
        to: &'a Document,
        into: &'a Node,
    ) -> Option<Vec<&'a str>> {
        let (old, new) = (self.parts(base), to.parts(into));
        if let Some(part) = new.iter().find(|part| part.node.id == id) {
            let from = self.nodes.get(id)?;
            return (part.node.kind == from.kind).then(|| part.path.clone());
        }
        let (old, new) = unshared(old, new);
        let from = old.iter().position(|part| part.node.id == id)?;
        Some(self.alike(&old, from, to, &new)?.path.clone())
    }

    /// The one of `new` that plays the part of `old[from]`, when no layer is in both.
    fn alike<'n, 'a>(
        &self,
        old: &[Part],
        from: usize,
        to: &Document,
        new: &'n [Part<'a>],
    ) -> Option<&'n Part<'a>> {
        let (before, rest) = old.split_at(from);
        let (from, after) = rest.split_first()?;
        let others = || before.iter().chain(after);
        let new = || new.iter().filter(|part| part.node.kind == from.node.kind);
        if let Some(part) = new().find(|part| part.place == from.place) {
            return Some(part);
        }
        let family = |doc: &Document, node: &Node| {
            let master = node.master.as_deref()?;
            let family = doc.family_of(master).map(|(family, _)| family);
            Some(family.unwrap_or(master).to_owned())
        };
        let kin = family(self, from.node);
        let mut named = new().filter(|part| part.node.name == from.node.name);
        match (named.next(), named.next()) {
            (Some(part), None) => {
                let rivals = |part: &Part| {
                    part.node.kind == from.node.kind && part.node.name == from.node.name
                };
                (!others().any(rivals)).then_some(part)
            }
            (None, _) if kin.is_some() => {
                let mut related = new().filter(|part| family(to, part.node) == kin);
                let rivals = |part: &Part| family(self, part.node) == kin;
                let part = related.next().filter(|_| !others().any(rivals));
                part.filter(|_| related.next().is_none())
            }
            _ => None,
        }
    }

    /// The layers of one component that play the same part in another, as paths in both.
    pub(crate) fn counterparts(&self, base: &Node, into: &Node) -> Vec<(Vec<String>, Vec<String>)> {
        let owned = |path: &[&str]| path.iter().map(|id| (*id).to_owned()).collect();
        let (old, new) = (self.parts(base), self.parts(into));
        let mut found = Vec::new();
        let ids = new.iter().map(|part| (part.node.id.as_str(), part));
        let here: BTreeMap<&str, &Part> = ids.collect();
        for part in &old {
            if let Some(same) = here.get(part.node.id.as_str())
                && same.node.kind == part.node.kind
            {
                found.push((owned(&part.path), owned(&same.path)));
            }
        }
        let (old, new) = unshared(old, new);
        let places: BTreeMap<_, _> = new.iter().map(|part| (&part.place, part)).collect();
        for (at, part) in old.iter().enumerate() {
            let placed = places.get(&part.place).copied();
            let placed = placed.filter(|other| other.node.kind == part.node.kind);
            if let Some(other) = placed.or_else(|| self.alike(&old, at, self, &new)) {
                found.push((owned(&part.path), owned(&other.path)));
            }
        }
        found
    }

    /// Where an override path of an instance leads once the instance is of `master` in `to`,
    /// which is another version of this document or the document itself.
    pub(super) fn carried(
        &self,
        instance: &Node,
        path: &str,
        to: &Document,
        master: &str,
    ) -> Option<String> {
        let trace = self.trace(instance, path)?;
        // Most paths stay as they are, and looking for a counterpart reads whole components.
        let stays = |now: Trace| now.levels == trace.levels && now.node.kind == trace.node.kind;
        if to.trace(instance, path).is_some_and(stays) && instance.master.as_deref() == Some(master)
        {
            return Some(path.into());
        }
        let mut into = to.component_base(master)?;
        let mut out: Vec<String> = Vec::new();
        let mut levels = trace.levels.iter().peekable();
        while let Some(level) = levels.next() {
            let base = self.component_base(&level.master)?;
            let mut tip = None;
            for step in &level.steps {
                match step {
                    Step::Layer(id) => {
                        let path = self.counterpart(base, id, to, into)?;
                        tip = path.last().and_then(|id| to.nodes.get(*id));
                        out.extend(path.into_iter().map(str::to_owned));
                    }
                    Step::Held { segments, .. } => {
                        tip = None;
                        out.extend(segments.iter().cloned());
                    }
                }
            }
            if let Some(next) = levels.peek() {
                let master = tip.and_then(|node| node.master.as_ref());
                into = to.component_base(master.unwrap_or(&next.master))?;
            }
        }
        Some(out.join("/"))
    }

    /// What a layer names in one section of its `design`, wherever that was set.
    fn settled(&self, node: &Node, section: &str) -> Patch {
        let mut out = self.said(node, section);
        out.retain(|_, value| !value.is_null());
        out
    }

    /// `settled` with null for what an instance took away.
    pub(crate) fn said(&self, node: &Node, section: &str) -> Patch {
        let mut out = Patch::new();
        let (chain, base) = self.component_chain(node).unwrap_or((Vec::new(), node));
        let mut component: Option<&Node> = None;
        for level in std::iter::once(base).chain(chain.into_iter().rev()) {
            if let Some(component) = component.replace(level).filter(|_| section == "prototype") {
                fit_states(out.iter_mut(), component, level);
            }
            settle(&mut out, json!(level.design).get(section));
            let root = level.master.as_ref().and_then(|id| level.overrides.get(id));
            settle(&mut out, root.and_then(|patch| section_of(patch, section)));
        }
        out
    }

    /// Gives an instance that shows another variant for a moment what it does at rest, wherever
    /// that variant says nothing itself. A button keeps its click while the pointer is over it.
    /// Returns what the variant does say.
    pub(crate) fn lend(&self, rest: &Node, brief: &mut Node) -> Patch {
        const SECTION: &str = "interactions";
        // Not what the instance says, which can be part of another variant that is held around it.
        let shown = brief.master.as_ref().and_then(|id| self.nodes.get(id));
        let own = shown.map_or_else(Patch::new, |shown| self.said(shown, SECTION));
        let missing = self.settled(rest, SECTION).into_iter();
        let missing = missing.filter(|(key, _)| !own.contains_key(key)).collect();
        if let Some(master) = brief.master.clone() {
            let settings = shown.map_or_else(Patch::new, |shown| self.said(shown, "prototype"));
            let more = self.settled(rest, "prototype").into_iter();
            let more = more.filter(|(key, _)| !settings.contains_key(key)).collect();
            let patch = brief.overrides.entry(master).or_default();
            note_design(patch, SECTION, missing);
            note_design(patch, "prototype", more);
        }
        own
    }

    /// The properties of a layer that a style sets.
    fn styled_paths(&self, node: &Node) -> BTreeSet<&'static str> {
        let styles = self.settled(node, "styles");
        let local = self.settled(node, "local");
        StyleKind::ALL
            .into_iter()
            .filter(|kind| {
                let key = json!(kind);
                key.as_str().is_some_and(|key| styles.contains_key(key))
            })
            .flat_map(|kind| kind.properties().iter().copied())
            .filter(|path| local.get(*path) != Some(&json!(true)))
            .collect()
    }

    /// Keeps a value set by hand in front of variables and styles its layer did not follow before.
    fn pinned(&self, patch: &Patch, before: &Node, to: &Document, after: &Node) -> Patch {
        let mut patch = patch.clone();
        let old = self.settled(before, "bindings");
        let bound = to.settled(after, "bindings").into_iter();
        let bound = bound
            .map(|(path, _)| path)
            .filter(|path| !old.contains_key(path) && sets(&patch, path))
            .map(|path| (path, Value::Null))
            .collect();
        let old = self.styled_paths(before);
        let styled = to.styled_paths(after).into_iter();
        let styled = styled
            .filter(|path| !old.contains(path) && sets(&patch, path))
            .map(|path| (path.to_owned(), json!(true)))
            .collect();
        note_design(&mut patch, "bindings", bound);
        note_design(&mut patch, "local", styled);
        patch
    }

    fn last_name(&self, path: &str) -> String {
        let last = path.rsplit('/').next().unwrap_or(path);
        self.nodes
            .get(last)
            .map_or_else(|| last.to_owned(), |node| node.name.clone())
    }

    pub(crate) fn retargeted(
        &self,
        instance: &Node,
        master: &str,
    ) -> Result<(Node, Vec<String>), String> {
        let new = self.component(master)?;
        let old_id = instance
            .master
            .as_deref()
            .ok_or_else(|| format!("{} is not an instance", instance.id))?;
        let old = self.component(old_id)?;
        let mut out = instance.clone();
        out.master = Some(master.into());
        if instance.name == old.name {
            out.name.clone_from(&new.name);
        }
        if (instance.width, instance.width_mode) == (old.width, old.width_mode) {
            (out.width, out.width_mode) = (new.width, new.width_mode);
        }
        if (instance.height, instance.height_mode) == (old.height, old.height_mode) {
            (out.height, out.height_mode) = (new.height, new.height_mode);
        }
        let mut lost = Vec::new();
        out.overrides.clear();
        out.design.replacements.clear();
        // Outer content comes first, because the content inside it is only found through it.
        for (path, content) in &instance.design.replacements {
            let to = self.carried(instance, path, self, master);
            match to.filter(|to| self.trace(&out, to).is_some()) {
                Some(to) => {
                    out.design.replacements.insert(to, content.clone());
                }
                None => lost.push(self.last_name(path)),
            }
        }
        for (path, patch) in &instance.overrides {
            if path == old_id {
                let mut patch = patch.clone();
                for field in ["path", "view_box", "even_odd"] {
                    patch.remove(field);
                }
                if !patch.is_empty() {
                    let patch = self.pinned(&patch, old, self, new);
                    out.overrides.insert(master.into(), patch);
                }
                continue;
            }
            let to = self.carried(instance, path, self, master);
            let ends = to.and_then(|to| {
                let before = self.trace(instance, path)?.node;
                let patch = self.pinned(patch, before, self, self.trace(&out, &to)?.node);
                Some((to, patch))
            });
            match ends {
                Some((to, patch)) => {
                    out.overrides.insert(to, patch);
                }
                None => lost.push(self.last_name(path)),
            }
        }
        lost.sort();
        lost.dedup();
        Ok((out, lost))
    }

    /// An instance with every path in it, and in instances it holds, changed to where the same
    /// layers are in another version of the document. Names the layers without a counterpart.
    pub(super) fn refitted(&self, node: &Node, to: &Document, lost: &mut Vec<String>) -> Node {
        let mut out = node.clone();
        for content in out.design.replacements.values_mut() {
            for inner in content.nodes.values_mut() {
                *inner = self.refitted(inner, to, lost);
            }
        }
        let Some(master) = &node.master else {
            return out;
        };
        let contents = std::mem::take(&mut out.design.replacements);
        for (path, content) in contents {
            let next = self.carried(node, &path, to, master);
            match next.filter(|next| to.trace(&out, next).is_some()) {
                Some(next) => {
                    out.design.replacements.insert(next, content);
                }
                None => lost.push(self.last_name(&path)),
            }
        }
        for (path, patch) in std::mem::take(&mut out.overrides) {
            let ends = if path == *master {
                let ends = self.nodes.get(master).zip(to.nodes.get(master));
                ends.map(|(before, after)| (path.clone(), self.pinned(&patch, before, to, after)))
            } else {
                self.carried(node, &path, to, master).and_then(|next| {
                    let before = self.trace(node, &path)?.node;
                    let patch = self.pinned(&patch, before, to, to.trace(&out, &next)?.node);
                    Some((next, patch))
                })
            };
            match ends {
                Some((next, patch)) => {
                    out.overrides.insert(next, patch);
                }
                None => lost.push(self.last_name(&path)),
            }
        }
        out
    }

    /// Whether an instance, or one it holds, says something about a layer that `changed` names, or
    /// about a layer inside an instance it names.
    pub(super) fn passes(&self, node: &Node, changed: &dyn Fn(&str) -> bool) -> bool {
        let contents = &node.design.replacements;
        let through = |path: &String| {
            let trace = self.trace(node, path);
            trace.iter().flat_map(|trace| &trace.levels).any(|level| {
                level.chain.iter().any(|id| changed(id))
                    || level
                        .steps
                        .iter()
                        .any(|step| matches!(step, Step::Layer(id) if changed(id)))
            })
        };
        node.master.is_some() && node.overrides.keys().chain(contents.keys()).any(through)
            || contents
                .values()
                .flat_map(|content| content.nodes.values())
                .any(|inner| self.passes(inner, changed))
    }

    /// The layers that a component switch changes, and the names of overridden layers without a
    /// counterpart.
    fn switched(&self, id: &str, master: &str) -> Result<(Vec<Node>, Vec<String>), String> {
        let instance = self
            .nodes
            .get(id)
            .ok_or_else(|| format!("There is no layer {id}"))?;
        let (node, mut lost) = self.retargeted(instance, master)?;
        // Instances of the component around this one can override layers inside it too.
        let around: Vec<&Node> = self
            .nodes
            .values()
            .filter(|other| other.id != id && self.passes(other, &|layer| layer == id))
            .collect();
        if around.is_empty() {
            return Ok((vec![node], lost));
        }
        let mut to = self.clone();
        to.nodes.insert(id.into(), node.clone());
        let mut changed: Vec<Node> = around
            .into_iter()
            .map(|other| self.refitted(other, &to, &mut lost))
            .collect();
        changed.push(node);
        lost.sort();
        lost.dedup();
        Ok((changed, lost))
    }

    /// Points an instance at another component, keeping overrides on layers both of them have.
    pub fn swap_master(&mut self, id: &str, master: &str) -> Result<(), String> {
        let (changed, _) = self.switched(id, master)?;
        for node in changed {
            self.nodes.insert(node.id.clone(), node);
        }
        Ok(())
    }

    /// Switches an instance, or any layer inside one, to a component.
    pub fn swap_layer(&self, id: &str, master: &str) -> Result<Swap, String> {
        self.component(master)?;
        let raw = self.nested(id)?;
        let (mut node, lost) = if raw.kind == Kind::Instance {
            self.retargeted(&raw, master)?
        } else {
            let mut node = self.instance_of(master, raw.id.clone())?;
            node.x = raw.x;
            node.y = raw.y;
            node.flow = raw.flow;
            (node, Vec::new())
        };
        if !id.contains('/') {
            if raw.kind != Kind::Instance {
                return Err(format!("{id} is not an instance"));
            }
            let (_, lost) = self.switched(id, master)?;
            let command = Command::SwapComponent {
                id: id.into(),
                master: master.into(),
            };
            return Ok(Swap {
                commands: vec![command],
                lost,
            });
        }
        node.component = false;
        node.page_id = DEFAULT_PAGE.into();
        let content = Replacement {
            whole: true,
            roots: vec![node.id.clone()],
            nodes: BTreeMap::from([(node.id.clone(), node)]),
        };
        Ok(Swap {
            commands: self.replace(id, Some(content))?,
            lost,
        })
    }

    /// Puts a copy of a layer and everything in it where a layer inside an instance is.
    pub fn replace_layer(&self, id: &str, source: &str) -> Result<Vec<Command>, String> {
        let target = self.nested(id)?;
        let (roots, mut nodes) = self.copy_layers(&[source.to_owned()], &BTreeMap::new())?;
        let root = roots
            .first()
            .and_then(|root| nodes.get_mut(root))
            .ok_or("There is nothing to copy")?;
        root.move_to(Point {
            x: target.x,
            y: target.y,
        });
        let content = Replacement {
            whole: true,
            roots,
            nodes,
        };
        self.replace(id, Some(content))
    }

    fn copy_layers(
        &self,
        ids: &[String],
        taken: &BTreeMap<String, Node>,
    ) -> Result<(Vec<String>, BTreeMap<String, Node>), String> {
        let mut nodes = taken.clone();
        let mut names = BTreeMap::new();
        let mut order = Vec::new();
        let mut stack: Vec<&str> = ids.iter().map(String::as_str).collect();
        while let Some(id) = stack.pop() {
            let node = self
                .nodes
                .get(id)
                .ok_or_else(|| format!("There is no layer {id}"))?;
            let copy = unused(&nodes, id);
            nodes.insert(
                copy.clone(),
                Node {
                    id: copy.clone(),
                    component: false,
                    page_id: DEFAULT_PAGE.into(),
                    ..node.clone()
                },
            );
            names.insert(id, copy);
            order.push(id);
            stack.extend(node.children.iter().map(String::as_str));
        }
        for id in order {
            if let Some(node) = nodes.get_mut(&names[id]) {
                for child in &mut node.children {
                    child.clone_from(&names[child.as_str()]);
                }
            }
        }
        let roots = ids.iter().map(|id| names[id.as_str()].clone()).collect();
        Ok((roots, nodes))
    }

    /// Commands that set or remove replaced content and clear what applied to the old one.
    fn replace(&self, id: &str, content: Option<Replacement>) -> Result<Vec<Command>, String> {
        let (instance, target) = split_instance(id)?;
        let owner = self
            .nodes
            .get(instance)
            .ok_or_else(|| format!("There is no layer {instance}"))?;
        let previous = owner.design.replacements.get(target);
        let whole = content
            .as_ref()
            .or(previous)
            .is_some_and(|content| content.whole);
        let mut commands: Vec<Command> = owner
            .overrides
            .keys()
            .filter(|key| below(key, target).is_some() || (whole && *key == target))
            .map(|key| Command::Reset {
                id: instance.into(),
                target: Some(key.clone()),
            })
            .collect();
        let mut changes = Patch::new();
        for key in owner.design.replacements.keys() {
            if below(key, target).is_some() {
                changes.insert(key.clone(), Value::Null);
            }
        }
        changes.insert(target.into(), json!(content));
        commands.push(set_layer(
            instance,
            json!({ "design": { "replacements": changes } }),
        ));
        Ok(commands)
    }

    /// Puts back what the component has where an instance replaced a layer or filled a slot.
    pub fn restore_content(&self, id: &str) -> Result<Vec<Command>, String> {
        self.replace(id, None)
    }

    fn slot_content(&self, id: &str) -> Result<Option<Replacement>, String> {
        let expanded = self.expanded()?;
        let node = expanded
            .nodes
            .get(id)
            .ok_or_else(|| format!("There is no layer {id}"))?;
        if !matches!(node.kind, Kind::Frame | Kind::Group) {
            return Err(format!("{} cannot hold layers", node.name));
        }
        Ok(node
            .design
            .replacements
            .get("")
            .filter(|content| !content.whole)
            .cloned())
    }

    /// Adds to a slot of an instance. The first addition replaces the component's placeholder.
    ///
    /// What is added starts where the slot's content does now. Layers keep their places relative to
    /// one another.
    pub fn fill_slot(&self, id: &str, content: &SlotContent) -> Result<Vec<Command>, String> {
        let current = self.slot_content(id)?;
        let first = current.is_none();
        let mut next = current.unwrap_or_default();
        let expanded = self.expanded()?;
        let inside = expanded.nodes[id].children.iter();
        let inside = inside.filter_map(|child| expanded.nodes.get(child));
        let start = corner(inside.map(|node| Point {
            x: node.x,
            y: node.y,
        }))
        .unwrap_or_default();
        match content {
            SlotContent::Component(master) => {
                let mut node = self.instance_of(master, unused(&next.nodes, master))?;
                (node.x, node.y) = (start.x, start.y);
                next.roots.push(node.id.clone());
                next.nodes.insert(node.id.clone(), node);
            }
            SlotContent::Layers(layers) => {
                let ids: Vec<String> = layers.iter().map(|(id, _)| id.clone()).collect();
                let (roots, nodes) = self.copy_layers(&ids, &next.nodes)?;
                next.nodes = nodes;
                let from = corner(layers.iter().map(|(_, at)| *at)).unwrap_or_default();
                for (root, (_, at)) in roots.iter().zip(layers) {
                    if let Some(node) = next.nodes.get_mut(root) {
                        node.move_to(Point {
                            x: start.x + at.x - from.x,
                            y: start.y + at.y - from.y,
                        });
                    }
                }
                next.roots.extend(roots);
            }
        }
        if first {
            return self.replace(id, Some(next));
        }
        self.write_slot(id, &next, &[])
    }

    fn write_slot(
        &self,
        id: &str,
        content: &Replacement,
        dropped: &[String],
    ) -> Result<Vec<Command>, String> {
        let (instance, target) = split_instance(id)?;
        let mut changes = Patch::new();
        changes.insert(target.into(), json!(content));
        let owner = self
            .nodes
            .get(instance)
            .ok_or_else(|| format!("There is no layer {instance}"))?;
        let gone = |key: &str| {
            dropped
                .iter()
                .any(|path| key == path || below(key, path).is_some())
        };
        for key in owner.design.replacements.keys().filter(|key| gone(key)) {
            changes.insert(key.clone(), Value::Null);
        }
        let mut commands: Vec<Command> = owner
            .overrides
            .keys()
            .filter(|key| gone(key))
            .map(|key| Command::Reset {
                id: instance.into(),
                target: Some(key.clone()),
            })
            .collect();
        commands.push(set_layer(
            instance,
            json!({ "design": { "replacements": changes } }),
        ));
        Ok(commands)
    }

    /// Takes a layer out of a filled slot. `id` is the layer, such as `card/actions/button`.
    pub fn remove_from_slot(&self, id: &str) -> Result<Vec<Command>, String> {
        let (slot, child) = id.rsplit_once('/').ok_or("Choose a layer in a slot")?;
        let mut content = self
            .slot_content(slot)?
            .ok_or("The slot still has its component's content")?;
        content.remove(child);
        let (_, target) = split_instance(id)?;
        self.write_slot(slot, &content, &[target.to_owned()])
    }

    pub fn move_in_slot(&self, id: &str, by: isize) -> Result<Vec<Command>, String> {
        let (slot, child) = id.rsplit_once('/').ok_or("Choose a layer in a slot")?;
        let mut content = self
            .slot_content(slot)?
            .ok_or("The slot still has its component's content")?;
        let at = content
            .roots
            .iter()
            .position(|root| root == child)
            .ok_or("The layer is not in this slot")?;
        let to = at.saturating_add_signed(by).min(content.roots.len() - 1);
        let child = content.roots.remove(at);
        content.roots.insert(to, child);
        self.write_slot(slot, &content, &[])
    }

    /// Slots of an instance, or of the instance a layer is in: ID, slot and whether it is filled.
    pub fn slots(&self, expanded: &Document, id: &str) -> Vec<(String, ComponentSlot, bool)> {
        let mut found = Vec::new();
        let mut stack = vec![id.to_owned()];
        while let Some(id) = stack.pop() {
            let Some(node) = expanded.nodes.get(&id) else {
                continue;
            };
            if id.contains('/')
                && let Some(slot) = &node.design.slot
            {
                let filled = node.design.replacements.contains_key("");
                found.push((id, slot.clone(), filled));
            }
            stack.extend(node.children.iter().rev().cloned());
        }
        found
    }

    /// Turns a component back into an ordinary layer. Its instances become ordinary layers too.
    pub fn unmake_component(&self, id: &str) -> Result<Vec<Command>, String> {
        let offered = self.component(id)?.design.properties.keys();
        let offered: Patch = offered.map(|name| (name.clone(), Value::Null)).collect();
        let mut commands = vec![Command::DocumentScope];
        if !offered.is_empty() {
            let change = json!({ "design": { "properties": offered } });
            commands.push(set_layer(id, change));
        }
        for node in self.nodes.values() {
            if node.master.as_deref() == Some(id) {
                commands.push(Command::Detach {
                    id: node.id.clone(),
                });
            }
            let held = node.design.replacements.values();
            if held
                .flat_map(|content| content.nodes.values())
                .any(|inner| inner.master.as_deref() == Some(id))
            {
                return Err(format!(
                    "{} uses this component in replaced content. Restore that content first",
                    node.name
                ));
            }
        }
        commands.push(Command::UnmakeComponent { id: id.into() });
        commands.push(set_design(self.without_variant(id)));
        Ok(commands)
    }

    /// The change to families that forgets a component.
    fn without_variant(&self, id: &str) -> Value {
        let Some((key, family)) = self.family_of(id) else {
            return json!({});
        };
        let mut family = family.clone();
        family.variants.remove(id);
        let family = (family.variants.len() > 1).then_some(family);
        json!({ "families": { key: family } })
    }

    /// Groups components into a family, reading properties from their names.
    pub fn make_family(&self, id: &str, components: &[String]) -> Result<Vec<Command>, String> {
        if components.len() < 2 {
            return Err("Choose at least two components".into());
        }
        let mut named = Vec::new();
        for component in components {
            if let Some((_, family)) = self.family_of(component) {
                return Err(format!("{component} is already part of {}", family.name));
            }
            let node = self.component(component)?;
            named.push((component.clone(), node.name.clone()));
        }
        let first = &named[0].1;
        let name = match first.split_once('/') {
            Some((name, _)) => name.trim(),
            None => first.split(" State=").next().unwrap_or(first).trim(),
        };
        let family = VariantFamily::from_names(name, &named);
        Ok(vec![set_design(json!({ "families": { id: family } }))])
    }

    // Variables

    /// Makes a property follow a variable, or keeps its current value without one.
    pub fn bind(
        &self,
        id: &str,
        property: &str,
        variable: Option<&str>,
    ) -> Result<Vec<Command>, String> {
        if let Some(name) = variable {
            let known = self
                .design
                .variables
                .get(name)
                .ok_or_else(|| format!("There is no variable {name}"))?;
            if property_kind(property).is_some_and(|kind| kind != known.kind) {
                return Err(format!("{name} is the wrong type for {property}"));
            }
            if is_shader_setting(property) {
                let expanded = self.expanded()?;
                let node = expanded.nodes.get(id);
                let node = node.ok_or_else(|| format!("There is no layer {id}"))?;
                let kind = shader_setting_kind(node, property)
                    .ok_or_else(|| format!("{} has no shader setting {property}", node.name))?;
                if kind != known.kind {
                    return Err(format!("{name} is the wrong type for {property}"));
                }
            }
            let mut patch = self.clear_way(id, property);
            note_design(&mut patch, "bindings", vec![(property.into(), json!(name))]);
            let mut commands = vec![set_layer(id, Value::Object(patch))];
            let pins = self.pins(id, property);
            if !pins.is_empty() {
                commands.insert(0, Command::DocumentScope);
                commands.extend(pins);
            }
            return Ok(commands);
        }
        let expanded = self.expanded()?;
        let node = expanded
            .nodes
            .get(id)
            .ok_or_else(|| format!("There is no layer {id}"))?;
        let shown = serde_json::to_value(node).map_err(|e| e.to_string())?;
        let mut patch = Patch::new();
        let styles = node.design.styles.keys();
        let own = styles.filter_map(|kind| kind.covering(property)).next();
        if own == Some(EFFECTS) {
            merge_patch(&mut patch, &effects_patch(node.effect_list()));
        } else {
            lift(&mut patch, &shown, property);
        }
        note_design(&mut patch, "bindings", vec![(property.into(), Value::Null)]);
        // The style would otherwise take the property over again.
        let own = own.map(|own| (own.to_owned(), json!(true)));
        note_design(&mut patch, "local", own.into_iter().collect());
        Ok(vec![set_layer(id, Value::Object(patch))])
    }

    /// Changes to settings that would hide a property, such as a radius for each corner.
    fn clear_way(&self, id: &str, property: &str) -> Patch {
        let mut patch = Patch::new();
        let Some(node) = self.expanded().ok().and_then(|mut doc| doc.nodes.remove(id)) else {
            return patch;
        };
        match property {
            "radius" if node.shape.corners.is_some() => {
                patch.insert("shape".into(), json!({ "corners": null }));
            }
            "stroke.width" if node.appearance.stroke.sides.is_some() => {
                let style = StrokeStyle {
                    sides: None,
                    ..node.appearance.stroke
                };
                patch.insert("appearance".into(), json!({ "stroke": style }));
            }
            "width" if node.width_mode != Sizing::Fixed => {
                patch.insert("width_mode".into(), json!(Sizing::Fixed));
            }
            "height" if node.height_mode != Sizing::Fixed => {
                patch.insert("height_mode".into(), json!(Sizing::Fixed));
            }
            _ => {}
        }
        patch
    }

    /// Commands that keep what instances set by hand when their component's layer starts to follow
    /// a variable.
    pub(super) fn pins(&self, id: &str, property: &str) -> Vec<Command> {
        let mut commands = Vec::new();
        for (node, path, patch) in self.overrides_of(id) {
            let follows = || patch.get("design")?.get("bindings")?.get(property);
            if sets(patch, property) && follows().is_none() {
                commands.push(Command::Override {
                    id: node.into(),
                    target: path.into(),
                    patch: object(json!({ "design": { "bindings": { property: null } } })),
                });
            }
        }
        commands
    }

    /// Chooses a theme value for a layer and everything in it, or inherits it again.
    pub fn choose_theme(&self, id: &str, axis: &str, value: Option<&str>) -> Vec<Command> {
        vec![set_layer(
            id,
            json!({ "design": { "theme": { axis: value } } }),
        )]
    }

    /// Renames a variable everywhere it is used.
    pub fn rename_variable(&self, from: &str, to: &str) -> Result<Vec<Command>, String> {
        let variable = self
            .design
            .variables
            .get(from)
            .ok_or_else(|| format!("There is no variable {from}"))?;
        if self.design.variables.contains_key(to) {
            return Err(format!("There is already a variable {to}"));
        }
        let mut variable = variable.clone();
        renamed(&mut variable.origin, from, to);
        let mut changes = Patch::new();
        changes.insert(from.into(), Value::Null);
        changes.insert(to.into(), json!(variable));
        for (name, other) in &self.design.variables {
            if other.aliases().any(|alias| alias == from) {
                let mut other = other.clone();
                for entry in &mut other.values {
                    if entry.value == Term::alias(from) {
                        entry.value = Term::alias(to);
                    }
                }
                changes.insert(name.clone(), json!(other));
            }
        }
        let mut styles = Patch::new();
        for (name, style) in &self.design.styles {
            if style.bindings.values().any(|variable| variable == from) {
                let mut style = style.clone();
                for variable in style.bindings.values_mut().filter(|v| *v == from) {
                    *variable = to.into();
                }
                styles.insert(name.clone(), json!(style));
            }
        }
        let recipes = self.design.recipes_without(from, Some(to), None)?;
        let change = json!({ "variables": changes, "styles": styles, "recipes": recipes });
        let mut commands = vec![set_design(change)];
        commands.extend(self.rebind(from, Some(to))?);
        Ok(commands)
    }

    /// Deletes a variable. Properties and variables that used it keep the values they had.
    pub fn delete_variable(&self, name: &str) -> Result<Vec<Command>, String> {
        let gone = self
            .design
            .variables
            .get(name)
            .ok_or_else(|| format!("There is no variable {name}"))?;
        let mut changes = Patch::new();
        changes.insert(name.into(), Value::Null);
        for (other_name, other) in &self.design.variables {
            if !other.aliases().any(|alias| alias == name) {
                continue;
            }
            let mut other = other.clone();
            other.values = other
                .values
                .into_iter()
                .flat_map(|entry| {
                    if entry.value != Term::alias(name) {
                        return vec![entry];
                    }
                    let fits = |theme: &Theme| {
                        theme
                            .iter()
                            .all(|(axis, value)| entry.theme.get(axis).is_none_or(|v| v == value))
                    };
                    gone.values
                        .iter()
                        .filter(|inner| fits(&inner.theme))
                        .map(|inner| {
                            let mut theme = entry.theme.clone();
                            theme.extend(inner.theme.clone());
                            ThemedValue {
                                value: inner.value.clone(),
                                theme,
                            }
                        })
                        .collect()
                })
                .collect();
            changes.insert(other_name.clone(), json!(other));
        }
        let theme = self.design.base_theme();
        let value = self.design.resolve(name, &theme)?;
        let mut styles = Patch::new();
        for (key, style) in &self.design.styles {
            let used = style.bindings.iter().filter(|(_, v)| *v == name);
            let used: Vec<String> = used.map(|(path, _)| path.clone()).collect();
            if !used.is_empty() {
                let mut style = style.clone();
                for path in &used {
                    style.set(path, value)?;
                }
                styles.insert(key.clone(), json!(style));
            }
        }
        let mut commands = self.rebind(name, None)?;
        let recipes = self.design.recipes_without(name, None, Some(value))?;
        let change = json!({ "variables": changes, "styles": styles, "recipes": recipes });
        commands.push(set_design(change));
        self.keep_values(&mut commands, &|node| {
            let own = node.design.bindings.iter();
            let own = own.filter(|(_, variable)| *variable == name);
            let mut paths: Vec<String> = own.map(|(path, _)| path.clone()).collect();
            for (kind, style) in &node.design.styles {
                let style = self.design.styles.get(style).into_iter();
                let used = style.flat_map(|style| &style.bindings);
                for (path, _) in used.filter(|(_, variable)| *variable == name) {
                    paths.push(match kind {
                        StyleKind::Text => path.clone(),
                        StyleKind::Effects => EFFECTS.into(),
                    });
                }
            }
            paths
        })?;
        Ok(commands)
    }

    /// Adds changes where a layer would lose the value it shows, such as an instance in another
    /// theme. `paths` names the properties of a layer that may.
    pub(super) fn keep_values(
        &self,
        commands: &mut Vec<Command>,
        paths: &dyn Fn(&Node) -> Vec<String>,
    ) -> Result<(), String> {
        let before = self.expanded()?;
        let mut levels: BTreeMap<usize, Vec<(&str, Vec<String>)>> = BTreeMap::new();
        for (id, node) in &before.nodes {
            let paths = paths(node);
            if !paths.is_empty() {
                let depth = id.matches('/').count();
                levels.entry(depth).or_default().push((id, paths));
            }
        }
        let mut after = self.clone();
        for command in commands.iter() {
            after.rehearse(command)?;
        }
        // Outer instances inherit what the ones inside them keep, so those come first.
        for layers in levels.into_values() {
            let now = after.expanded()?;
            for (id, paths) in layers {
                let Some(now) = now.nodes.get(id) else {
                    continue;
                };
                let old = serde_json::to_value(&before.nodes[id]).map_err(|e| e.to_string())?;
                let new = serde_json::to_value(now).map_err(|e| e.to_string())?;
                let mut fields = Patch::new();
                for path in &paths {
                    if path == EFFECTS {
                        let effects = before.nodes[id].effect_list();
                        if effects != now.effect_list() {
                            merge_patch(&mut fields, &effects_patch(effects));
                        }
                    } else if !same(peek(&old, path), peek(&new, path)) {
                        lift(&mut fields, &old, path);
                    }
                }
                if !fields.is_empty() {
                    let command = set_layer(id, Value::Object(fields));
                    after.rehearse(&command)?;
                    commands.push(command);
                }
            }
        }
        Ok(())
    }

    /// Applies a command these builders make, to see what the document would look like.
    pub(super) fn rehearse(&mut self, command: &Command) -> Result<(), String> {
        let missing = |id: &str| format!("There is no layer {id}");
        match command {
            Command::Update { id, patch } => {
                let mut patch = patch.clone();
                self.release_bindings(id, &mut patch)?;
                let node = self.nodes.get_mut(id).ok_or_else(|| missing(id))?;
                if node.kind == Kind::Instance {
                    node.set_root(patch)?;
                } else {
                    *node = node.patched(&patch)?;
                }
            }
            Command::Override { id, target, patch } => {
                let mut patch = patch.clone();
                let root = self.nodes.get(id).and_then(|node| node.master.as_ref());
                if root == Some(target) {
                    self.release_bindings(id, &mut patch)?;
                } else {
                    self.release_bindings(&format!("{id}/{target}"), &mut patch)?;
                }
                let node = self.nodes.get_mut(id).ok_or_else(|| missing(id))?;
                merge_patch(node.overrides.entry(target.clone()).or_default(), &patch);
            }
            Command::SetDocument { patch } => {
                if let Some(change) = patch.get("design") {
                    let design = serde_json::to_value(&self.design).map_err(|e| e.to_string())?;
                    self.design = serde_json::from_value(merge_design(&design, change)?)
                        .map_err(|e| e.to_string())?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Moves every use of a variable to another, or to the value it has now.
    fn rebind(&self, from: &str, to: Option<&str>) -> Result<Vec<Command>, String> {
        let mut commands = vec![Command::DocumentScope];
        for mention in self.mentions(Shared::Bindings) {
            if mention.name != from || mention.held {
                continue;
            }
            let (id, property) = (&mention.layer, &mention.property);
            commands.extend(match to {
                Some(_) => vec![set_layer(
                    id,
                    json!({ "design": { "bindings": { property: to } } }),
                )],
                None => self.bind(id, property, None)?,
            });
        }
        commands.extend(self.rewrite_held(Shared::Bindings, from, to));
        Ok(commands)
    }

    /// Changes theme axes along with every value and layer that names them.
    pub fn change_theme(&self, change: &ThemeChange) -> Result<Vec<Command>, String> {
        let system = &self.design;
        let mut axes = Patch::new();
        let rename: Box<dyn Fn(&str, &str) -> Option<(String, String)>> = match change {
            ThemeChange::Axis { name, values } => {
                axes.insert(name.clone(), json!(values));
                Box::new(move |axis, value| {
                    let keep = axis != name || values.iter().any(|v| v == value);
                    keep.then(|| (axis.into(), value.into()))
                })
            }
            ThemeChange::RemoveAxis { name } => {
                axes.insert(name.clone(), Value::Null);
                Box::new(move |axis, value| (axis != name).then(|| (axis.into(), value.into())))
            }
            ThemeChange::RenameAxis { from, to } => {
                if system.themes.contains_key(to) {
                    return Err(format!("There is already a theme {to}"));
                }
                let values = system
                    .themes
                    .get(from)
                    .ok_or_else(|| format!("There is no theme {from}"))?;
                axes.insert(from.clone(), Value::Null);
                axes.insert(to.clone(), json!(values));
                Box::new(move |axis, value| {
                    let axis = if axis == from { to } else { axis };
                    Some((axis.into(), value.into()))
                })
            }
            ThemeChange::RenameValue { axis, from, to } => {
                let mut values = system
                    .themes
                    .get(axis)
                    .cloned()
                    .ok_or_else(|| format!("There is no theme {axis}"))?;
                if values.contains(to) {
                    return Err(format!("{axis} already has {to}"));
                }
                for value in values.iter_mut().filter(|value| *value == from) {
                    value.clone_from(to);
                }
                axes.insert(axis.clone(), json!(values));
                Box::new(move |name, value| {
                    let value = if name == axis && value == from {
                        to
                    } else {
                        value
                    };
                    Some((name.into(), value.into()))
                })
            }
        };
        let moved =
            |theme: &Theme| -> Theme { theme.iter().filter_map(|(a, v)| rename(a, v)).collect() };
        // Null for every entry that went away, so the merge removes it.
        let difference = |theme: &Theme| -> Option<Value> {
            let next = moved(theme);
            (next != *theme).then(|| {
                let gone = theme.keys().map(|axis| (axis.clone(), Value::Null));
                let mut out: Patch = gone.collect();
                out.extend(next.into_iter().map(|(axis, value)| (axis, json!(value))));
                Value::Object(out)
            })
        };
        let mut variables = Patch::new();
        for (name, variable) in &system.variables {
            let mut next = variable.clone();
            next.values = variable
                .values
                .iter()
                // A value for a theme that is gone could otherwise start matching everywhere.
                .filter(|entry| moved(&entry.theme).len() == entry.theme.len())
                .map(|entry| ThemedValue {
                    value: entry.value.clone(),
                    theme: moved(&entry.theme),
                })
                .collect();
            if next != *variable {
                variables.insert(name.clone(), json!(next));
            }
        }
        let mut design = json!({ "themes": axes, "variables": variables });
        if let Some(theme) = difference(&system.theme) {
            design["theme"] = theme;
        }
        let mut commands = vec![Command::DocumentScope, set_design(design)];
        for node in self.nodes.values() {
            if let Some(theme) = difference(&node.design.theme) {
                commands.push(set_layer(&node.id, json!({ "design": { "theme": theme } })));
            }
            for (target, patch) in &node.overrides {
                let theme: Theme = patch
                    .get("design")
                    .and_then(|design| design.get("theme")?.as_object())
                    .into_iter()
                    .flatten()
                    .filter_map(|(axis, value)| Some((axis.clone(), value.as_str()?.to_owned())))
                    .collect();
                if let Some(theme) = difference(&theme) {
                    commands.push(Command::Override {
                        id: node.id.clone(),
                        target: target.clone(),
                        patch: object(json!({ "design": { "theme": theme } })),
                    });
                }
            }
        }
        Ok(commands)
    }
}
