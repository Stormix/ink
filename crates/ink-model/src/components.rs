use super::*;
use std::sync::Arc;

const MAX_CHAIN: usize = 32;

/// The layers a branch looks its children up in, when an instance supplied them.
type Pool = Option<Arc<Replacement>>;

/// The component some instances show in a running prototype, by their expanded path.
pub type Looks = BTreeMap<String, String>;

/// What `Document::staged` expands to.
pub struct Staged {
    pub nodes: BTreeMap<String, Node>,
    /// The component every instance in it shows, by expanded path.
    pub instances: BTreeMap<String, String>,
}

struct Branch {
    source: String,
    pool: Pool,
    id: String,
    depth: usize,
    theme: Arc<Theme>,
    overrides: BTreeMap<String, Patch>,
    /// Content by path below this layer. An empty path is this layer's own children.
    content: BTreeMap<String, Arc<Replacement>>,
}

/// An instance a path went through, which can hold content for what is below it.
struct Holder<'a> {
    start: usize,
    chain: Vec<(String, &'a Node)>,
}

fn touches_opacity(patch: &Patch) -> bool {
    patch.contains_key("opacity")
        || patch
            .get("design")
            .and_then(|design| design.get("bindings")?.get("opacity"))
            .is_some()
}

impl Document {
    /// The document as drawn: instances become layers and variables become values.
    ///
    /// Layers keep their bindings for inspection. One whose content an instance replaced has it
    /// in `design.replacements` under an empty path.
    pub fn expanded(&self) -> Result<Document, String> {
        let nodes = self.expand_nodes()?;
        Ok(Self {
            nodes,
            ..self.clone_without_nodes()
        })
    }

    fn clone_without_nodes(&self) -> Document {
        Document {
            id: self.id.clone(),
            name: self.name.clone(),
            version: self.version,
            revision: self.revision,
            roots: self.roots.clone(),
            assets: self.assets.clone(),
            pages: self.pages.clone(),
            design: self.design.clone(),
            slides: self.slides.clone(),
            comments: self.comments.clone(),
            fonts: self.fonts.clone(),
            nodes: BTreeMap::new(),
        }
    }

