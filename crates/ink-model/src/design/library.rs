//! Copies another design's components and variables into a document and keeps the copy current.
//!
//! Copies live on a page of their own. Their IDs come from the link and the source ID, so a
//! refresh finds every layer again and overrides on instances stay attached.

mod motion;

pub use super::review::*;
use super::*;
use serde_json::json;
use std::collections::HashMap;

/// A refresh worked out against the current document and not applied yet.
#[derive(Clone, Debug, Default)]
pub struct LibraryPlan {
    pub commands: Vec<Command>,
    /// The page the batch belongs to once the library is linked.
    pub page: String,
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    /// Gone from the library but kept, because this document uses them.
    pub retired: Vec<String>,
    /// Overridden layers whose source is gone, as `instance/layer`.
    pub lost: Vec<String>,
    /// Everything that differs, with the edits made here that it meets. This is filled in even when
    /// there is nothing to load.
    pub review: Vec<LibraryChange>,
    /// Local and incoming marks for decisions. Component details name fields, not their values.
    pub versions: BTreeMap<String, (String, String)>,
}

impl LibraryPlan {
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

pub(super) fn hash(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

pub(super) fn to_value(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

/// A short ID for a library, from its name.
pub fn link_id(doc: &Document, name: &str) -> String {
    let mut base = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
        if base.len() > 40 {
            break;
        }
    }
    let base = match base.trim_end_matches('-') {
        "" => "library",
        base => base,
    };
    let taken = |id: &str| {
        let prefix = format!("{id}.");
        doc.design.libraries.contains_key(id)
            || doc.pages.iter().any(|page| page.id == format!("{id}.page"))
            || doc.nodes.keys().any(|node| node.starts_with(&prefix))
    };
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| !taken(id))
        .unwrap_or_else(|| base.to_owned())
}

/// Which link a library is loaded into: the one named, the one that already copies it, or a new one.
///
/// `source` is where it was read from. Pointing a link at another file is refused when that file has
/// none of the same components, because that would replace the library instead of moving it.
pub fn link_for(
    doc: &Document,
    id: Option<&str>,
    name: &str,
    source: &str,
    library: &Document,
) -> Result<String, String> {
    let links = &doc.design.libraries;
    let old = id.and_then(|id| links.get(id));
    if let Some(old) = old.filter(|old| old.document != library.id && old.source != source) {
        let shared = |id: &String| library.nodes.get(id).is_some_and(|node| node.component);
        if !old.components.is_empty() && !old.components.values().any(shared) {
            return Err("That design has none of this library’s components".into());
        }
    }
    let known = || links.iter().find(|(_, link)| link.document == library.id);
    Ok(id
        .or_else(|| known().map(|(id, _)| id.as_str()))
        .map_or_else(|| link_id(doc, name), str::to_owned))
}

struct Names<'a> {
    link: &'a str,
}

impl Names<'_> {
    fn id(&self, id: &str) -> Result<String, String> {
        let id = format!("{}.{id}", self.link);
        if id.len() > 256 {
            return Err(format!("The library has a layer ID that is too long: {id}"));
        }
        Ok(id)
    }

    fn path(&self, path: &str) -> Result<String, String> {
        let segments: Result<Vec<_>, _> = path.split('/').map(|id| self.id(id)).collect();
        Ok(segments?.join("/"))
    }

    /// The name of a variable or style here.
    fn shared(&self, name: &str) -> String {
        format!("{}/{name}", self.link)
    }

    fn style(&self, style: &Style) -> Style {
        let mut style = style.clone();
        for variable in style.bindings.values_mut() {
            *variable = self.shared(variable);
        }
        style
    }

    /// Image references can sit in any paint, including inside overrides.
    fn images(&self, value: &mut Value) -> Result<(), String> {
        if value.get("type").is_some_and(|kind| kind == "shader") {
            // Fills nest the shader, effects store it inline. Leave Pen's own JSON untouched.
            let shader = if value.get("shader").is_some() {
                &mut value["shader"]
            } else {
                value
            };
            for key in ["fallback", "mask"] {
                if let Some(Value::String(asset)) = shader.get_mut(key) {
                    *asset = self.id(asset)?;
                }
            }
            if let Some(Value::Array(channels)) = shader.get_mut("images") {
                for channel in channels {
                    if let Value::String(asset) = channel {
                        *asset = self.id(asset)?;
                    }
                }
            }
            return Ok(());
        }
        match value {
            Value::Object(map) => {
                if map.get("type").is_some_and(|kind| kind == "model")
                    && let Some(Value::String(asset)) =
                        map.get_mut("model").and_then(|model| model.get_mut("asset"))
                {
                    *asset = self.id(asset)?;
                }
                if map.get("type").is_some_and(|kind| kind == "image") {
                    for key in ["asset", "poster"] {
                        if let Some(Value::String(asset)) = map.get_mut(key) {
                            *asset = self.id(asset)?;
                        }
                    }
                }
                map.values_mut().try_for_each(|value| self.images(value))
            }
            Value::Array(items) => items.iter_mut().try_for_each(|value| self.images(value)),
            _ => Ok(()),
        }
    }

    fn design(&self, design: &mut NodeDesign) -> Result<(), String> {
        for name in design.bindings.values_mut().chain(design.styles.values_mut()) {
            *name = self.shared(name);
        }
        self.motion(&mut design.motion);
        for property in design.properties.values_mut() {
            property.target = self.path(&property.target)?;
            for id in &mut property.suggestions {
                *id = self.id(id)?;
            }
        }
        if let Some(slot) = &mut design.slot {
            for id in &mut slot.suggestions {
                *id = self.id(id)?;
            }
        }
        // A state can show other images.
        for setting in design.prototype.values_mut() {
            self.images(setting)?;
        }
        design.replacements = std::mem::take(&mut design.replacements)
            .into_iter()
            .map(|(path, content)| Ok((self.path(&path)?, self.content(&content)?)))
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    fn content(&self, content: &Replacement) -> Result<Replacement, String> {
        Ok(Replacement {
            whole: content.whole,
            roots: content
                .roots
                .iter()
                .map(|id| self.id(id))
                .collect::<Result<_, _>>()?,
            nodes: content
                .nodes
                .values()
                .map(|node| self.node(node).map(|node| (node.id.clone(), node)))
                .collect::<Result<_, _>>()?,
        })
    }

    fn patch(&self, patch: &mut Patch) -> Result<(), String> {
        let Some(Value::Object(design)) = patch.get_mut("design") else {
            return Ok(());
        };
        for section in ["bindings", "styles"] {
            if let Some(Value::Object(names)) = design.get_mut(section) {
                for name in names.values_mut() {
                    if let Value::String(name) = name {
                        *name = self.shared(name);
                    }
                }
            }
        }
        let motion = design.get_mut("motion").and_then(Value::as_object_mut);
        for value in motion.into_iter().flat_map(|motion| motion.values_mut()) {
            if let Some(mut link) = MotionLink::read(value) {
                link.style = self.shared(&link.style);
                *value = to_value(&link)?;
            }
        }
        if let Some(Value::Object(contents)) = design.get_mut("replacements") {
            for (path, content) in std::mem::take(contents) {
                let content = if content.is_null() {
                    content
                } else {
                    let content: Replacement =
                        serde_json::from_value(content).map_err(|e| e.to_string())?;
                    to_value(&self.content(&content)?)?
                };
                contents.insert(self.path(&path)?, content);
            }
        }
        Ok(())
    }

    /// A source layer as it is stored here.
    fn node(&self, source: &Node) -> Result<Node, String> {
        let mut value = to_value(source)?;
        // Replaced content is renamed as layers below, images included.
        if let Some(contents) = value.pointer_mut("/design/replacements") {
            *contents = json!({});
        }
        self.images(&mut value)?;
        let mut node: Node = serde_json::from_value(value).map_err(|e| e.to_string())?;
        node.design = source.design.clone();
        node.script = None;
        node.id = self.id(&source.id)?;
        for child in &mut node.children {
            *child = self.id(child)?;
        }
        if let Some(master) = &mut node.master {
            *master = self.id(master)?;
        }
        self.design(&mut node.design)?;
        node.overrides = std::mem::take(&mut node.overrides)
            .into_iter()
            .map(|(path, mut patch)| {
                self.patch(&mut patch)?;
                Ok((self.path(&path)?, patch))
            })
            .collect::<Result<_, String>>()?;
        settle(&mut node)?;
        Ok(node)
    }
}

