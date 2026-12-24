//! Where variables and styles are used, directly and through one another.

use super::*;
use serde_json::json;

/// What layers name in `design.bindings` or `design.styles`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shared {
    Bindings,
    Styles,
}

impl Shared {
    fn section(self) -> &'static str {
        match self {
            Self::Bindings => "bindings",
            Self::Styles => "styles",
        }
    }

    fn own(self, design: &NodeDesign) -> Vec<(String, String)> {
        match self {
            Self::Bindings => {
                let entries = design.bindings.iter();
                entries.map(|(p, name)| (p.clone(), name.clone())).collect()
            }
            Self::Styles => {
                let entries = design.styles.iter();
                let key = |kind| json!(kind).as_str().unwrap_or_default().to_owned();
                entries
                    .map(|(kind, name)| (key(kind), name.clone()))
                    .collect()
            }
        }
    }
}

/// One place that names a variable or a style.
pub(super) struct Mention {
    /// The layer, with the path to it when it is inside an instance.
    pub layer: String,
    /// The property, or the kind of style.
    pub property: String,
    pub name: String,
    /// Whether it is in content an instance holds, which is stored and changed as a whole.
    pub held: bool,
}

fn mention(node: &Node, at: &str, held: bool, what: Shared, out: &mut Vec<Mention>) {
    let mut add = |layer: &str, property: &str, name: &str| {
        out.push(Mention {
            layer: layer.into(),
            property: property.into(),
            name: name.into(),
            held,
        });
    };
    for (property, name) in what.own(&node.design) {
        add(at, &property, &name);
    }
    for (target, patch) in &node.overrides {
        let named = patch
            .get("design")
            .and_then(|design| design.get(what.section())?.as_object());
        let layer = if Some(target) == node.master.as_ref() {
            at.to_owned()
        } else {
            format!("{at}/{target}")
        };
        for (property, name) in named.into_iter().flatten() {
            if let Some(name) = name.as_str() {
                add(&layer, property, name);
            }
        }
    }
    for (path, content) in &node.design.replacements {
        for (inner, place) in held_layers(content, &format!("{at}/{path}")) {
            mention(inner, &place, true, what, out);
        }
    }
}

/// The layers of replaced content, with their IDs in the expanded document.
pub(super) fn held_layers<'a>(content: &'a Replacement, at: &str) -> Vec<(&'a Node, String)> {
    let mut out = Vec::new();
    let place = |id: &String| {
        if content.whole {
            at.to_owned()
        } else {
            format!("{at}/{id}")
        }
    };
    let mut stack: Vec<_> = content.roots.iter().map(|id| (id, place(id))).collect();
    while let Some((id, place)) = stack.pop() {
        if let Some(node) = content.nodes.get(id) {
            let children = node.children.iter();
            stack.extend(children.map(|child| (child, format!("{place}/{child}"))));
            out.push((node, place));
        }
    }
    out
}

/// Renames, or drops, what a layer in held content names. True when something changed.
fn rewrite(node: &mut Node, what: Shared, from: &str, to: Option<&str>) -> bool {
    fn swap<K: Ord>(map: &mut BTreeMap<K, String>, from: &str, to: Option<&str>) -> bool {
        let used = map.values().any(|name| name == from);
        map.retain(|_, name| {
            if name == from
                && let Some(to) = to
            {
                *name = to.into();
            }
            name != from
        });
        used
    }
    let mut changed = match what {
        Shared::Bindings => swap(&mut node.design.bindings, from, to),
        Shared::Styles => swap(&mut node.design.styles, from, to),
    };
    for patch in node.overrides.values_mut() {
        let named = patch
            .get_mut("design")
            .and_then(|design| design.get_mut(what.section())?.as_object_mut());
        for name in named.into_iter().flat_map(|named| named.values_mut()) {
            if name.as_str() == Some(from) {
                *name = json!(to);
                changed = true;
            }
        }
    }
    for content in node.design.replacements.values_mut() {
        for inner in content.nodes.values_mut() {
            changed |= rewrite(inner, what, from, to);
        }
    }
    changed
}

/// Which layers, styles and variables follow each variable. Read it once for many variables.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// Layers and the properties that name a variable themselves.
    layers: BTreeMap<String, Vec<(String, String)>>,
    /// Styles and the properties that name a variable themselves.
    styles: BTreeMap<String, Vec<(String, String)>>,
    /// The layers that follow each style.
    styled: BTreeMap<String, Vec<String>>,
    /// The variables that refer to each one, directly or through others.
    followers: BTreeMap<String, BTreeSet<String>>,
}

/// Everything that changes with one variable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reach {
    /// Layers and properties that use the variable itself.
    pub direct: Vec<(String, String)>,
    /// Layers and properties that use it through other variables or styles.
    pub indirect: Vec<(String, String)>,
    pub variables: Vec<String>,
    pub styles: Vec<String>,
}

impl Reach {
    /// Every layer once.
    pub fn layers(&self) -> Vec<&str> {
        let all = self.direct.iter().chain(&self.indirect);
        let ids: BTreeSet<_> = all.map(|(id, _)| id.as_str()).collect();
        ids.into_iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.direct.is_empty()
            && self.indirect.is_empty()
            && self.variables.is_empty()
            && self.styles.is_empty()
    }
}