    /// The instances a component is built on, nearest first, and the layer they end at.
    pub fn component_chain<'a>(
        &'a self,
        instance: &'a Node,
    ) -> Result<(Vec<&'a Node>, &'a Node), String> {
        let mut chain = Vec::new();
        let mut base = instance;
        while base.kind == Kind::Instance {
            if chain.len() >= MAX_CHAIN {
                return Err(format!("cyclic component at {}", instance.id));
            }
            chain.push(base);
            let key = base.master.as_deref().ok_or("instance has no master")?;
            base = self
                .nodes
                .get(key)
                .filter(|node| node.component)
                .ok_or_else(|| format!("invalid component {key} for {}", instance.id))?;
        }
        Ok((chain, base))
    }

    /// The layer a component's chain ends at, whose children override paths name.
    pub fn component_base(&self, id: &str) -> Option<&Node> {
        Some(self.component_chain(self.nodes.get(id)?).ok()?.1)
    }

    /// Follows an override path of an instance the way drawing it does. `None` when there is no
    /// such layer.
    pub fn trace<'a>(&'a self, instance: &'a Node, target: &str) -> Option<Trace<'a>> {
        let chain_of = |node: &'a Node, id: String| {
            let (chain, base) = self.component_chain(node).ok()?;
            let mut chain: Vec<_> = chain.into_iter().map(|n| (n.id.clone(), n)).collect();
            chain.first_mut()?.0 = id;
            Some((chain, base))
        };
        let level = |node: &Node, chain: &[(String, &Node)]| Level {
            chain: chain.iter().map(|(id, _)| id.clone()).collect(),
            master: node.master.clone().unwrap_or_default(),
            steps: Vec::new(),
        };
        let segments: Vec<&str> = target.split('/').collect();
        let (chain, base) = chain_of(instance, instance.id.clone())?;
        let mut levels = vec![level(instance, &chain)];
        let mut holders = vec![Holder { start: 0, chain }];
        let mut children = &base.children;
        let mut pool: Option<&'a Replacement> = None;
        let mut end = None;
        for (index, segment) in segments.iter().enumerate() {
            if !children.iter().any(|child| child == segment) {
                return None;
            }
            let mut node = match pool {
                Some(content) => content.nodes.get(*segment),
                None => self.nodes.get(*segment),
            }?;
            let mut stored = pool.is_none();
            let steps = &mut levels.last_mut()?.steps;
            match steps.last_mut() {
                Some(Step::Held { path, segments, .. }) => {
                    path.push('/');
                    path.push_str(segment);
                    segments.push((*segment).to_owned());
                }
                Some(Step::Layer(id)) => *id = (*segment).to_owned(),
                None => steps.push(Step::Layer((*segment).to_owned())),
            }
            // The outermost instance wins, and hides what closer ones say about the layers below.
            let found = holders.iter().enumerate().find_map(|(at, holder)| {
                let path = segments[holder.start..=index].join("/");
                holder
                    .chain
                    .iter()
                    .enumerate()
                    .find_map(|(depth, (_, by))| {
                        let content = by.design.replacements.get(&path)?;
                        Some((at, depth, path.clone(), content))
                    })
            });
            let mut filled = None;
            if let Some((at, depth, path, content)) = found {
                holders.truncate(at + 1);
                holders[at].chain.truncate(depth + 1);
                steps.push(Step::Held {
                    by: holders[at].chain.iter().map(|(id, _)| id.clone()).collect(),
                    path,
                    segments: Vec::new(),
                });
                pool = Some(content);
                if content.whole {
                    node = content.nodes.get(content.roots.first()?)?;
                    stored = false;
                } else {
                    filled = Some(content);
                }
            }
            children = if let Some(content) = filled {
                &content.roots
            } else if node.kind == Kind::Instance {
                let id = if stored {
                    node.id.clone()
                } else {
                    String::new()
                };
                let (chain, base) = chain_of(node, id)?;
                levels.push(level(node, &chain));
                holders.push(Holder {
                    start: index + 1,
                    chain,
                });
                pool = None;
                &base.children
            } else {
                &node.children
            };
            end = Some((node, stored));
        }
        let (node, stored) = end?;
        Some(Trace {
            levels,
            node,
            stored,
        })
    }

    pub(crate) fn expand_nodes(&self) -> Result<BTreeMap<String, Node>, String> {
        self.expand(&self.roots, self.design.base_theme(), None)
    }

    /// One layer and everything in it while a prototype plays, with some instances showing another
    /// component.
    pub fn staged(&self, root: &str, looks: &Looks) -> Result<Staged, String> {
        let mut instances = BTreeMap::new();
        let shown = Some((looks, &mut instances));
        let nodes = self.expand(&[root.to_owned()], self.theme_at(root), shown)?;
        Ok(Staged { nodes, instances })
    }

    fn expand(
        &self,
        roots: &[String],
        theme: Theme,
        mut shown: Option<(&Looks, &mut BTreeMap<String, String>)>,
    ) -> Result<BTreeMap<String, Node>, String> {
        let mut nodes = BTreeMap::new();
        let theme = Arc::new(theme);
        let mut stack: Vec<_> = roots
            .iter()
            .map(|id| Branch {
                source: id.clone(),
                pool: None,
                id: id.clone(),
                depth: 0,
                theme: theme.clone(),
                overrides: BTreeMap::new(),
                content: BTreeMap::new(),
            })
            .collect();
        let mut budget = 128usize * 1024 * 1024;
        while let Some(Branch {
            source,
            pool,
            id,
            depth,
            theme,
            overrides: mut outer,
            content: mut outer_content,
        }) = stack.pop()
        {
            if depth > 96 || nodes.len() + stack.len() >= 100_000 || nodes.contains_key(&id) {
                return Err("cyclic component or expanded hierarchy limit exceeded".into());
            }
            let held = pool.clone();
            let original = match &held {
                Some(content) => content.nodes.get(&source),
                None => self.nodes.get(&source),
            }
            .ok_or_else(|| format!("unknown source {source}"))?;
            let look = shown.as_ref().and_then(|(looks, _)| looks.get(&id));
            let look = look.filter(|look| {
                original.kind == Kind::Instance
                    && original.master.as_ref() != Some(*look)
                    && self.is_component(look)
            });
            let turned;
            let original = match look {
                Some(look) => {
                    turned = self.turned(original, look, &mut outer, &mut outer_content)?;
                    &turned
                }
                None => original,
            };
            if let (Some((_, instances)), Some(master)) = (&mut shown, &original.master) {
                instances.insert(id.clone(), master.clone());
            }
            let inherited = outer.remove("");
            let is_copy = pool.is_some() || id != source || original.kind == Kind::Instance;
            let (chain, base) = self.component_chain(original)?;
            let weight = base.text.len()
                + base.children.len() * 64
                + base
                    .path
                    .contours
                    .iter()
                    .map(|c| c.anchors.len() * std::mem::size_of::<Anchor>())
                    .sum::<usize>();
            budget = budget
                .checked_sub(weight)
                .ok_or("expanded content limit exceeded")?;
            let mut node = base.clone();
            let mut overrides: BTreeMap<String, Patch> = BTreeMap::new();
            // A bound opacity still fades with the instances around it.
            let mut fade = 1.;
            let mut content: BTreeMap<String, Arc<Replacement>> = BTreeMap::new();
            for instance in chain.iter().rev() {
                self.adopt(&mut node, instance);
                fade *= instance.opacity;
                supersede(&instance.design.replacements, &mut overrides, &mut content);
                for (path, held) in &instance.design.replacements {
                    content.insert(path.clone(), Arc::new(held.clone()));
                }
                for (target, patch) in &instance.overrides {
                    if Some(target) == instance.master.as_ref() {
                        node = node.patched(patch)?;
                        if touches_opacity(patch) {
                            fade = 1.;
                        }
                    } else if target.split('/').any(str::is_empty) {
                        return Err(format!("invalid override target {target}"));
                    } else {
                        merge_patch(overrides.entry(target.clone()).or_default(), patch);
                    }
                }
            }
            if let Some(patch) = inherited {
                node = node.patched(&patch)?;
                if touches_opacity(&patch) {
                    fade = 1.;
                }
            }
            let patched = std::mem::take(&mut node.design.replacements);
            supersede(&patched, &mut overrides, &mut content);
            content.extend(
                patched
                    .into_iter()
                    .map(|(path, held)| (path, Arc::new(held))),
            );
            // Closer instances provide defaults. The outermost instance wins per field.
            supersede(&outer_content, &mut overrides, &mut content);
            for (target, patch) in outer {
                merge_patch(overrides.entry(target).or_default(), &patch);
            }
            content.extend(outer_content);

            node.id = id.clone();
            if is_copy {
                node.component = false;
                node.script = None;
            }
            let theme = if node.design.theme.is_empty() {
                theme
            } else {
                let mut inner = (*theme).clone();
                inner.extend(node.design.theme.clone());
                Arc::new(inner)
            };
            apply_styles(&mut node, &self.design, &theme)?;
            if !node.design.bindings.is_empty() {
                apply_bindings(&mut node, &self.design, &theme)?;
                if node.design.bindings.contains_key("opacity") {
                    node.opacity *= fade;
                }
            }

            let mut pool = if chain.is_empty() { pool } else { None };
            let mut children = base.children.clone();
            let mut marked = None;
            if let Some(own) = content.remove("") {
                if !matches!(node.kind, Kind::Frame | Kind::Group) {
                    return Err(format!("{id} cannot hold layers"));
                }
                children.clone_from(&own.roots);
                marked = Some(own.clone());
                pool = Some(own);
            } else if let Some(own) = held
                .as_ref()
                .filter(|own| own.whole && own.roots[0] == source)
            {
                marked = Some(own.clone());
            }
            node.check(self)?;
            if let Some(own) = marked {
                node.design
                    .replacements
                    .insert(String::new(), (*own).clone());
            }

            let mut branches = split_heads(overrides);
            let mut contents = split_heads(content);
            node.children.clear();
            for source in children {
                let child = if is_copy {
                    format!("{id}/{source}")
                } else {
                    source.clone()
                };
                node.children.push(child.clone());
                let mut content = contents.remove(&source).unwrap_or_default();
                let overrides = branches.remove(&source).unwrap_or_default();
                let whole = content
                    .get("")
                    .is_some_and(|content| content.whole)
                    .then(|| content.remove(""))
                    .flatten();
                let (source, pool) = match whole {
                    Some(whole) => {
                        let root = whole.roots.first().ok_or("replacement has no layer")?;
                        (root.clone(), Some(whole))
                    }
                    None => (source, pool.clone()),
                };
                stack.push(Branch {
                    source,
                    pool,
                    id: child,
                    depth: depth + 1,
                    theme: theme.clone(),
                    overrides,
                    content,
                });
            }
            if let Some(key) = branches.keys().next() {
                return Err(format!("no child {key} to override under {id}"));
            }
            if let Some(key) = contents.keys().next() {
                return Err(format!("no child {key} to replace under {id}"));
            }
            nodes.insert(id, node);
        }
        Ok(nodes)
    }

    /// An instance showing another component, with what the layers around it say folded in. The
    /// same rules carry overrides over as when someone swaps the component in the editor. What is
    /// about content the instance was given stays in `overrides` and `content`.
    fn turned(
        &self,
        instance: &Node,
        master: &str,
        overrides: &mut BTreeMap<String, Patch>,
        content: &mut BTreeMap<String, Arc<Replacement>>,
    ) -> Result<Node, String> {
        const AT: &str = "at";
        let holds = self
            .component_base(master)
            .is_some_and(|base| matches!(base.kind, Kind::Frame | Kind::Group));
        let own = content.remove("").filter(|_| holds);
        let given = |path: &str| {
            let first = path.split('/').next().unwrap_or(path);
            own.as_ref().is_some_and(|own| own.nodes.contains_key(first))
        };
        let mut around = Node::default();
        for (path, patch) in std::mem::take(overrides) {
            if given(&path) {
                overrides.insert(path, patch);
            } else if path.is_empty() {
                around.overrides.insert(AT.into(), patch);
            } else {
                around.overrides.insert(format!("{AT}/{path}"), patch);
            }
        }
        for (path, held) in std::mem::take(content) {
            if given(&path) {
                content.insert(path, held);
            } else {
                let held = Arc::unwrap_or_clone(held);
                let path = format!("{AT}/{path}");
                around.design.replacements.insert(path, held);
            }
        }
        if let Some(own) = own {
            content.insert(String::new(), own);
        }
        let mut folded = instance.clone();
        folded.fold(&around, AT)?;
        // A component built on a variant passes on what it changed there.
        let folded = self.flattened_to(&folded, |component| self.changes(component, master))?;
        let (turned, _) = self.retargeted(&folded, master)?;
        Ok(turned)
    }

    /// Puts an instance's own properties on a copy of what it is an instance of.
    pub fn adopt(&self, node: &mut Node, instance: &Node) {
        let master = instance.master.as_ref().and_then(|id| self.nodes.get(id));
        let bindings = &mut node.design.bindings;
        // Placement and visibility are the instance's, and so is a size it does not share.
        bindings.remove("rotation");
        bindings.remove("visible");
        if let Some(master) = master {
            if (master.width, master.width_mode) != (instance.width, instance.width_mode) {
                bindings.remove("width");
            }
            if (master.height, master.height_mode) != (instance.height, instance.height_mode) {
                bindings.remove("height");
            }
        }
        node.x = instance.x;
        node.y = instance.y;
        node.width = instance.width;
        node.height = instance.height;
        node.width_mode = instance.width_mode;
        node.height_mode = instance.height_mode;
        node.rotation = instance.rotation;
        node.flip_x = instance.flip_x;
        node.flip_y = instance.flip_y;
        node.flow = instance.flow.on_instance(node.flow);
        node.visible = instance.visible;
        node.locked = instance.locked;
        node.opacity *= instance.opacity;
        node.name.clone_from(&instance.name);
        node.page_id.clone_from(&instance.page_id);
        inherit(&mut node.design, &instance.design);
    }
}

