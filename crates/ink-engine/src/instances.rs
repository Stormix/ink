use std::collections::BTreeMap;

use ink_model::{Document, Kind, Level, Node, Patch, Step, instance_owns};
use serde_json::{Value, json};

use crate::record::parents;

/// Whether an instance holds a property itself. Everything else comes from its component.
///
/// Takes a property such as `x`, or one part of a section such as `flow.absolute`.
pub fn is_own(field: &str) -> bool {
    let section = field.split_once('.').map_or(field, |(section, _)| section);
    field != "flow.include_stroke" && instance_owns(section)
}

/// The component layer behind a path, or `None` when the path leads into replaced content.
pub fn source<'a>(doc: &'a Document, instance: &'a Node, target: &str) -> Option<&'a Node> {
    let trace = doc.trace(instance, target)?;
    let held = |step: &Step| matches!(step, Step::Held { .. });
    let mut steps = trace.levels.iter().flat_map(|level| &level.steps);
    (!steps.any(held)).then_some(trace.node)
}

/// Whether an override path of an instance leads to a layer.
pub fn reaches(doc: &Document, instance: &Node, target: &str) -> bool {
    doc.trace(instance, target).is_some()
}

/// Overrides and replaced content remembered by target identity while a command restructures
/// components.
pub struct Overrides(Vec<(String, Remembered)>);

/// What one instance says about the layers below it.
struct Remembered {
    paths: Vec<Path>,
    /// Instances inside its replaced content, by content path and layer.
    held: Vec<(String, String, Remembered)>,
}

struct Path {
    key: String,
    /// Replaced content at this path, rather than an override.
    content: bool,
    levels: Vec<Level>,
}

/// An instance that became ordinary layers. `copies` maps its sources to them, and the content it
/// held by path after a slash.
struct Detached<'a> {
    id: &'a str,
    copies: &'a BTreeMap<String, String>,
}

impl Remembered {
    fn read(doc: &Document, node: &Node) -> Option<Self> {
        let contents = &node.design.replacements;
        let overrides = node.overrides.keys();
        let paths = overrides
            .filter(|key| Some(*key) != node.master.as_ref())
            .map(|key| (key, false))
            .chain(contents.keys().map(|key| (key, true)))
            .filter_map(|(key, content)| {
                Some(Path {
                    key: key.clone(),
                    content,
                    levels: doc.trace(node, key)?.levels,
                })
            })
            .collect();
        let held = contents
            .iter()
            .flat_map(|(path, content)| content.nodes.values().map(move |inner| (path, inner)))
            .filter_map(|(path, inner)| {
                Some((path.clone(), inner.id.clone(), Self::read(doc, inner)?))
            })
            .collect();
        let found = Self { paths, held };
        (!found.paths.is_empty() || !found.held.is_empty()).then_some(found)
    }

    fn write(self, tree: &Tree, node: &mut Node) {
        for (path, id, remembered) in self.held {
            let content = node.design.replacements.get_mut(&path);
            if let Some(inner) = content.and_then(|content| content.nodes.get_mut(&id)) {
                remembered.write(tree, inner);
            }
        }
        let Some(master) = node.master.clone() else {
            return;
        };
        let held = |level: &Level| level.steps.iter().any(|s| matches!(s, Step::Held { .. }));
        // Content can go while the layers around it stay, so paths into it are followed again.
        let mut inside = Vec::new();
        let mut moved = Vec::new();
        for path in self.paths {
            let new = tree.path(&master, &path.levels);
            if let Some(new) = new.as_ref().filter(|_| path.levels.iter().any(held)) {
                inside.push((new.clone(), path.content));
            }
            if new.as_ref() != Some(&path.key) {
                moved.push((new, path));
            }
        }
        // Remove every old key first, because one layer's new path can be another's old one.
        let mut overrides = Vec::new();
        let mut contents = Vec::new();
        for (new, Path { key, content, .. }) in moved {
            if content {
                contents.extend(node.design.replacements.remove(&key).zip(new));
            } else {
                overrides.extend(node.overrides.remove(&key).zip(new));
            }
        }
        node.overrides
            .extend(overrides.into_iter().map(|(patch, path)| (path, patch)));
        node.design
            .replacements
            .extend(contents.into_iter().map(|(held, path)| (path, held)));
        // What is said about content depends on the content, which can sit in other content.
        inside.sort_by_key(|(path, content)| (!content, path.len()));
        for (path, content) in inside {
            if tree.doc.trace(node, &path).is_some() {
                continue;
            }
            if content {
                node.design.replacements.remove(&path);
            } else {
                node.overrides.remove(&path);
            }
        }
    }
}