/// Puts what an instance's root follows where edits would, so copies compare equal.
fn settle(node: &mut Node) -> Result<(), String> {
    if node.kind != Kind::Instance {
        return Ok(());
    }
    let mut patch = Patch::new();
    let design = &mut node.design;
    let sections = [
        ("bindings", json!(std::mem::take(&mut design.bindings))),
        ("theme", json!(std::mem::take(&mut design.theme))),
        ("styles", json!(std::mem::take(&mut design.styles))),
        ("local", json!(std::mem::take(&mut design.local))),
        (
            "interactions",
            json!(std::mem::take(&mut design.interactions)),
        ),
        ("prototype", json!(std::mem::take(&mut design.prototype))),
        ("motion", json!(std::mem::take(&mut design.motion))),
        ("recipe", json!(design.recipe.take())),
    ];
    for (section, entries) in sections {
        let entries = entries.as_object().cloned().unwrap_or_default();
        note_design(&mut patch, section, entries.into_iter().collect());
    }
    if patch.is_empty() {
        return Ok(());
    }
    node.set_root(patch)
}

/// The components a library offers: every one that is not already inside another.
fn offered(library: &Document) -> Vec<&Node> {
    let mut found = Vec::new();
    let mut stack: Vec<&String> = library.roots.iter().rev().collect();
    while let Some(node) = stack.pop().and_then(|id| library.nodes.get(id)) {
        if node.component {
            found.push(node);
        } else {
            stack.extend(node.children.iter().rev());
        }
    }
    found
}

fn subtree<'a>(nodes: &'a BTreeMap<String, Node>, id: &'a str) -> Vec<&'a Node> {
    let mut found = Vec::new();
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        if let Some(node) = nodes.get(id) {
            found.push(node);
            stack.extend(node.children.iter().rev().map(String::as_str));
        }
    }
    found
}

/// Places copies in rows, since their old positions were relative to different parents.
fn arrange(roots: &[String], nodes: &mut BTreeMap<String, Node>) {
    const GAP: f32 = 96.;
    const WIDTH: f32 = 1600.;
    let (mut x, mut y, mut tallest) = (0., 0., 0_f32);
    for id in roots {
        let Some(node) = nodes.get_mut(id) else {
            continue;
        };
        if x > 0. && x + node.width > WIDTH {
            x = 0.;
            y += tallest + GAP;
            tallest = 0.;
        }
        node.move_to(Point { x, y });
        x += node.width + GAP;
        tallest = tallest.max(node.height);
    }
}

fn masters(node: &Node) -> impl Iterator<Item = &str> {
    let held = node
        .design
        .replacements
        .values()
        .flat_map(|content| content.nodes.values())
        .filter_map(|inner| inner.master.as_deref());
    node.master.as_deref().into_iter().chain(held)
}

/// Every variable and style a layer names, wherever it names it.
fn shared(node: &Node) -> Vec<String> {
    let own = node.design.bindings.values();
    let mut names: Vec<String> = own.chain(node.design.styles.values()).cloned().collect();
    for patch in node.overrides.values() {
        let bindings = ["bindings", "styles"].into_iter().flat_map(|section| {
            let design = patch.get("design");
            design.and_then(|design| design.get(section)?.as_object())
        });
        names.extend(
            bindings
                .flatten()
                .filter_map(|(_, name)| Some(name.as_str()?.to_owned())),
        );
    }
    for content in node.design.replacements.values() {
        names.extend(content.nodes.values().flat_map(shared));
    }
    names
}