fn inherit(design: &mut NodeDesign, instance: &NodeDesign) {
    design.bindings.extend(instance.bindings.clone());
    design.theme.extend(instance.theme.clone());
    design.styles.extend(instance.styles.clone());
    design.local.extend(instance.local.clone());
    design.interactions.extend(instance.interactions.clone());
    design.prototype.extend(instance.prototype.clone());
}

/// Drops what closer instances say about layers that an outer one replaced.
pub(crate) fn supersede<R: std::borrow::Borrow<Replacement>, T, U>(
    replacements: &BTreeMap<String, R>,
    overrides: &mut BTreeMap<String, T>,
    content: &mut BTreeMap<String, U>,
) {
    for (path, held) in replacements {
        let whole = held.borrow().whole;
        // An empty path is the layer itself, so everything recorded is below it.
        let stays = |key: &String| match key.strip_prefix(path.as_str()) {
            Some(rest) if path.is_empty() => rest.is_empty() && !whole,
            Some("") => !whole,
            Some(rest) => !rest.starts_with('/'),
            None => true,
        };
        overrides.retain(|key, _| stays(key));
        content.retain(|key, _| stays(key));
    }
}

/// Groups entries by the first layer in their path.
fn split_heads<T>(entries: BTreeMap<String, T>) -> BTreeMap<String, BTreeMap<String, T>> {
    let mut heads: BTreeMap<String, BTreeMap<String, T>> = BTreeMap::new();
    for (path, entry) in entries {
        let (head, rest) = path.split_once('/').unwrap_or((&path, ""));
        heads
            .entry(head.to_owned())
            .or_default()
            .insert(rest.to_owned(), entry);
    }
    heads
}

