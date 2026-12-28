//! Turns Pen's JSON into an Ink document.
//!
//! Instances stay linked, also when they are built on other instances. Content that an instance
//! replaces stays with it. Pen names a layer inside an instance by the instances around it and its
//! own ID, while Ink names every layer on the way, so override keys are looked up first.

mod design;
mod images;
mod legacy;
mod library;
mod reader;

use crate::patch::difference;
use crate::report::Report;
use crate::source::{self, Detacher, Object, Theme, Variables, label, same_layer, text};
use images::Images;
pub use images::is_placeholder;
use ink_model::*;
use ink_scene::text::Fonts;
use reader::{Reader, pivot};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

const MAX_SPOTS: usize = 400_000;

/// What a layer inherits from its surroundings.
#[derive(Clone, Default)]
struct Place {
    theme: Theme,
    flex: bool,
}

struct Source {
    props: Object,
    children: Vec<String>,
    /// Layers an instance puts in place of others, by Pen's key.
    swaps: Vec<Swap>,
    place: Place,
}

struct Swap {
    key: String,
    /// Replaces the layer itself instead of its children.
    whole: bool,
    roots: Vec<String>,
}

struct Replaced {
    path: Vec<String>,
    whole: bool,
    roots: Vec<String>,
}

/// A layer somewhere below a component or instance.
#[derive(Clone)]
struct Spot {
    path: Vec<String>,
    source: String,
    /// Instances around it, not counting the outermost one.
    crossed: usize,
}

struct Importer<'a> {
    images: Images<'a>,
    variables: Variables,
    system: DesignSystem,
    schema: u32,
    sources: HashMap<String, Source>,
    /// Layers inside replaced content, which cannot be components.
    loose: HashSet<String>,
    /// Instance overrides by instance ID, then by path in Ink's form.
    patches: HashMap<String, BTreeMap<String, Object>>,
    replaced: HashMap<String, Vec<Replaced>>,
    trees: HashMap<String, Rc<Vec<Spot>>>,
    spots: usize,
    /// Layers that instances point at.
    used: BTreeSet<String>,
    /// Linked libraries, whose layers follow the defaults of their own schema.
    libraries: Vec<library::Library>,
    report: Report,
}

/// `is_library` is for a `.lib.pen` file, which Pen opens without the libraries it names.
pub fn document(
    value: Value,
    name: &str,
    base: Option<&Path>,
    is_library: bool,
) -> Result<(Document, Vec<String>), String> {
    let Value::Object(mut root) = value else {
        return Err("The file is not a Pen document".into());
    };
    let mut report = Report::default();
    let schema = source::check_version(&root, &mut report)?;
    let Some(Value::Array(mut layers)) = root.remove("children") else {
        return Err("The Pen document has no layer list".into());
    };
    let libraries = library::link(&mut root, &mut layers, base, is_library, &mut report);
    let (pages, mut roots, homes) = pages(layers);
    legacy::upgrade(&mut roots, &mut report);
    source::check_ids(&mut roots, &mut report)?;
    let links = connections(&roots);
    let families = design::variants(&mut roots, &mut report);
    let mut detacher = Detacher::new(&roots, &mut report);
    roots
        .iter_mut()
        .try_for_each(|layer| detacher.run(layer, 0))?;

    let variables = Variables::new(&root);
    let system = design::system(&root, &variables, &mut report);
    let mut importer = Importer {
        images: Images::new(base),
        variables,
        system,
        schema,
        sources: HashMap::new(),
        loose: HashSet::new(),
        patches: HashMap::new(),
        replaced: HashMap::new(),
        trees: HashMap::new(),
        spots: 0,
        used: BTreeSet::new(),
        libraries,
        report,
    };
    let mut ids = Vec::new();
    for layer in roots {
        ids.push(importer.collect(layer, &Place::default(), false)?);
    }
    importer.check_cycles()?;
    let all: BTreeSet<String> = importer.sources.keys().cloned().collect();
    for id in &all {
        importer.tree(id)?;
    }
    for id in &ids {
        importer.settle_places(id);
    }
    importer.used = all
        .iter()
        .filter_map(|id| importer.target(id))
        .map(str::to_owned)
        .collect();

    let mut nodes = BTreeMap::new();
    for (id, page) in ids.iter().zip(&homes) {
        importer.build(id, &mut nodes)?;
        if let Some(node) = nodes.get_mut(id) {
            node.page_id.clone_from(&pages[*page].id);
        }
    }
    let mut document = Document {
        name: name.to_owned(),
        pages,
        roots: ids,
        nodes,
        assets: importer.images.assets,
        design: importer.system,
        ..Document::default()
    };
    document.design.families = families
        .into_iter()
        .filter(|(_, family)| !family.variants.is_empty())
        .collect();
    let refused = |error| format!("The Pen document cannot be imported: {error}");
    document.validate().map_err(refused)?;
    settle(&mut document);
    connect(&mut document, &links, &mut importer.report);
    document.validate().map_err(refused)?;
    let expanded = document.expanded().map_err(refused)?;
    for family in Fonts::of(&document).missing(&expanded).into_keys() {
        importer.report.missing(
            "These fonts are not on this computer, so another one stands in. Install them, or \
             replace them under Document fonts",
            family,
        );
    }
    Ok((document, importer.report.lines()))
}