/// The fields to change, with every binding they might otherwise release and every state they might
/// otherwise move.
fn difference(old: &Node, new: &Node) -> Result<Patch, String> {
    const FIXED: [&str; 8] = [
        "id",
        "page_id",
        "kind",
        "children",
        "component",
        "master",
        "overrides",
        "script",
    ];
    let (before, after) = (to_value(old)?, to_value(new)?);
    let instance = new.kind == Kind::Instance;
    let mut patch = Patch::new();
    for (key, value) in after.as_object().into_iter().flatten() {
        let skip =
            FIXED.contains(&key.as_str()) || (instance && !instance_owns(key) && key != "design");
        if !skip && before.get(key) != Some(value) && key != "design" {
            patch.insert(key.clone(), value.clone());
        }
    }
    if !old.export_settings.is_empty() && new.export_settings.is_empty() {
        patch.insert("export_settings".into(), json!([]));
    }
    let placed = patch.contains_key("x") || patch.contains_key("y");
    let mut design = Patch::new();
    // Some sections are left out when they are empty.
    let empty = json!({});
    let sections = [&before["design"], &after["design"]];
    let sections = sections.into_iter().filter_map(Value::as_object);
    let sections: BTreeSet<&String> = sections.flat_map(|design| design.keys()).collect();
    for section in sections {
        let previous = before["design"].get(section).unwrap_or(&empty);
        let value = after["design"].get(section).unwrap_or(&empty);
        let (Some(from), Some(to)) = (previous.as_object(), value.as_object()) else {
            if previous != value {
                design.insert(section.clone(), value.clone());
            }
            continue;
        };
        let gone = from.keys().filter(|key| !to.contains_key(*key));
        let mut entries: Patch = gone.map(|key| (key.clone(), Value::Null)).collect();
        for (key, value) in to {
            let head = key.split('.').next().unwrap_or(key);
            let kept = (section == "bindings" && patch.contains_key(head))
                || (section == "prototype" && placed && key.starts_with(IN));
            if from.get(key) != Some(value) || kept {
                entries.insert(key.clone(), value.clone());
            }
        }
        if !entries.is_empty() {
            design.insert(section.clone(), Value::Object(entries));
        }
    }
    if !design.is_empty() {
        patch.insert("design".into(), Value::Object(design));
    }
    Ok(patch)
}

/// The names a library gave things since they were copied, by their name here.
///
/// A copy is found by the name it had first, so it follows any number of renames, even when
/// something new took its old name.
fn renames<T>(
    names: &Names,
    copies: &[String],
    here: &BTreeMap<String, T>,
    wanted: &BTreeMap<String, T>,
    origin: impl Fn(&T) -> Option<&String>,
    fits: impl Fn(&T, &T) -> bool,
) -> BTreeMap<String, String> {
    let prefix = names.shared("");
    let held: BTreeSet<&String> = copies
        .iter()
        .filter_map(|name| origin(here.get(name)?))
        .collect();
    let mut out = BTreeMap::new();
    for copy in copies {
        let Some(own) = here.get(copy) else { continue };
        let short = copy.strip_prefix(&prefix).unwrap_or(copy).to_owned();
        let first = origin(own).unwrap_or(&short);
        // Another copy already stands for what was renamed, so this is a newer one.
        let taken = origin(own).is_none() && held.contains(&short);
        let moved = wanted
            .iter()
            .find(|(_, other)| !taken && origin(other) == Some(first))
            .or_else(|| wanted.get_key_value(copy))
            .or_else(|| wanted.get_key_value(&names.shared(first)));
        if let Some((name, other)) = moved
            && name != copy
            && fits(own, other)
        {
            out.insert(copy.clone(), name.clone());
        }
    }
    // A new name that something else here has would mix the two up.
    loop {
        let blocked = out.iter().find(|(_, to)| here.contains_key(*to) && !out.contains_key(*to));
        let Some(from) = blocked.map(|(from, _)| from.clone()) else {
            return out;
        };
        out.remove(&from);
    }
}

/// Commands that give copies their new names everywhere, and the document after them.
fn carry(
    doc: &Document,
    renames: &BTreeMap<String, String>,
    rename: impl Fn(&Document, &str, &str) -> Result<Vec<Command>, String>,
) -> Result<(Vec<Command>, Document), String> {
    let mut now = doc.clone();
    let mut commands = Vec::new();
    // Names can trade places, so each goes through one nothing has.
    let between = |name: &str| format!("{name} (renaming)");
    let first = renames.iter().map(|(from, to)| (from.clone(), between(to)));
    let last = renames.values().map(|to| (between(to), to.clone()));
    let swaps = renames.values().any(|to| renames.contains_key(to));
    let steps: Vec<(String, String)> = if swaps {
        first.chain(last).collect()
    } else {
        renames.clone().into_iter().collect()
    };
    for (from, to) in steps {
        for command in rename(&now, &from, &to)? {
            now.rehearse(&command)?;
            if !matches!(command, Command::DocumentScope) {
                commands.push(command);
            }
        }
    }
    Ok((commands, now))
}

/// Identifies a copied component by everything but where it is on its page.
fn component_mark(root: &str, nodes: &BTreeMap<String, Node>) -> Result<String, String> {
    let mut parts = Vec::new();
    for node in subtree(nodes, root) {
        let mut node = node.clone();
        settle(&mut node)?;
        if node.id == root {
            (node.x, node.y, node.locked) = (0., 0., false);
        }
        node.page_id.clear();
        parts.push(node);
    }
    Ok(hash(&serde_json::to_string(&parts).map_err(|e| e.to_string())?))
}

/// The layers of a component that differ, with the properties that do.
fn component_details(
    root: &str,
    before: &BTreeMap<String, Node>,
    after: &BTreeMap<String, Node>,
) -> Result<Vec<Difference>, String> {
    let old = subtree(before, root);
    let mut out = Vec::new();
    for node in subtree(after, root) {
        let Some(mut was) = before.get(&node.id).cloned() else {
            out.push(Difference {
                label: node.name.clone(),
                after: "added".into(),
                ..Difference::default()
            });
            continue;
        };
        settle(&mut was)?;
        if node.id == root {
            (was.x, was.y, was.locked) = (node.x, node.y, node.locked);
        }
        let mut fields: Vec<String> = difference(&was, node)?.into_iter().map(|(k, _)| k).collect();
        if was.children != node.children {
            fields.push("order".into());
        }
        if was.overrides != node.overrides || was.master != node.master {
            fields.push("instance".into());
        }
        if !fields.is_empty() {
            out.push(Difference {
                label: node.name.clone(),
                after: fields.join(", "),
                ..Difference::default()
            });
        }
    }
    for node in old.iter().filter(|node| !after.contains_key(&node.id)) {
        out.push(Difference {
            label: node.name.clone(),
            after: "removed".into(),
            ..Difference::default()
        });
    }
    Ok(out)
}