impl Node {
    /// Writes properties of an instance's root to wherever they take effect.
    pub fn set_root(&mut self, patch: Patch) -> Result<(), String> {
        let master = self.master.clone().ok_or("The instance has no component")?;
        let mut own = Patch::new();
        let mut inherited = self.overrides.remove(&master).unwrap_or_default();
        let mut shared = Patch::new();
        for (field, value) in patch {
            // These sections are split between the instance and what it inherits.
            let split = |part: &str| match field.as_str() {
                // Replaced content follows its layers when the component is restructured.
                "design" => part == "replacements",
                _ => part != "include_stroke",
            };
            match value {
                Value::Object(parts) if matches!(field.as_str(), "design" | "flow") => {
                    let (kept, passed): (Patch, Patch) =
                        parts.into_iter().partition(|(part, _)| split(part));
                    for (parts, patch) in [(kept, &mut own), (passed, &mut shared)] {
                        if !parts.is_empty() {
                            patch.insert(field.clone(), Value::Object(parts));
                        }
                    }
                }
                value if instance_owns(&field) && !inherited.contains_key(&field) => {
                    own.insert(field, value);
                }
                value => {
                    shared.insert(field, value);
                }
            }
        }
        merge_patch(&mut inherited, &shared);
        if !own.is_empty() {
            *self = self.patched(&own)?;
        }
        if !inherited.is_empty() {
            self.overrides.insert(master, inherited);
        }
        Ok(())
    }