/// The document after a command, for finding where layers went.
struct Tree<'a> {
    doc: &'a Document,
    parents: BTreeMap<&'a str, Option<&'a str>>,
    detached: Option<Detached<'a>>,
}

impl Tree<'_> {
    fn path(&self, master: &str, levels: &[Level]) -> Option<String> {
        let mut out: Vec<String> = Vec::new();
        let mut root = self.doc.component_base(master)?;
        let mut tip: Option<String> = None;
        let mut below: Vec<String> = Vec::new();
        for (index, level) in levels.iter().enumerate() {
            let copies = self
                .detached
                .as_ref()
                .filter(|detached| level.chain.iter().any(|id| id == detached.id))
                .map(|detached| detached.copies);
            let opened = self
                .detached
                .as_ref()
                .is_some_and(|detached| level.chain.first().is_some_and(|id| id == detached.id));
            // The detached instance is an ordinary layer now, so the path runs through it.
            if index > 0 && !opened {
                self.climb(tip.take().as_deref(), root, &mut out)?;
                out.append(&mut below);
                root = self.doc.component_base(&level.master)?;
            }
            for step in &level.steps {
                match step {
                    Step::Layer(id) => {
                        let copy = copies.and_then(|copies| copies.get(id));
                        tip = Some(copy.unwrap_or(id).clone());
                    }
                    Step::Held { by, path, segments } => {
                        let baked = self
                            .detached
                            .as_ref()
                            .filter(|detached| by.iter().any(|id| id == detached.id))
                            .and_then(|detached| detached.copies.get(&format!("/{path}")));
                        match baked {
                            Some(copy) => tip = Some(copy.clone()),
                            None => below.extend(segments.iter().cloned()),
                        }
                    }
                }
            }
        }
        self.climb(tip.as_deref(), root, &mut out)?;
        out.append(&mut below);
        Some(out.join("/"))
    }

    /// Adds the way from a component's base down to a layer in it.
    fn climb(&self, tip: Option<&str>, root: &Node, out: &mut Vec<String>) -> Option<()> {
        let start = out.len();
        let mut current = tip;
        while let Some(id) = current.filter(|id| *id != root.id) {
            out.push(id.to_owned());
            current = Some((*self.parents.get(id)?)?);
        }
        out[start..].reverse();
        Some(())
    }
}

impl Overrides {
    pub fn remember(doc: &Document) -> Self {
        let instances = doc.nodes.values().filter(|node| node.master.is_some());
        Self(
            instances
                .filter_map(|node| Some((node.id.clone(), Remembered::read(doc, node)?)))
                .collect(),
        )
    }

    /// Rewrites override paths to follow their layers and drops those whose layer left.
    ///
    /// `detached` names an instance that became ordinary layers and maps its sources to copies.
    pub fn restore(self, doc: &mut Document, detached: Option<(&str, &BTreeMap<String, String>)>) {
        let tree = Tree {
            doc,
            parents: parents(doc),
            detached: detached.map(|(id, copies)| Detached { id, copies }),
        };
        let mut changed = Vec::new();
        for (id, remembered) in self.0 {
            let Some(node) = tree.doc.nodes.get(&id) else {
                continue;
            };
            let mut next = node.clone();
            remembered.write(&tree, &mut next);
            if next != *node {
                changed.push(next);
            }
        }
        for node in changed {
            doc.nodes.insert(node.id.clone(), node);
        }
    }
}

/// Writes properties of the instance's root to wherever they take effect.
pub fn set_root(node: &mut Node, patch: Patch) -> Result<(), String> {
    node.set_root(patch)
}