/// What the document uses of a library, read once for the whole review.
struct Impact<'a> {
    doc: &'a Document,
    usage: Usage,
    /// The copied component each copied layer is in.
    copies: BTreeMap<&'a str, &'a str>,
}

impl<'a> Impact<'a> {
    /// The components in one copied root and everything that is an instance of them.
    fn instances(&self, root: &str) -> Vec<String> {
        let components = subtree(&self.doc.nodes, root).into_iter();
        components
            .filter(|node| node.component)
            .flat_map(|node| self.doc.instances_of(&node.id))
            .map(|(id, ..)| id)
            .filter(|id| !self.is_copy(id))
            .collect()
    }

    fn is_copy(&self, layer: &str) -> bool {
        let root = layer.split('/').next().unwrap_or(layer);
        self.copies.contains_key(root)
    }

    /// Layers of this document that change along with some layers, which can be in the copies.
    fn beyond(&self, layers: &[&str]) -> Vec<String> {
        let mut out = BTreeSet::new();
        let mut roots = BTreeSet::new();
        for layer in layers {
            let first = layer.split('/').next().unwrap_or(layer);
            match self.copies.get(first) {
                Some(root) => {
                    roots.insert(*root);
                }
                None => {
                    out.insert((*layer).to_owned());
                }
            }
        }
        out.extend(roots.into_iter().flat_map(|root| self.instances(root)));
        out.into_iter().collect()
    }

    fn variable(&self, name: &str) -> Vec<String> {
        self.beyond(&self.usage.reach(name).layers())
    }

    fn style(&self, name: &str) -> Vec<String> {
        let layers = self.usage.style_layers(name).iter();
        self.beyond(&layers.map(String::as_str).collect::<Vec<_>>())
    }
}

/// Works out the commands that link a library or bring its copy up to date.
///
/// `source` is how to find it again. The result is empty when nothing changed.
pub fn plan(
    doc: &Document,
    id: &str,
    name: &str,
    source: &str,
    library: &Document,
) -> Result<LibraryPlan, String> {
    plan_with(doc, id, name, source, library, &Choices::default())
}