    /// Folds what an outer instance says about a nested one into the nested one.
    ///
    /// `path` is where the nested instance sits inside `outer`.
    pub fn fold(&mut self, outer: &Node, path: &str) -> Result<(), String> {
        let master = self.master.clone().ok_or("The instance has no component")?;
        let mut patch = outer.overrides.get(path).cloned().unwrap_or_default();
        // An instance multiplies its own opacity in, while the outer override sets the final value.
        if let Some(opacity) = patch.remove("opacity") {
            self.overrides
                .entry(master)
                .or_default()
                .insert("opacity".into(), opacity);
        }
        self.set_root(patch)?;
        let below = |target: &str| -> Option<String> {
            Some(target.strip_prefix(path)?.strip_prefix('/')?.to_owned())
        };
        let held: BTreeMap<String, Replacement> = outer
            .design
            .replacements
            .iter()
            .filter_map(|(target, content)| Some((below(target)?, content.clone())))
            .collect();
        supersede(&held, &mut self.overrides, &mut self.design.replacements);
        self.design.replacements.extend(held);
        for (target, patch) in &outer.overrides {
            if let Some(rest) = below(target) {
                merge_patch(self.overrides.entry(rest).or_default(), patch);
            }
        }
        Ok(())
    }
}

impl Document {
    /// Points a copied layer at copied components and screens, including in its override paths and
    /// in the content it holds. `ids` maps the original layers to their copies.
    pub fn relink(&self, node: &mut Node, ids: &BTreeMap<String, String>) {
        let before = node.clone();
        node.retarget(&|target| ids.get(target).cloned());
        if let Some(slot) = &mut node.design.slot {
            for id in &mut slot.suggestions {
                if let Some(copy) = ids.get(id) {
                    id.clone_from(copy);
                }
            }
        }
        for property in node.design.properties.values_mut() {
            property.relink(ids);
        }
        node.design.replacements = std::mem::take(&mut node.design.replacements)
            .into_iter()
            .map(|(path, mut content)| {
                for inner in content.nodes.values_mut() {
                    self.relink(inner, ids);
                }
                (self.copied_path(&before, &path, ids), content)
            })
            .collect();
        let Some(master) = &mut node.master else {
            return;
        };
        if let Some(copy) = ids.get(master) {
            master.clone_from(copy);
        }
        let master = master.clone();
        node.overrides = std::mem::take(&mut node.overrides)
            .into_iter()
            .map(|(path, patch)| {
                if Some(&path) == before.master.as_ref() {
                    (master.clone(), patch)
                } else {
                    (self.copied_path(&before, &path, ids), patch)
                }
            })
            .collect();
    }