/// Builds the ordinary layers that replace an instance. Nested instances stay instances.
///
/// Returns the new nodes, the root first, and the copy made of each source layer. Layers of
/// replaced content are named by their path after a slash, since their IDs can repeat.
pub fn detach(
    doc: &Document,
    instance: &Node,
    mut name: impl FnMut(&str) -> String,
) -> Result<(Vec<Node>, BTreeMap<String, String>), String> {
    let instance = doc.flattened(instance)?;
    let (_, base) = doc.component_chain(&instance)?;
    let contents = &instance.design.replacements;
    let mut root = base.clone();
    doc.adopt(&mut root, &instance);
    if let Some(patch) = instance.overrides.get(&base.id) {
        root = root.patched(patch)?;
    }
    root.id.clone_from(&instance.id);
    root.component = instance.component;
    plain(&mut root);

    let mut copies = BTreeMap::new();
    let mut nodes = Vec::new();
    let mut stack = vec![(root, String::new(), None)];
    while let Some((mut node, prefix, mut pool)) = stack.pop() {
        if let Some(content) = contents.get(&prefix).filter(|content| !content.whole) {
            node.children.clone_from(&content.roots);
            pool = Some(content);
        }
        for child in &mut node.children {
            let path = if prefix.is_empty() {
                child.clone()
            } else {
                format!("{prefix}/{child}")
            };
            let whole = contents.get(&path).filter(|content| content.whole);
            let inside = whole.or(pool);
            let source = match (whole, pool) {
                (Some(content), _) => content.roots.first().and_then(|id| content.nodes.get(id)),
                (None, Some(content)) => content.nodes.get(child),
                (None, None) => doc.nodes.get(child),
            }
            .ok_or_else(|| format!("missing layer {child}"))?;
            let mut copy = Node {
                id: name(child),
                component: false,
                ..source.clone()
            };
            if source.kind == Kind::Instance {
                copy.fold(&instance, &path)?;
            } else {
                if let Some(patch) = instance.overrides.get(&path) {
                    copy = copy.patched(patch)?;
                }
                plain(&mut copy);
            }
            let known = if inside.is_none() {
                child.clone()
            } else {
                format!("/{path}")
            };
            copies.insert(known, copy.id.clone());
            child.clone_from(&copy.id);
            stack.push((copy, path, inside));
        }
        nodes.push(node);
    }
    Ok((nodes, copies))
}

/// Where a layer is after `detach`, by its expanded path, if it was in that instance.
pub fn detached_path(
    path: &str,
    instance: &str,
    copies: &BTreeMap<String, String>,
) -> Option<String> {
    let segments: Vec<&str> = path.split('/').collect();
    let at = segments.iter().position(|segment| *segment == instance)?;
    let (outer, inside) = segments.split_at(at + 1);
    let copy = |index: usize| {
        let held = format!("/{}", inside[..=index].join("/"));
        copies.get(&held).or_else(|| copies.get(inside[index]))
    };
    // Layers of nested instances keep their names.
    let found: Vec<&str> = (0..inside.len())
        .map_while(|index| copy(index).map(String::as_str))
        .collect();
    let last = *found.last()?;
    let rest = &inside[found.len()..];
    // Outside instances, a layer goes by its own ID alone.
    let new = if at == 0 {
        vec![last]
    } else {
        [outer, &found].concat()
    };
    Some([&new, rest].concat().join("/"))
}

/// Drops what only means something inside a component. Variables and themes stay.
fn plain(node: &mut Node) {
    node.design.slot = None;
    node.design.replacements.clear();
    node.design.properties.clear();
    node.script = None;
}

/// Points a copied instance at copied components, including inside its override paths.
pub fn relink(doc: &Document, node: &mut Node, copies: &BTreeMap<String, String>) {
    doc.relink(node, copies);
}

/// A size patch that also scales the drawing, because path coordinates are never stretched.
/// With a viewBox they are, so the drawing stays as it is.
pub fn scaled_path(node: &Node, patch: &Patch) -> Result<Option<Value>, String> {
    let resized = patch.contains_key("width") || patch.contains_key("height");
    let framed = node.view_box.is_some() || patch.contains_key("view_box");
    if node.kind != Kind::Path || framed || !resized || patch.contains_key("path") {
        return Ok(None);
    }
    let new = node.patched(patch)?;
    let ratio = |new: f32, old: f32| if old > 0. && new > 0. { new / old } else { 1. };
    let (x, y) = (ratio(new.width, node.width), ratio(new.height, node.height));
    if x == 1. && y == 1. {
        return Ok(None);
    }
    let mut path = node.path.clone();
    ink_paths::scale(&mut path, x, y);
    Ok(Some(json!(path)))
}