/// `plan` with a say in which edits made here stay.
pub fn plan_with(
    before: &Document,
    id: &str,
    name: &str,
    source: &str,
    library: &Document,
    choices: &Choices,
) -> Result<LibraryPlan, String> {
    let doc = before;
    if library.id == doc.id {
        return Err("A design cannot be its own library".into());
    }
    library.validate()?;
    let names = Names { link: id };
    let old = doc.design.libraries.get(id);
    let page = old.map_or_else(|| format!("{id}.page"), |link| link.page.clone());

    // What the copy should be.
    let mut link = LibraryLink {
        name: name.into(),
        source: source.into(),
        document: library.id.clone(),
        revision: library.revision,
        page: page.clone(),
        variables: library
            .design
            .variables
            .keys()
            .map(|name| names.shared(name))
            .collect(),
        styles: library
            .design
            .styles
            .keys()
            .map(|name| names.shared(name))
            .collect(),
        ..LibraryLink::default()
    };
    let mut wanted: BTreeMap<String, Node> = BTreeMap::new();
    let mut roots = Vec::new();
    for component in offered(library) {
        for node in subtree(&library.nodes, &component.id) {
            let mut copy = names.node(node)?;
            // Variants come along. The screens that links lead to stay behind in the library.
            copy.drop_links(&|wants, _| wants == Wants::Component);
            copy.retarget(&|to| names.path(to).ok());
            copy.page_id.clone_from(&page);
            if node.component {
                link.components.insert(copy.id.clone(), node.id.clone());
            }
            wanted.insert(copy.id.clone(), copy);
        }
        let root = names.id(&component.id)?;
        if let Some(node) = wanted.get_mut(&root) {
            node.locked = true;
        }
        roots.push(root);
    }
    arrange(&roots, &mut wanted);
    let new_motion = motion::copied(library, &names);
    let is_bare = roots.is_empty() && link.variables.is_empty() && link.styles.is_empty();
    if is_bare && new_motion.is_empty() {
        return Err(format!("{name} has no components or variables to share"));
    }

    let mut system = library.design.clone();
    let mut new_variables: BTreeMap<String, Variable> = BTreeMap::new();
    for (name, mut variable) in std::mem::take(&mut system.variables) {
        for entry in &mut variable.values {
            if let Term::Alias(target) = &mut entry.value {
                target.alias = names.shared(&target.alias);
            }
        }
        new_variables.insert(names.shared(&name), variable);
    }
    let new_styles: BTreeMap<String, Style> = library
        .design
        .styles
        .iter()
        .map(|(name, style)| (names.shared(name), names.style(style)))
        .collect();
    let mut themes = doc.design.themes.clone();
    for (axis, values) in &library.design.themes {
        let known = themes.entry(axis.clone()).or_default();
        for value in values {
            if !known.contains(value) {
                known.push(value.clone());
            }
        }
    }
    let mut families = BTreeMap::new();
    for (key, mut family) in system.families {
        family.variants = family
            .variants
            .into_iter()
            .filter(|(id, _)| library.nodes.contains_key(id))
            .map(|(id, choice)| Ok((names.id(&id)?, choice)))
            .collect::<Result<_, String>>()?;
        families.insert(names.id(&key)?, family);
    }
    let mut assets = BTreeMap::new();
    let used: BTreeSet<&str> = wanted
        .values()
        .flat_map(|node| {
            let held = node.design.replacements.values();
            node.images()
                .chain(held.flat_map(|content| content.nodes.values().flat_map(Node::images)))
        })
        .collect();
    let overridden = serde_json::to_string(
        &wanted
            .values()
            .map(|node| (&node.overrides, &node.design))
            .collect::<Vec<_>>(),
    )
    .map_err(|e| e.to_string())?;
    for (key, asset) in &library.assets {
        let key = names.id(key)?;
        if used.contains(key.as_str()) || overridden.contains(&key) {
            assets.insert(key, asset);
        }
    }
    let mut fonts = doc.fonts.clone();
    for font in &library.fonts {
        let known = |have: &DocumentFont| {
            (&have.family, have.weight, have.italic) == (&font.family, font.weight, font.italic)
        };
        if !fonts.iter().any(known)
            && let Some(asset) = library.assets.get(&font.asset)
        {
            let key = names.id(&font.asset)?;
            assets.insert(key.clone(), asset);
            fonts.push(DocumentFont {
                asset: key,
                ..font.clone()
            });
        }
    }
    let assets_seen: Vec<_> = assets.iter().map(|(id, a)| (id, a.data.len())).collect();
    let mut content = serde_json::to_string(&(
        &wanted,
        &new_variables,
        &library.design.themes,
        &families,
        assets_seen,
    ))
    .map_err(|e| e.to_string())?;
    // Links from before there were styles stay up to date.
    if !new_styles.is_empty() {
        content.push_str(&serde_json::to_string(&new_styles).map_err(|e| e.to_string())?);
    }
    if !new_motion.is_empty() {
        content.push_str(&serde_json::to_string(&new_motion).map_err(|e| e.to_string())?);
    }
    link.digest = hash(&content);
    let mark = |value: &dyn Fn() -> Result<Value, String>| Ok::<_, String>(hash(&value()?.to_string()));
    for (name, variable) in &new_variables {
        link.marks.insert(name.clone(), mark(&|| to_value(variable))?);
    }
    for (name, style) in &new_styles {
        link.marks.insert(name.clone(), mark(&|| to_value(style))?);
    }
    for root in &roots {
        link.marks.insert(root.clone(), component_mark(root, &wanted)?);
    }
    let present = doc.pages.iter().any(|p| p.id == page);
    let same = old.is_some_and(|old| {
        present && old.digest == link.digest && old.source == link.source && old.name == link.name
    });

    // Follow what the library renamed before comparing anything.
    let none = Vec::new();
    let copied = old.map_or(&none, |link| &link.variables);
    let moved_variables = renames(
        &names,
        copied,
        &doc.design.variables,
        &new_variables,
        |variable| variable.origin.as_ref(),
        |a, b| a.kind == b.kind,
    );
    let copied = old.map_or(&none, |link| &link.styles);
    let moved_styles = renames(
        &names,
        copied,
        &doc.design.styles,
        &new_styles,
        |style| style.origin.as_ref(),
        |a, b| a.kind == b.kind,
    );
    let rename = Document::rename_variable;
    let (mut renaming, moved) = carry(doc, &moved_variables, rename)?;
    let (more, moved) = carry(&moved, &moved_styles, Document::rename_style)?;
    renaming.extend(more);
    let doc = &moved;

    // What is here now, and what has to stay because the document uses it.
    let prefix = format!("{id}.");
    let current_roots: Vec<&String> = doc
        .roots
        .iter()
        .filter(|root| root.starts_with(&prefix) && doc.nodes[*root].page_id == page)
        .collect();
    let mut current: BTreeMap<&str, &Node> = BTreeMap::new();
    for root in &current_roots {
        for node in subtree(&doc.nodes, root) {
            current.insert(&node.id, node);
        }
    }
    let copy_root = |root: &&'_ String| before.nodes[*root].page_id == page;
    let copies = before.roots.iter().filter(|root| root.starts_with(&prefix));
    let copies = copies.filter(copy_root).flat_map(|root| {
        let inside = subtree(&before.nodes, root).into_iter();
        inside.map(move |node| (node.id.as_str(), root.as_str()))
    });
    let impact = Impact {
        doc: before,
        usage: Usage::of(before),
        copies: copies.collect(),
    };
    let mut review: Vec<LibraryChange> = Vec::new();
    // The version both sides came from. A link that is up to date has it even without marks.
    let base = |name: &str| {
        let own = old.and_then(|old| old.marks.get(name));
        own.or_else(|| link.marks.get(name).filter(|_| same))
    };
    let mut versions = BTreeMap::new();
    let mut compare = |id: &str, past: &str, here: String| {
        let wanted = &link.marks[id];
        let standing = Standing::new(base(past), &here, wanted);
        if standing.edited {
            versions.insert(id.to_owned(), (here, wanted.clone()));
        }
        standing
    };

    // Components edited only here stay as they are.
    let mut edited_roots: BTreeSet<&str> = BTreeSet::new();
    for root in &roots {
        let short = library.nodes.get(&link.components[root]);
        let title = short.map_or_else(|| root.clone(), |node| node.name.clone());
        let mut note = |action, details, layers| {
            review.push(LibraryChange {
                item: LibraryItem::Component,
                action,
                id: root.clone(),
                name: title.clone(),
                was: None,
                details,
                layers,
            });
        };
        if !current.contains_key(root.as_str()) {
            if old.is_some() {
                note(LibraryAction::Added, Vec::new(), Vec::new());
            }
            continue;
        }
        let here = component_mark(root, &before.nodes)?;
        let standing = compare(root, root, here);
        if let Some(action) = standing.action() {
            let details = component_details(root, &doc.nodes, &wanted)?;
            note(action, details, impact.instances(root));
        }
        if standing.stays(root, choices) {
            edited_roots.insert(root);
        }
    }
    for root in &edited_roots {
        let gone: Vec<String> = subtree(&wanted, root).iter().map(|n| n.id.clone()).collect();
        for id in gone {
            wanted.remove(&id);
        }
        for node in subtree(&doc.nodes, root) {
            let mut node = node.clone();
            settle(&mut node)?;
            wanted.insert(node.id.clone(), node);
        }
    }

    let gone_roots: BTreeSet<&str> = current_roots
        .iter()
        .map(|id| id.as_str())
        .filter(|id| !wanted.contains_key(*id))
        .collect();
    let mut holder: HashMap<&str, &str> = HashMap::new();
    for root in &gone_roots {
        for node in subtree(&doc.nodes, root) {
            if node.component {
                holder.insert(&node.id, root);
            }
        }
    }
    let mut kept: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<&Node> = doc
        .nodes
        .values()
        .filter(|node| !current.contains_key(node.id.as_str()))
        .chain(wanted.values())
        .collect();
    while let Some(node) = queue.pop() {
        for root in masters(node).filter_map(|master| holder.get(master)) {
            if kept.insert(root) {
                queue.extend(subtree(&doc.nodes, root));
            }
        }
    }

    let mut out = LibraryPlan {
        page: page.clone(),
        ..LibraryPlan::default()
    };
    let label = |id: &str| {
        let node = doc.nodes.get(id).or_else(|| wanted.get(id));
        node.map_or_else(|| id.to_owned(), |node| node.name.clone())
    };
    let known = |name: &str| old.is_some_and(|old| old.retired.iter().any(|gone| gone == name));
    let mut note_root = |root: &str, action| {
        if !known(root) || action == LibraryAction::Removed {
            review.push(LibraryChange {
                item: LibraryItem::Component,
                action,
                id: root.to_owned(),
                name: label(root),
                was: None,
                details: Vec::new(),
                layers: impact.instances(root),
            });
        }
    };
    for root in &gone_roots {
        if kept.contains(root) {
            link.retired.push((*root).to_owned());
            out.retired.push(label(root));
            note_root(root, LibraryAction::Retired);
            // A retired copy may still be another library's or family's member under its old ID.
            for node in subtree(&doc.nodes, root).iter().filter(|n| n.component) {
                let source = node.id[prefix.len()..].to_owned();
                link.components.insert(node.id.clone(), source);
            }
        } else {
            out.removed.push(label(root));
            note_root(root, LibraryAction::Removed);
        }
    }
    let retained: BTreeSet<&str> = kept
        .iter()
        .flat_map(|root| subtree(&doc.nodes, root))
        .map(|node| node.id.as_str())
        .collect();

    let mut variable_changes = Patch::new();
    let mut style_changes = Patch::new();
    let reverse = |moved: &BTreeMap<String, String>, name: &str| {
        let from = moved.iter().find(|(_, to)| *to == name);
        from.map(|(from, _)| from.clone())
    };
    for (name, wanted) in &new_variables {
        let was = reverse(&moved_variables, name);
        let past = was.as_deref().unwrap_or(name);
        let short = name[id.len() + 1..].to_owned();
        let mut note = |action, details, layers| {
            review.push(LibraryChange {
                item: LibraryItem::Variable,
                action,
                id: name.clone(),
                name: short.clone(),
                was: was.clone(),
                details,
                layers,
            });
        };
        let Some(here) = before.design.variables.get(past) else {
            variable_changes.insert(name.clone(), json!(wanted));
            if old.is_some() {
                note(LibraryAction::Added, Vec::new(), Vec::new());
            }
            continue;
        };
        let standing = compare(name, past, mark(&|| to_value(here))?);
        // An alias to something renamed is not a different value.
        let mut plain = here.clone();
        for entry in &mut plain.values {
            if let Term::Alias(target) = &mut entry.value
                && let Some(to) = moved_variables.get(&target.alias)
            {
                target.alias.clone_from(to);
            }
        }
        let details = variable_details(&plain, wanted);
        match standing.action() {
            Some(LibraryAction::Changed) if was.is_some() => {
                note(LibraryAction::Renamed, details, impact.variable(past));
            }
            Some(LibraryAction::Changed) if details.is_empty() => {}
            Some(action) => note(action, details, impact.variable(past)),
            None => {}
        }
        if !standing.stays(name, choices) && doc.design.variables.get(name) != Some(wanted) {
            variable_changes.insert(name.clone(), json!(wanted));
        }
    }
    for (name, wanted) in &new_styles {
        let was = reverse(&moved_styles, name);
        let past = was.as_deref().unwrap_or(name);
        let short = name[id.len() + 1..].to_owned();
        let mut note = |action, details, layers| {
            review.push(LibraryChange {
                item: LibraryItem::Style,
                action,
                id: name.clone(),
                name: short.clone(),
                was: was.clone(),
                details,
                layers,
            });
        };
        let Some(here) = before.design.styles.get(past) else {
            style_changes.insert(name.clone(), json!(wanted));
            if old.is_some() {
                note(LibraryAction::Added, Vec::new(), Vec::new());
            }
            continue;
        };
        let standing = compare(name, past, mark(&|| to_value(here))?);
        let mut plain = here.clone();
        for variable in plain.bindings.values_mut() {
            if let Some(to) = moved_variables.get(variable) {
                variable.clone_from(to);
            }
        }
        let details = style_details(&plain, wanted);
        match standing.action() {
            Some(LibraryAction::Changed) if was.is_some() => {
                note(LibraryAction::Renamed, details, impact.style(past));
            }
            Some(LibraryAction::Changed) if details.is_empty() => {}
            Some(action) => note(action, details, impact.style(past)),
            None => {}
        }
        if !standing.stays(name, choices) && doc.design.styles.get(name) != Some(wanted) {
            style_changes.insert(name.clone(), json!(wanted));
        }
    }

    // Variables and styles the library dropped go too, unless something here still needs them.
    let stale = |copied: Option<&Vec<String>>, wanted: &dyn Fn(&str) -> bool, here: &dyn Fn(&str) -> bool| {
        let copied = copied.into_iter().flatten();
        let gone = copied.filter(|name| !wanted(name) && here(name));
        gone.cloned().collect::<Vec<String>>()
    };
    let stale_variables = stale(
        old.map(|old| &old.variables),
        &|name| new_variables.contains_key(name),
        &|name| doc.design.variables.contains_key(name),
    );
    let stale_styles = stale(
        old.map(|old| &old.styles),
        &|name| new_styles.contains_key(name),
        &|name| doc.design.styles.contains_key(name),
    );
    if !stale_variables.is_empty() || !stale_styles.is_empty() {
        let own = doc.nodes.values().filter(|node| {
            let id = node.id.as_str();
            !current.contains_key(id) || retained.contains(id) || edited_roots.contains(impact.copies.get(id).unwrap_or(&""))
        });
        let mut needed: BTreeSet<String> = own.flat_map(shared).collect();
        for (name, style) in &doc.design.styles {
            if !stale_styles.contains(name) || needed.contains(name) {
                needed.extend(style.bindings.values().cloned());
            }
        }
        let others = doc.design.variables.iter();
        let others = others.filter(|(name, _)| !stale_variables.contains(name));
        needed.extend(others.flat_map(|(_, v)| v.aliases().map(str::to_owned)));
        let mut queue: Vec<String> = needed.iter().cloned().collect();
        while let Some(name) = queue.pop() {
            let Some(variable) = doc.design.variables.get(&name) else {
                continue;
            };
            for alias in variable.aliases() {
                if needed.insert(alias.to_owned()) {
                    queue.push(alias.to_owned());
                }
            }
        }
        let variables = stale_variables.into_iter().map(|name| (LibraryItem::Variable, name));
        let styles = stale_styles.into_iter().map(|name| (LibraryItem::Style, name));
        for (item, name) in variables.chain(styles) {
            let (list, changes, layers) = match item {
                LibraryItem::Style => (&mut link.styles, &mut style_changes, impact.style(&name)),
                _ => (&mut link.variables, &mut variable_changes, impact.variable(&name)),
            };
            let action = if needed.contains(&name) {
                list.push(name.clone());
                link.retired.push(name.clone());
                out.retired.push(name.clone());
                LibraryAction::Retired
            } else {
                changes.insert(name.clone(), Value::Null);
                out.removed.push(name.clone());
                LibraryAction::Removed
            };
            if action == LibraryAction::Removed || !known(&name) {
                review.push(LibraryChange {
                    item,
                    action,
                    name: name[id.len() + 1..].to_owned(),
                    id: name,
                    was: None,
                    details: Vec::new(),
                    layers,
                });
            }
        }
    }
    for (axis, values) in themes.iter().filter(|_| old.is_some()) {
        let here = before.design.themes.get(axis);
        if here != Some(values) {
            review.push(LibraryChange {
                item: LibraryItem::Theme,
                action: if here.is_some() {
                    LibraryAction::Changed
                } else {
                    LibraryAction::Added
                },
                id: axis.clone(),
                name: axis.clone(),
                was: None,
                details: vec![Difference {
                    label: String::new(),
                    before: here.map(|here| here.join(", ")).unwrap_or_default(),
                    after: values.join(", "),
                }],
                layers: Vec::new(),
            });
        }
    }
    review.sort_by(|a, b| (a.action, a.item, &a.name).cmp(&(b.action, b.item, &b.name)));
    out.review = review;
    let mut family_changes = Patch::new();
    for key in doc.design.families.keys() {
        if key.starts_with(&prefix) && !families.contains_key(key) {
            family_changes.insert(key.clone(), Value::Null);
        }
    }
    for (key, family) in &families {
        family_changes.insert(key.clone(), json!(family));
    }

    out.versions = versions;
    // Something the library dropped earlier can go once nothing here uses it.
    let settled = old.is_some_and(|old| old.retired.len() == link.retired.len());
    if same && settled && choices.restore.is_empty() {
        return Ok(LibraryPlan {
            review: out.review,
            versions: out.versions,
            ..LibraryPlan::default()
        });
    }

    out.commands.push(Command::DocumentScope);
    out.commands.extend(renaming);
    if !present {
        out.commands.push(Command::CreatePage {
            id: page.clone(),
            name: format!("{name} library"),
        });
    } else if old.is_some_and(|old| old.name != name) {
        out.commands.push(Command::RenamePage {
            id: page.clone(),
            name: format!("{name} library"),
        });
    }
    for (key, asset) in assets {
        if doc.assets.get(&key) != Some(asset) {
            out.commands.push(Command::PutAsset {
                id: key,
                asset: asset.clone(),
            });
        }
    }
    let mut metadata = json!({
        "design": {
            "themes": themes,
            "variables": variable_changes,
            "styles": style_changes,
            "families": family_changes,
            "libraries": { id: link },
        },
    });
    let own = doc.nodes.values().filter(|node| {
        let id = node.id.as_str();
        let root = impact.copies.get(id).copied().unwrap_or_default();
        !current.contains_key(id) || retained.contains(id) || edited_roots.contains(root)
    });
    let motion_changes = motion::changes(doc, &names, &new_motion, own);
    if !motion_changes.is_empty() {
        metadata["design"]["motion_styles"] = json!(motion_changes);
    }
    if fonts != doc.fonts {
        metadata["fonts"] = json!(fonts);
    }
    if let Value::Object(patch) = metadata {
        out.commands.push(Command::SetDocument { patch });
    }

    let relisted = sync(doc, &roots, &wanted, &current, &mut out)?;
    for root in gone_roots.iter().filter(|root| !kept.contains(*root)) {
        out.commands.push(Command::Delete {
            id: (*root).to_owned(),
        });
    }

    // What this document changed on its instances, for the layers that are not simply still there.
    let mut after = doc.clone();
    after
        .nodes
        .retain(|id, _| !current.contains_key(id.as_str()) || retained.contains(id.as_str()));
    after.nodes.extend(wanted.clone());
    after
        .design
        .families
        .retain(|key, _| !key.starts_with(&prefix));
    after.design.families.extend(families);
    let replaced = |id: &str| {
        relisted.contains(id)
            || doc.nodes.get(id).is_some_and(|old| {
                let new = after.nodes.get(id);
                new.is_none_or(|new| (new.kind, &new.master) != (old.kind, &old.master))
            })
    };
    let mut kept = Kept::default();
    for node in doc.nodes.values() {
        let ours = !current.contains_key(node.id.as_str()) || retained.contains(node.id.as_str());
        let Some(master) = node.master.as_ref().filter(|_| ours) else {
            continue;
        };
        let mut lost = Vec::new();
        let next = doc.refitted(node, &after, &mut lost);
        let known = |patch: &Patch| node.overrides.values().any(|old| old == patch);
        if doc.passes(node, &replaced) || !next.overrides.values().all(known) {
            kept.add(doc, &after, node, master, &next);
        }
        out.lost.extend(
            lost.into_iter()
                .map(|layer| format!("{}/{layer}", node.name)),
        );
    }
    out.commands.extend(kept.resets);
    out.commands.extend(kept.contents);
    out.commands.extend(kept.overrides);
    Ok(out)
}