    /// An override path of a copied instance. Only layers of copied components were renamed: the
    /// IDs of content an instance holds are its own, even when a component has the same one.
    fn copied_path(&self, instance: &Node, path: &str, ids: &BTreeMap<String, String>) -> String {
        // The components an instance is built on, and whether its copy still reaches each through
        // copies. Past a component that was not copied, everything is the original.
        let levels = |instance: &'_ Node, mut copied: bool| -> (Vec<(Node, bool)>, bool) {
            let Ok((chain, base)) = self.component_chain(instance) else {
                return (vec![(instance.clone(), copied)], false);
            };
            let mut levels = Vec::with_capacity(chain.len());
            for (index, node) in chain.into_iter().enumerate() {
                if index > 0 {
                    copied &= ids.contains_key(&node.id);
                }
                levels.push((node.clone(), copied));
            }
            (levels, copied && ids.contains_key(&base.id))
        };
        let segments: Vec<&str> = path.split('/').collect();
        let (first, mut renamed) = levels(instance, true);
        let mut owners = vec![(0, first)];
        let mut held: Option<(Replacement, bool)> = None;
        let mut out = Vec::with_capacity(segments.len());
        for (index, segment) in segments.iter().enumerate() {
            out.push(match ids.get(*segment) {
                Some(copy) if held.is_none() && renamed => copy.as_str(),
                _ => segment,
            });
            let mut node = match &held {
                Some((content, _)) => content.nodes.get(*segment),
                None => self.nodes.get(*segment),
            }
            .cloned();
            let mut copied = held.as_ref().map_or(renamed, |(_, copied)| *copied);
            let content = owners.iter().find_map(|(start, levels)| {
                let path = segments[*start..=index].join("/");
                levels.iter().find_map(|(owner, copied)| {
                    let content = owner.design.replacements.get(&path)?;
                    Some((content.clone(), *copied))
                })
            });
            if let Some((content, from_copy)) = content {
                if content.whole {
                    node = content
                        .roots
                        .first()
                        .and_then(|root| content.nodes.get(root))
                        .cloned();
                    copied = from_copy;
                }
                held = Some((content, from_copy));
            }
            if let Some(inner) = node.filter(|node| node.kind == Kind::Instance) {
                let (levels, below) = levels(&inner, copied);
                owners.push((index + 1, levels));
                renamed = below;
                held = None;
            }
        }
        out.join("/")
    }
}