impl Usage {
    pub fn of(doc: &Document) -> Self {
        let mut out = Self::default();
        for mention in doc.mentions(Shared::Bindings) {
            let place = (mention.layer, mention.property);
            out.layers.entry(mention.name).or_default().push(place);
        }
        for mention in doc.mentions(Shared::Styles) {
            let layers = out.styled.entry(mention.name).or_default();
            layers.push(mention.layer);
        }
        for (name, style) in &doc.design.styles {
            for (path, variable) in &style.bindings {
                let place = (name.clone(), path.clone());
                out.styles.entry(variable.clone()).or_default().push(place);
            }
        }
        let mut direct: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, variable) in &doc.design.variables {
            for target in variable.aliases() {
                direct.entry(target).or_default().push(name);
            }
        }
        for name in doc.design.variables.keys() {
            let mut found = BTreeSet::new();
            let mut stack = vec![name.as_str()];
            while let Some(next) = stack.pop() {
                for follower in direct.get(next).into_iter().flatten() {
                    if found.insert((*follower).to_owned()) {
                        stack.push(follower);
                    }
                }
            }
            if !found.is_empty() {
                out.followers.insert(name.clone(), found);
            }
        }
        out
    }

    /// The variables that refer to one, directly or through others.
    pub fn followers(&self, name: &str) -> impl Iterator<Item = &str> {
        let found = self.followers.get(name).into_iter().flatten();
        found.map(String::as_str)
    }

    pub fn style_layers(&self, name: &str) -> &[String] {
        self.styled.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn reach(&self, name: &str) -> Reach {
        let mut out = Reach {
            direct: self.layers.get(name).cloned().unwrap_or_default(),
            variables: self.followers(name).map(str::to_owned).collect(),
            ..Reach::default()
        };
        let mut styles = BTreeSet::new();
        for variable in std::iter::once(name).chain(self.followers(name)) {
            if variable != name {
                let through = self.layers.get(variable).into_iter().flatten();
                out.indirect.extend(through.cloned());
            }
            for (style, path) in self.styles.get(variable).into_iter().flatten() {
                styles.insert(style.clone());
                let layers = self.style_layers(style).iter();
                let property = path.clone();
                out.indirect
                    .extend(layers.map(|id| (id.clone(), property.clone())));
            }
        }
        out.styles = styles.into_iter().collect();
        out
    }

    /// The properties a variable ends up in, on layers and in styles.
    pub fn properties(&self, name: &str) -> BTreeSet<&str> {
        let names = std::iter::once(name).chain(self.followers(name));
        names
            .flat_map(|name| {
                let layers = self.layers.get(name).into_iter().flatten();
                layers.chain(self.styles.get(name).into_iter().flatten())
            })
            .map(|(_, path)| path.as_str())
            .collect()
    }
}

impl Document {
    pub(super) fn mentions(&self, what: Shared) -> Vec<Mention> {
        let mut out = Vec::new();
        for node in self.nodes.values() {
            mention(node, &node.id, false, what, &mut out);
        }
        out
    }

    /// Commands that rename or drop what content held by instances names.
    pub(super) fn rewrite_held(&self, what: Shared, from: &str, to: Option<&str>) -> Vec<Command> {
        let mut commands = Vec::new();
        for node in self.nodes.values() {
            let mut changes = Patch::new();
            for (path, content) in &node.design.replacements {
                let mut content = content.clone();
                let mut changed = false;
                for inner in content.nodes.values_mut() {
                    changed |= rewrite(inner, what, from, to);
                }
                if changed {
                    changes.insert(path.clone(), json!(content));
                }
            }
            if !changes.is_empty() {
                let change = json!({ "design": { "replacements": changes } });
                commands.push(set_layer(&node.id, change));
            }
        }
        commands
    }

    /// What instances say about one layer of a component: the instance, the path and the patch.
    pub(super) fn overrides_of(&self, id: &str) -> Vec<(&str, &str, &Patch)> {
        let mut out = Vec::new();
        for node in self.nodes.values().filter(|node| node.id != id) {
            for (path, patch) in &node.overrides {
                let layer = match node.master.as_deref() {
                    Some(master) if master == path => Some(master),
                    _ => self
                        .trace(node, path)
                        .filter(|trace| trace.stored)
                        .map(|trace| trace.node.id.as_str()),
                };
                if layer == Some(id) {
                    out.push((node.id.as_str(), path.as_str(), patch));
                }
            }
        }
        out
    }

    /// Everything that changes with a variable.
    pub fn variable_reach(&self, name: &str) -> Reach {
        Usage::of(self).reach(name)
    }

    /// Every instance of a component: its ID, its name and what it is in. Instances in slots and
    /// swaps count too.
    pub fn instances_of(&self, component: &str) -> Vec<(String, String, Option<String>)> {
        fn held(node: &Node, at: &str, component: &str, out: &mut Vec<(String, String, Option<String>)>) {
            for (path, content) in &node.design.replacements {
                for (inner, place) in held_layers(content, &format!("{at}/{path}")) {
                    if inner.master.as_deref() == Some(component) {
                        out.push((place.clone(), inner.name.clone(), Some(node.name.clone())));
                    }
                    held(inner, &place, component, out);
                }
            }
        }
        let mut out = Vec::new();
        let mut own = BTreeMap::new();
        for node in self.nodes.values() {
            if node.master.as_deref() == Some(component) {
                own.insert(node.id.as_str(), node);
            }
            held(node, &node.id, component, &mut out);
        }
        if !own.is_empty() {
            for around in self.nodes.values() {
                for id in &around.children {
                    if let Some(node) = own.remove(id.as_str()) {
                        out.push((id.clone(), node.name.clone(), Some(around.name.clone())));
                    }
                }
            }
            let loose = own.into_values();
            out.extend(loose.map(|node| (node.id.clone(), node.name.clone(), None)));
        }
        out.sort_by_cached_key(|(id, name, around)| {
            (around.clone(), name.to_lowercase(), id.clone())
        });
        out
    }
}