/// What instances changed, written where their layers are after a refresh. Paths that lead nowhere
/// are cleared first and content comes before what is said about it, so every step resolves.
#[derive(Default)]
struct Kept {
    resets: Vec<Command>,
    contents: Vec<Command>,
    overrides: Vec<Command>,
}

impl Kept {
    fn add(&mut self, doc: &Document, after: &Document, node: &Node, master: &str, next: &Node) {
        let moved = |path: &String| doc.carried(node, path, after, master);
        let gone = node.design.replacements.keys().filter_map(moved);
        let mut contents: Patch = gone.map(|path| (path, Value::Null)).collect();
        for (path, content) in &next.design.replacements {
            contents.insert(path.clone(), json!(content));
        }
        if !contents.is_empty() {
            let change = json!({ "design": { "replacements": contents } });
            self.contents.push(set_layer(&node.id, change));
        }
        let overrides = node.overrides.keys().filter(|path| *path != master);
        let gone = overrides
            .filter_map(moved)
            .filter(|path| !next.overrides.contains_key(path));
        self.resets.extend(gone.map(|path| Command::Reset {
            id: node.id.clone(),
            target: Some(path),
        }));
        let overrides = next.overrides.iter();
        self.overrides
            .extend(overrides.map(|(target, patch)| Command::Override {
                id: node.id.clone(),
                target: target.clone(),
                patch: patch.clone(),
            }));
    }
}