/// Splits a document into pages, its layers in order, and the page each of them is on. Older files
/// list layers directly.
fn pages(children: Vec<Value>) -> (Vec<Page>, Vec<Value>, Vec<usize>) {
    let mut pages: Vec<Page> = Vec::new();
    let mut roots = Vec::new();
    let mut homes = Vec::new();
    let mut plain = None;
    for value in children {
        let is_page = value.get("type").and_then(Value::as_str) == Some("page");
        let at = match plain {
            Some(at) if !is_page => at,
            _ => {
                let name = value.get("name").and_then(Value::as_str);
                let name = name.filter(|name| is_page && !name.trim().is_empty());
                pages.push(Page {
                    id: format!("page-{}", pages.len() + 1),
                    name: name.map_or_else(
                        || format!("Page {}", pages.len() + 1),
                        |name| name.chars().take(1000).collect(),
                    ),
                });
                pages.len() - 1
            }
        };
        if is_page {
            if let Value::Object(mut page) = value
                && let Some(Value::Array(layers)) = page.remove("children")
            {
                homes.extend(layers.iter().map(|_| at));
                roots.extend(layers);
            }
        } else {
            plain = Some(at);
            homes.push(at);
            roots.push(value);
        }
    }
    if pages.is_empty() {
        pages.push(Page {
            id: DEFAULT_PAGE.into(),
            name: "Page 1".into(),
        });
    }
    (pages, roots, homes)
}

/// Stores resolved sizes on automatic layers and moves turned layers from Pen's corner pivot.
fn settle(document: &mut Document) {
    let scene = ink_scene::resolve(document);
    for (id, node) in &mut document.nodes {
        if let Some(item) = scene.get(id) {
            if node.width_mode != Sizing::Fixed {
                node.width = item.local.width;
            }
            if node.height_mode != Sizing::Fixed {
                node.height = item.local.height;
            }
        }
        pivot(node);
    }
}

/// How far Ink's flips and rotation about the center move the box's top-left corner. Pen flips and
/// turns about that corner, so it stays where `x` and `y` say.
pub fn corner_offset(node: &Node) -> Point {
    let (sin, cos) = node.rotation.to_radians().sin_cos();
    let (x, y) = (node.width / 2., node.height / 2.);
    let side = |flipped| if flipped { -1. } else { 1. };
    let (a, b) = (x * side(node.flip_x), y * side(node.flip_y));
    Point {
        x: x - (a * cos - b * sin),
        y: y - (a * sin + b * cos),
    }
}