/// Turns the current copies into the wanted ones, keeping every layer that is in both. Returns the
/// instances whose own changes start over.
fn sync(
    doc: &Document,
    roots: &[String],
    wanted: &BTreeMap<String, Node>,
    current: &BTreeMap<&str, &Node>,
    out: &mut LibraryPlan,
) -> Result<BTreeSet<String>, String> {
    let mut restarted = BTreeSet::new();
    let mut parents: HashMap<&str, Option<&str>> = HashMap::new();
    let mut lists: HashMap<Option<&str>, Vec<&str>> = HashMap::new();
    for node in current.values() {
        let children: Vec<&str> = node.children.iter().map(String::as_str).collect();
        parents.extend(children.iter().map(|c| (*c, Some(node.id.as_str()))));
        lists.insert(Some(&node.id), children);
    }
    // A layer that changed its kind cannot be patched, so it starts over with its content.
    let mut fresh: BTreeSet<&str> = BTreeSet::new();
    for (id, node) in wanted {
        match current.get(id.as_str()) {
            Some(old) if old.kind == node.kind => {}
            Some(_) => fresh.extend(subtree(&doc.nodes, id).iter().map(|n| n.id.as_str())),
            None => {
                fresh.insert(id);
            }
        }
    }
    for id in &fresh {
        let topmost = parents
            .get(id)
            .copied()
            .flatten()
            .is_none_or(|parent| !fresh.contains(parent));
        if current.contains_key(id) && topmost {
            out.commands.push(Command::Delete {
                id: (*id).to_owned(),
            });
            if let Some(siblings) = lists.get_mut(&parents.get(id).copied().flatten()) {
                siblings.retain(|other| other != id);
            }
        }
    }

    let mut settled = Vec::new();
    let mut changed: BTreeSet<&str> = BTreeSet::new();
    for root in roots {
        let mut stack: Vec<(&str, Option<&str>, usize)> = vec![(root, None, 0)];
        while let Some((id, parent, index)) = stack.pop() {
            let node = &wanted[id];
            if fresh.contains(id) || !current.contains_key(id) {
                let mut bare = node.clone();
                bare.children.clear();
                out.commands.push(Command::Create {
                    node: bare,
                    parent: parent.map(str::to_owned),
                    index: parent.map(|_| index),
                });
                if parent.is_some() {
                    lists.entry(parent).or_default().insert(index, id);
                    changed.insert(root);
                }
                lists.insert(Some(id), Vec::new());
            } else {
                let from = parents.get(id).copied().flatten();
                if from != parent {
                    out.commands.push(Command::Reparent {
                        id: id.into(),
                        parent: parent.map(str::to_owned),
                        index: parent.map(|_| index),
                    });
                    lists.entry(from).or_default().retain(|other| *other != id);
                    if parent.is_some() {
                        lists.entry(parent).or_default().insert(index, id);
                    }
                    changed.insert(root);
                } else if parent.is_some() {
                    let list = lists.entry(parent).or_default();
                    if list.get(index) != Some(&id) {
                        out.commands.push(Command::Reorder {
                            id: id.into(),
                            index,
                        });
                        list.retain(|other| *other != id);
                        list.insert(index, id);
                        changed.insert(root);
                    }
                }
                settled.push((root.as_str(), id));
            }
            let children = node.children.iter().enumerate().rev();
            stack.extend(children.map(|(index, child)| (child.as_str(), Some(id), index)));
        }
        if !current.contains_key(root.as_str()) {
            out.added.push(wanted[root].name.clone());
        }
    }
    for (id, node) in current {
        let doomed = !wanted.contains_key(*id) && !fresh.contains(id);
        let parent = parents.get(id).copied().flatten();
        if doomed
            && parent.is_some_and(|parent| wanted.contains_key(parent))
            && !fresh.contains(parent.unwrap_or_default())
        {
            out.commands.push(Command::Delete {
                id: node.id.clone(),
            });
        }
    }
    for (root, id) in settled {
        let new = &wanted[id];
        let mut old = (*current[id]).clone();
        settle(&mut old)?;
        let before = out.commands.len();
        if old.master != new.master
            && let Some(master) = &new.master
        {
            out.commands.push(Command::SwapComponent {
                id: id.into(),
                master: master.clone(),
            });
        }
        let relisted = old.overrides != new.overrides || old.master != new.master;
        if relisted {
            restarted.insert(id.to_owned());
            out.commands.push(Command::Reset {
                id: id.into(),
                target: None,
            });
            // Resetting also returns the size and the replaced content to the component's.
            old.width = f32::NAN;
            old.height = f32::NAN;
            old.design.replacements.clear();
        }
        let patch = difference(&old, new)?;
        if !patch.is_empty() {
            out.commands.push(Command::Update {
                id: id.into(),
                patch,
            });
        }
        if relisted {
            for (target, patch) in &new.overrides {
                out.commands.push(Command::Override {
                    id: id.into(),
                    target: target.clone(),
                    patch: patch.clone(),
                });
            }
        }
        if out.commands.len() > before {
            changed.insert(root);
        }
    }
    out.updated = changed
        .into_iter()
        .filter(|root| current.contains_key(root))
        .map(|root| wanted[root].name.clone())
        .collect();
    Ok(restarted)
}

/// Stops following a library. Its components and variables stay as this document's own.
pub fn unlink(doc: &Document, id: &str) -> Result<Vec<Command>, String> {
    let link = doc
        .design
        .libraries
        .get(id)
        .ok_or_else(|| format!("There is no library {id}"))?;
    let mut commands = vec![
        Command::DocumentScope,
        set_design(json!({ "libraries": { id: null } })),
    ];
    let copies = doc.roots.iter().filter(|root| {
        doc.nodes[*root].page_id == link.page && link.components.contains_key(*root)
    });
    commands.extend(copies.map(|root| set_layer(root, json!({ "locked": false }))));
    Ok(commands)
}