fn merged(base: &Object, over: &Object) -> Object {
    let mut out = base.clone();
    for (key, value) in over {
        match (key.as_str(), out.get_mut(key), value) {
            ("id" | "type" | "ref" | "descendants" | "reusable" | "children", ..) => {}
            ("theme", Some(Value::Object(theme)), Value::Object(over)) => {
                theme.extend(over.clone())
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

fn themed(theme: &Theme, props: &Object) -> Theme {
    let mut theme = theme.clone();
    for (axis, value) in props
        .get("theme")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        if let Some(value) = value.as_str() {
            theme.insert(axis.clone(), value.to_owned());
        }
    }
    theme
}

fn flexes(props: &Object) -> bool {
    text(props, "type") == "frame" && text(props, "layout") != "none"
}

impl Importer<'_> {
    fn collect(&mut self, value: Value, place: &Place, loose: bool) -> Result<String, String> {
        let Value::Object(mut props) = value else {
            return Err("A layer is not an object".into());
        };
        let id = text(&props, "id").to_owned();
        let layers = match props.remove("children") {
            Some(Value::Array(layers)) => layers,
            _ => vec![],
        };
        let inside = Place {
            theme: themed(&place.theme, &props),
            flex: flexes(&props),
        };
        let mut children = Vec::with_capacity(layers.len());
        for layer in layers {
            children.push(self.collect(layer, &inside, loose)?);
        }
        let mut swaps = Vec::new();
        let patches = props.get_mut("descendants").and_then(Value::as_object_mut);
        for (key, patch) in patches.into_iter().flatten() {
            let whole = patch.get("type").is_some();
            let layers = if whole {
                vec![std::mem::take(patch)]
            } else {
                match patch
                    .as_object_mut()
                    .and_then(|patch| patch.remove("children"))
                {
                    Some(Value::Array(layers)) => layers,
                    _ => continue,
                }
            };
            swaps.push((key.clone(), whole, layers));
        }
        let mut found = Vec::with_capacity(swaps.len());
        for (key, whole, layers) in swaps {
            let mut roots = Vec::with_capacity(layers.len());
            for layer in layers {
                roots.push(self.collect(layer, &Place::default(), true)?);
            }
            found.push(Swap { key, whole, roots });
        }
        if loose {
            self.loose.insert(id.clone());
        }
        let source = Source {
            props,
            children,
            swaps: found,
            place: place.clone(),
        };
        if self.sources.insert(id.clone(), source).is_some() {
            return Err(format!("Layer id {id} is used twice"));
        }
        Ok(id)
    }

    /// The component an instance layer points at, when it exists.
    fn target(&self, id: &str) -> Option<&str> {
        let props = &self.sources.get(id)?.props;
        let target = text(props, "ref");
        let exists = self.sources.contains_key(target) && !self.loose.contains(target);
        (text(props, "type") == "ref" && exists).then_some(target)
    }

    fn check_cycles(&self) -> Result<(), String> {
        fn visit<'a>(
            this: &'a Importer<'_>,
            id: &'a str,
            state: &mut HashMap<&'a str, bool>,
        ) -> Result<(), String> {
            match state.get(id) {
                Some(true) => return Ok(()),
                Some(false) => return Err(format!("Component {id} contains itself")),
                None => {}
            }
            state.insert(id, false);
            let source = &this.sources[id];
            let swapped = source.swaps.iter().flat_map(|swap| &swap.roots);
            for child in source.children.iter().chain(swapped) {
                visit(this, child, state)?;
            }
            if let Some(target) = this.target(id) {
                visit(this, target, state)?;
            }
            state.insert(id, true);
            Ok(())
        }
        let mut state = HashMap::new();
        self.sources
            .keys()
            .try_for_each(|id| visit(self, id, &mut state))
    }

    /// Every layer below a component or instance, and the source it shows there.
    fn tree(&mut self, id: &str) -> Result<Rc<Vec<Spot>>, String> {
        if let Some(known) = self.trees.get(id) {
            return Ok(known.clone());
        }
        let mut spots = Vec::new();
        if let Some(target) = self.target(id).map(str::to_owned) {
            let base = self.tree(&target)?;
            self.locate(id, &target, &base);
            spots.clone_from(&base);
            for index in 0..self.replaced[id].len() {
                let Replaced { path, whole, roots } = &self.replaced[id][index];
                let (path, whole, roots) = (path.clone(), *whole, roots.clone());
                let depth = path.len();
                let at = spots.iter().find(|spot| spot.path == path);
                let (crossed, holder) =
                    at.map_or((0, String::new()), |at| (at.crossed, at.source.clone()));
                spots.retain(|spot| {
                    !spot.path.starts_with(&path) || !whole && spot.path.len() == depth
                });
                if whole {
                    self.graft(&roots[0], path, crossed, &mut spots)?;
                } else {
                    let crossed = crossed + usize::from(self.target(&holder).is_some());
                    for root in roots {
                        let mut path = path.clone();
                        path.push(root.clone());
                        self.graft(&root, path, crossed, &mut spots)?;
                    }
                }
            }
        } else {
            for child in self.sources[id].children.clone() {
                self.graft(&child, vec![child.clone()], 0, &mut spots)?;
            }
        }
        self.spots += spots.len();
        if self.spots > MAX_SPOTS {
            return Err("The Pen document has too many layers inside instances".into());
        }
        let spots = Rc::new(spots);
        self.trees.insert(id.to_owned(), spots.clone());
        Ok(spots)
    }

    /// Adds a layer and everything below it at a path.
    fn graft(
        &mut self,
        source: &str,
        path: Vec<String>,
        crossed: usize,
        spots: &mut Vec<Spot>,
    ) -> Result<(), String> {
        let below = self.tree(source)?;
        let inner = crossed + usize::from(self.target(source).is_some());
        spots.push(Spot {
            path: path.clone(),
            source: source.to_owned(),
            crossed,
        });
        spots.extend(below.iter().map(|spot| Spot {
            path: [path.as_slice(), &spot.path].concat(),
            source: spot.source.clone(),
            crossed: inner + spot.crossed,
        }));
        Ok(())
    }

    /// Turns a Pen override key, which names only instances and the target, into a full path.
    fn full_path(&self, spots: &[Spot], key: &str) -> Option<Vec<String>> {
        let mut scope: Vec<String> = Vec::new();
        let mut crossed = 0;
        for segment in key.split('/') {
            let near: Vec<&Spot> = spots
                .iter()
                .filter(|spot| {
                    spot.crossed == crossed
                        && spot.path.len() > scope.len()
                        && spot.path.starts_with(&scope)
                })
                .collect();
            let by = |test: &dyn Fn(&Spot) -> bool| -> Vec<&Spot> {
                near.iter().copied().filter(|spot| test(spot)).collect()
            };
            let mut found = by(&|spot| same_layer(&spot.source, segment));
            if found.is_empty() {
                found = by(&|spot| text(&self.sources[&spot.source].props, "name") == segment);
            }
            let [spot] = found[..] else { return None };
            scope.clone_from(&spot.path);
            crossed = spot.crossed + usize::from(self.target(&spot.source).is_some());
        }
        Some(scope)
    }

    /// Looks up where an instance's overrides and replacements apply.
    fn locate(&mut self, id: &str, target: &str, base: &[Spot]) {
        let mut patches: BTreeMap<String, Object> = BTreeMap::new();
        let mut replaced: Vec<Replaced> = Vec::new();
        let mut missing = Vec::new();
        let source = &self.sources[id];
        let is_root = |key: &str| {
            let chain = std::iter::successors(Some(target), |id| self.target(id));
            chain.into_iter().any(|component| component == key)
        };
        let entries = source.props.get("descendants").and_then(Value::as_object);
        for (key, patch) in entries.into_iter().flatten() {
            let swap = source.swaps.iter().find(|swap| swap.key == *key);
            let path = if is_root(key) {
                Some(vec![])
            } else {
                self.full_path(base, key)
            };
            let Some(path) = path.filter(|path| swap.is_none() || !path.is_empty()) else {
                missing.push(key.clone());
                continue;
            };
            if let Some(patch) = patch.as_object().filter(|patch| !patch.is_empty()) {
                patches
                    .entry(path.join("/"))
                    .or_default()
                    .extend(patch.clone());
            }
            if let Some(swap) = swap {
                replaced.push(Replaced {
                    path,
                    whole: swap.whole,
                    roots: swap.roots.clone(),
                });
            }
        }
        // Content that sits inside other replaced content is gone with it.
        let covered = |path: &[String]| {
            replaced
                .iter()
                .any(|other| path.len() > other.path.len() && path.starts_with(&other.path))
        };
        let kept: Vec<bool> = replaced.iter().map(|own| !covered(&own.path)).collect();
        let split = |key: &String| key.split('/').map(str::to_owned).collect::<Vec<_>>();
        patches.retain(|key, _| key.is_empty() || !covered(&split(key)));
        let mut kept = kept.into_iter();
        replaced.retain(|_| kept.next().unwrap_or(true));

        let layer = label(&source.props);
        for key in missing {
            self.report
                .add(format!("Override target {key} was not found"), &layer);
        }
        self.patches.insert(id.to_owned(), patches);
        self.replaced.insert(id.to_owned(), replaced);
    }

    /// Tells replaced content what surrounds it, from the outside in.
    fn settle_places(&mut self, id: &str) {
        for child in self.sources[id].children.clone() {
            self.settle_places(&child);
        }
        let count = self.replaced.get(id).map_or(0, Vec::len);
        for index in 0..count {
            let Replaced { path, whole, roots } = &self.replaced[id][index];
            let (path, whole, roots) = (path.clone(), *whole, roots.clone());
            let start = self.sources[id].place.theme.clone();
            let mut place = self.place_at(id, &path, &start);
            if !whole {
                let holder = self.shown(id, &path);
                place = Place {
                    theme: themed(&place.theme, &holder),
                    flex: flexes(&holder),
                };
            }
            for root in roots {
                self.put(&root, &place);
                self.settle_places(&root);
            }
        }
    }

    fn put(&mut self, id: &str, place: &Place) {
        let Some(source) = self.sources.get_mut(id) else {
            return;
        };
        source.place = place.clone();
        let inside = Place {
            theme: themed(&place.theme, &source.props),
            flex: flexes(&source.props),
        };
        for child in source.children.clone() {
            self.put(&child, &inside);
        }
    }

    /// A layer's own properties, with everything the components behind it say.
    fn root_props(&self, id: &str) -> Object {
        let own = &self.sources[id].props;
        let Some(target) = self.target(id) else {
            return own.clone();
        };
        let props = merged(&self.root_props(target), own);
        match self.patches[id].get("") {
            Some(patch) => merged(&props, patch),
            None => props,
        }
    }

    /// The properties a layer inside a component or instance ends up with.
    fn shown(&self, top: &str, path: &[String]) -> Object {
        let base = self.under(top, path);
        match self
            .patches
            .get(top)
            .and_then(|all| all.get(&path.join("/")))
        {
            Some(patch) if !path.is_empty() => merged(&base, patch),
            _ => base,
        }
    }

    /// Like `shown`, without what `top` itself overrides on that layer.
    fn under(&self, top: &str, path: &[String]) -> Object {
        let Some((first, rest)) = path.split_first() else {
            return self.root_props(top);
        };
        let Some(target) = self.target(top) else {
            return self.shown(first, rest);
        };
        match self.replacement(top, path) {
            Some(own) if own.whole => self.shown(&own.roots[0], &path[own.path.len()..]),
            Some(own) if path.len() > own.path.len() => {
                self.shown(&path[own.path.len()], &path[own.path.len() + 1..])
            }
            _ => self.shown(target, path),
        }
    }

    /// The content of `top` that a path leads into.
    fn replacement(&self, top: &str, path: &[String]) -> Option<&Replaced> {
        self.replaced
            .get(top)?
            .iter()
            .find(|own| path.starts_with(&own.path))
    }

    fn place_at(&self, top: &str, path: &[String], start: &Theme) -> Place {
        let mut place = Place {
            theme: start.clone(),
            flex: false,
        };
        for depth in 0..path.len() {
            let props = self.shown(top, &path[..depth]);
            place = Place {
                theme: themed(&place.theme, &props),
                flex: flexes(&props),
            };
        }
        place
    }

    fn build(&mut self, id: &str, nodes: &mut BTreeMap<String, Node>) -> Result<(), String> {
        let place = self.sources[id].place.clone();
        let mut node = if let Some(target) = self.target(id).map(str::to_owned) {
            self.instance(id, &target, &place)?
        } else {
            let props = self.sources[id].props.clone();
            let children = self.sources[id].children.clone();
            let mut node = self.convert(&props, &place)?;
            for child in &children {
                self.build(child, nodes)?;
            }
            let held = if node.shape.note.is_some() {
                Some(note_text(id, &node))
            } else if text(&props, "type") == "browser" && !node.text.is_empty() {
                Some(address_text(id, &node))
            } else {
                None
            };
            if let Some(child) = held {
                node.text.clear();
                node.typography.spans.clear();
                node.children.push(child.id.clone());
                nodes.insert(child.id.clone(), child);
            }
            node.children.extend(children);
            node
        };
        let reusable = self.sources[id].props.get("reusable") == Some(&Value::Bool(true));
        node.component = (reusable || self.used.contains(id)) && !self.loose.contains(id);
        if reusable && !node.component {
            self.report.add(
                "Components inside replaced content became ordinary layers",
                &node.name,
            );
        }
        node.id = id.to_owned();
        nodes.insert(id.to_owned(), node);
        Ok(())
    }

    fn instance(&mut self, id: &str, component: &str, place: &Place) -> Result<Node, String> {
        let home = self.sources[component].place.clone();
        let shown = self.convert(&self.root_props(id), place)?;
        let base = self.convert(&self.root_props(component), &home)?;
        let mut node = Node {
            name: shown.name.clone(),
            kind: Kind::Instance,
            x: shown.x,
            y: shown.y,
            width: shown.width,
            height: shown.height,
            width_mode: shown.width_mode,
            height_mode: shown.height_mode,
            rotation: shown.rotation,
            flip_x: shown.flip_x,
            flip_y: shown.flip_y,
            flow: shown.flow,
            visible: shown.visible,
            master: Some(component.to_owned()),
            ..Node::default()
        };
        let mut root = difference(&base, &shown)?;
        root.retain(|key, _| !instance_owns(key));
        if base.opacity != shown.opacity {
            root.insert("opacity".into(), shown.opacity.into());
        }
        own_design(&mut node, &shown, &mut root);
        if !root.is_empty() {
            node.overrides.insert(component.to_owned(), root);
        }

        let mut targets: BTreeSet<String> = self.patches[id].keys().cloned().collect();
        targets.remove("");
        let themes = [&place.theme, &home.theme];
        let differs = themed(themes[0], &self.root_props(id))
            != themed(themes[1], &self.root_props(component));
        if !self.variables.is_empty() && differs {
            // Values Ink cannot bind were resolved in the component's theme.
            let all = self.trees[id].clone();
            let inherited = all
                .iter()
                .filter(|spot| self.replacement(id, &spot.path).is_none());
            targets.extend(inherited.map(|spot| spot.path.join("/")));
        }
        for target in targets {
            let path: Vec<String> = target.split('/').map(str::to_owned).collect();
            let after = self.place_at(id, &path, &place.theme);
            let before = match self.replacement(id, &path) {
                Some(_) => after.clone(),
                None => self.place_at(component, &path, &home.theme),
            };
            let mut old = self.convert(&self.under(id, &path), &before)?;
            let mut new = self.convert(&self.shown(id, &path), &after)?;
            if old.kind != new.kind {
                self.report.add(
                    "An override that changes the kind of layer was left out",
                    &new.name,
                );
                continue;
            }
            pivot(&mut old);
            pivot(&mut new);
            let mut patch = difference(&old, &new)?;
            // An automatic size is measured again, so its last value is not an override.
            if new.width_mode != Sizing::Fixed {
                patch.remove("width");
            }
            if new.height_mode != Sizing::Fixed {
                patch.remove("height");
            }
            if !patch.is_empty() {
                node.overrides.insert(target, patch);
            }
        }

        for index in 0..self.replaced[id].len() {
            let Replaced { path, whole, roots } = &self.replaced[id][index];
            let (path, whole, roots) = (path.join("/"), *whole, roots.clone());
            let mut nodes = BTreeMap::new();
            for root in &roots {
                self.build(root, &mut nodes)?;
            }
            nodes.values_mut().for_each(pivot);
            node.design.replacements.insert(
                path,
                Replacement {
                    whole,
                    roots,
                    nodes,
                },
            );
        }
        Ok(node)
    }

    /// Converts one layer's own properties. Turned and flipped layers keep Pen's corner position.
    fn convert(&mut self, props: &Object, place: &Place) -> Result<Node, String> {
        let theme = themed(&place.theme, props);
        // A layer that was detached from an instance has its own ID last.
        let id = text(props, "id").rsplit('~').next().unwrap_or_default();
        let library = self
            .libraries
            .iter()
            .find(|own| id.starts_with(&own.prefix));
        let schema = library.map_or(self.schema, |library| library.schema);
        Reader::new(
            props,
            &theme,
            &self.variables,
            &self.system,
            &mut self.images,
            &mut self.report,
            schema,
        )
        .read(place)
    }
}

/// Moves the parts of a root override that an instance keeps itself: its theme, and variables for
/// the properties it owns.
fn own_design(node: &mut Node, shown: &Node, root: &mut Patch) {
    let Some(Value::Object(design)) = root.get_mut("design") else {
        return;
    };
    if design.remove("theme").is_some() {
        node.design.theme.clone_from(&shown.design.theme);
    }
    if let Some(Value::Object(bindings)) = design.get_mut("bindings") {
        let owned = |path: &str| path != "opacity" && instance_owns(path);
        bindings.retain(|path, _| !owned(path));
        if bindings.is_empty() {
            design.remove("bindings");
        }
    }
    if design.is_empty() {
        root.remove("design");
    }
    // An instance drops its component's variable for these, so it has to name its own.
    for path in ["visible", "width", "height"] {
        if let Some(name) = shown.design.bindings.get(path) {
            node.design.bindings.insert(path.into(), name.clone());
        }
    }
}

fn note_text(id: &str, note: &Node) -> Node {
    Node {
        id: format!("{id}~text"),
        name: "Note text".into(),
        kind: Kind::Text,
        text: note.text.clone(),
        x: 12.,
        y: 12.,
        width: (note.width - 24.).max(0.),
        height_mode: Sizing::Fit,
        fill: Some(Fill::Solid {
            color: "#1A1A1A".into(),
        }),
        typography: Typography {
            spans: note.typography.spans.clone(),
            ..Typography::default()
        },
        ..Node::default()
    }
}

/// Shows where a browser layer pointed, since Ink keeps no live page in a design.
fn address_text(id: &str, browser: &Node) -> Node {
    let link = Some(browser.text.clone()).filter(|link| is_link(link));
    Node {
        id: format!("{id}~address"),
        name: "Page address".into(),
        kind: Kind::Text,
        text: browser.text.clone(),
        x: 16.,
        y: 16.,
        width: (browser.width - 32.).max(0.),
        height_mode: Sizing::Fit,
        font_size: 14.,
        font_family: "Inter".into(),
        fill: Some(Fill::Solid {
            color: "#52525B".into(),
        }),
        typography: Typography {
            link,
            ..Typography::default()
        },
        ..Node::default()
    }
}

/// A line that Pen draws between two layers and moves along with them.
struct Connection {
    id: String,
    ends: [(String, String); 2],
}

fn connections(roots: &[Value]) -> Vec<Connection> {
    let end = |layer: &Object, key: &str| {
        let end = layer.get(key).and_then(Value::as_object)?;
        Some((text(end, "path").to_owned(), text(end, "anchor").to_owned()))
    };
    roots
        .iter()
        .filter_map(Value::as_object)
        .filter(|layer| text(layer, "type") == "connection")
        .map(|layer| Connection {
            id: text(layer, "id").to_owned(),
            ends: ["source", "target"].map(|key| end(layer, key).unwrap_or_default()),
        })
        .collect()
}

/// Draws each connection from one layer to the other, where they are now.
fn connect(document: &mut Document, links: &[Connection], report: &mut Report) {
    if links.is_empty() {
        return;
    }
    let scene = ink_scene::resolve(document);
    // Pen names the instances on the way and the layer. Ink names every layer on the way.
    let bounds = |path: &str| {
        let (first, last) = (path.split('/').next()?, path.rsplit('/').next()?);
        let inside = |key: &str| {
            key.strip_prefix(first)
                .and_then(|rest| rest.strip_suffix(last))
                .is_some_and(|between| between.starts_with('/') && between.ends_with('/'))
        };
        let mut found = scene.items.iter().filter(|item| inside(&item.node.id));
        let item = scene
            .get(path)
            .or_else(|| found.next().filter(|_| found.next().is_none()))?;
        Some(item.bounds)
    };
    let point = |(path, anchor): &(String, String)| {
        let Rect {
            x,
            y,
            width,
            height,
        } = bounds(path)?;
        let (across, down) = match anchor.as_str() {
            "top" => (0.5, 0.),
            "left" => (0., 0.5),
            "bottom" => (0.5, 1.),
            "right" => (1., 0.5),
            _ => (0.5, 0.5),
        };
        Some(Point {
            x: x + width * across,
            y: y + height * down,
        })
    };
    for link in links {
        let Some(node) = document.nodes.get_mut(&link.id) else {
            continue;
        };
        let (Some(from), Some(to)) = (point(&link.ends[0]), point(&link.ends[1])) else {
            report.missing(
                "A connection had no layer at one end, so the line was left out",
                &node.name,
            );
            document.nodes.remove(&link.id);
            document.roots.retain(|id| *id != link.id);
            continue;
        };
        report.add(
            "Connections became straight lines that no longer follow their layers",
            &node.name,
        );
        let corner = Point {
            x: from.x.min(to.x),
            y: from.y.min(to.y),
        };
        let anchor = |point: Point| Anchor {
            position: Point {
                x: point.x - corner.x,
                y: point.y - corner.y,
            },
            ..Anchor::default()
        };
        (node.x, node.y) = (corner.x, corner.y);
        (node.width, node.height) = ((from.x - to.x).abs(), (from.y - to.y).abs());
        (node.rotation, node.view_box) = (0., None);
        node.path = PathData {
            contours: vec![Contour {
                anchors: vec![anchor(from), anchor(to)],
                closed: false,
            }],
        };
    }
}
