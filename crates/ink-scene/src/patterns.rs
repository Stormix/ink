//! The layers that patterns repeat and models wear, each cut out of its page.
//!
//! A layer that shows somewhere on the drawn pages is taken from the scene as it is. Any other is
//! laid out with the top-level layer it is in. Neither its place on the page nor what is around it
//! matters, so moving it changes nothing.

use crate::{Item, Scene, geometry, measure_reach, paint, resolve_expanded};
use ink_mesh::{Artwork, Quality};
use ink_model::{Document, Node, Paint, Pattern, Point, Rect};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
    sync::{Arc, Mutex, PoisonError},
};
use tiny_skia::Pixmap;

/// Pictures of repeated copies to keep per layer, for a few zoom levels and spacings.
const KEPT_PICTURES: usize = 6;

/// One layer to repeat, upright in its own small scene with the top left of its bounds at zero.
#[derive(Debug)]
pub(crate) struct Tile {
    pub scene: Scene,
    pub width: f32,
    pub height: f32,
    /// Where the box around the layer puts its own top left corner.
    pub corner: Point,
    pictures: Mutex<Vec<(paint::Print, Arc<Pixmap>)>>,
    /// For models, with the quality it was drawn for.
    artwork: Mutex<Vec<(Quality, Arc<Artwork>)>>,
}

/// What an edit left alone, to take layers from.
pub(crate) struct Known<'a> {
    pub kept: &'a Scene,
    pub fresh: &'a Scene,
    /// Top-level layers that `kept` has an old version of.
    pub stale: &'a HashSet<&'a str>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Patterns {
    tiles: BTreeMap<String, Arc<Tile>>,
    /// Painted and repeated layer, where the first would end up inside itself.
    loops: HashSet<(String, String)>,
}

impl Tile {
    fn cut(from: &Scene, root: usize) -> Option<Self> {
        // Items are in depth-first order, so a layer's descendants directly follow it.
        let inside = from.items[root + 1..]
            .iter()
            .take_while(|item| item.parent_index.is_some_and(|parent| parent >= root))
            .count();
        let mut items: Vec<Item> = from.items[root..=root + inside].to_vec();
        let top = &mut items[0];
        top.parent = None;
        top.absorbed = false;
        top.node.visible = true;
        (top.node.x, top.node.y) = (0., 0.);
        (top.local.x, top.local.y) = (0., 0.);
        let bounds = geometry::cover(top.placement(), top.frame());
        if !(bounds.width > 0. && bounds.height > 0.) {
            return None;
        }
        for index in 0..items.len() {
            let parent = items[index].parent_index.filter(|_| index > 0);
            let parent = parent.map(|parent| parent - root);
            let (base, shown) = parent.map_or_else(
                || {
                    let base = tiny_skia::Transform::from_translate(-bounds.x, -bounds.y);
                    (base, true)
                },
                |parent| (items[parent].world, items[parent].visible),
            );
            let item = &mut items[index];
            item.parent_index = parent;
            item.visible = shown && item.node.visible;
            item.children.iter_mut().for_each(|child| *child -= root);
            item.world = base.pre_concat(item.placement());
            item.bounds = geometry::cover(item.world, item.frame());
        }
        for index in (0..items.len()).rev() {
            measure_reach(&mut items, index);
        }
        let index = items.iter().enumerate();
        let index = index.map(|(index, item)| (item.node.id.clone(), index));
        let mut scene = Scene {
            index: index.collect(),
            depth: from.depth,
            shaders: Arc::new(paint::Programs::prepare(&items)),
            ..Scene::default()
        };
        for asset in items.iter().flat_map(|item| item.node.images()) {
            if let Some(image) = from.images.get(asset) {
                scene.images.insert(asset.into(), image.clone());
            }
        }
        scene.items = items;
        Some(Self {
            scene,
            width: bounds.width,
            height: bounds.height,
            corner: Point {
                x: -bounds.x,
                y: -bounds.y,
            },
            pictures: Mutex::default(),
            artwork: Mutex::default(),
        })
    }

    /// Everything a copy paints, which can reach past its bounds.
    pub fn reach(&self) -> Rect {
        self.scene.items[0].reach
    }

    fn looks_like(&self, other: &Self) -> bool {
        let (own, old) = (&self.scene, &other.scene);
        own.items.len() == old.items.len()
            && own
                .items
                .iter()
                .zip(&old.items)
                .all(|(own, old)| own.node.id == old.node.id && own.looks_like(old))
            && own.images.len() == old.images.len()
            && own.images.iter().all(|(id, image)| {
                old.images
                    .get(id)
                    .is_some_and(|old| Arc::ptr_eq(image, old))
            })
    }

    /// The picture for `print`, drawn once.
    pub fn picture(
        &self,
        print: paint::Print,
        draw: impl FnOnce() -> Option<Pixmap>,
    ) -> Option<Arc<Pixmap>> {
        let pictures = || self.pictures.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, picture)) = pictures().iter().find(|(own, _)| *own == print) {
            return Some(picture.clone());
        }
        // Drawing can need the pictures of other tiles, so nothing is locked meanwhile.
        let picture = Arc::new(draw()?);
        let mut pictures = pictures();
        if pictures.len() == KEPT_PICTURES {
            pictures.remove(0);
        }
        pictures.push((print, picture.clone()));
        Some(picture)
    }

    /// What a model wears. `draw` says whether the result is whole enough to keep.
    pub fn artwork(
        &self,
        quality: Quality,
        draw: impl FnOnce() -> Option<(Artwork, bool)>,
    ) -> Option<Arc<Artwork>> {
        let kept = || self.artwork.lock().unwrap_or_else(PoisonError::into_inner);
        let find = |kept: &[(Quality, Arc<Artwork>)]| {
            let fits = |own: Quality| own == quality || own == Quality::Final;
            let found = kept.iter().find(|(own, _)| fits(*own));
            found.map(|(_, artwork)| artwork.clone())
        };
        if let Some(artwork) = find(&kept()) {
            return Some(artwork);
        }
        // Drawing can need the artwork of other tiles, so nothing is locked meanwhile.
        let (artwork, is_whole) = draw()?;
        let mut kept = kept();
        // Neighbouring tiles of the canvas ask at once. All of them use the first one that is done,
        // so the model is drawn once.
        if let Some(artwork) = find(&kept) {
            return Some(artwork);
        }
        let artwork = Arc::new(artwork);
        if is_whole {
            kept.push((quality, artwork.clone()));
        }
        Some(artwork)
    }
}

fn names(node: &Node) -> impl Iterator<Item = &str> {
    node.appearance.shown_layers().map(String::as_str)
}

impl Patterns {
    /// The layer to repeat for a paint of `item`. `None` when the paint's source shows instead.
    pub fn of<'a>(&'a self, item: &Item, paint: &'a Paint) -> Option<(&'a Pattern, &'a Arc<Tile>)> {
        let pattern = paint.pattern.as_ref()?;
        Some((pattern, self.tile(item, &pattern.layer)?))
    }

    /// A layer that `item` shows. `None` when it is gone or would end up inside itself.
    pub fn tile(&self, item: &Item, layer: &str) -> Option<&Arc<Tile>> {
        let tile = self.tiles.get(layer)?;
        (!self.is_loop(&item.node.id, layer)).then_some(tile)
    }

    /// The patterns of two scenes of one document.
    pub fn join(first: &Arc<Self>, last: &Arc<Self>) -> Arc<Self> {
        if Arc::ptr_eq(first, last) || last.tiles.is_empty() {
            return first.clone();
        }
        let mut both = (**first).clone();
        let more = last
            .tiles
            .iter()
            .map(|(id, tile)| (id.clone(), tile.clone()));
        both.tiles.extend(more);
        both.loops.extend(last.loops.iter().cloned());
        Arc::new(both)
    }

    pub fn is_loop(&self, layer: &str, source: &str) -> bool {
        // Most documents have no loops, and asking needs copies.
        !self.loops.is_empty() && self.loops.contains(&(layer.to_owned(), source.to_owned()))
    }

    /// Whether the patterns on a layer look the same as in `old`, down to patterns in what they
    /// repeat.
    pub fn match_on(&self, old: &Self, node: &Node) -> bool {
        self.agree(
            old,
            names(node).map(|name| (node.id.as_str(), name)).collect(),
        )
    }

    fn agree<'a>(&'a self, old: &'a Self, mut left: Vec<(&'a str, &'a str)>) -> bool {
        let mut seen = HashSet::new();
        while let Some((layer, source)) = left.pop() {
            let looped = self.is_loop(layer, source);
            if looped != old.is_loop(layer, source) {
                return false;
            }
            if looped || !seen.insert(source) {
                continue;
            }
            match (self.tiles.get(source), old.tiles.get(source)) {
                (None, None) => {}
                (Some(own), Some(old)) if Arc::ptr_eq(own, old) || own.looks_like(old) => {
                    for item in &own.scene.items {
                        let id = item.node.id.as_str();
                        left.extend(names(&item.node).map(|name| (id, name)));
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// Writes what the patterns on a layer look like, for telling two drawings apart.
    pub fn describe(&self, node: &Node, out: &mut impl Write) {
        let mut seen = HashSet::new();
        let mut left: Vec<&str> = names(node).collect();
        while let Some(source) = left.pop() {
            let tile = self.tiles.get(source).filter(|_| seen.insert(source));
            let Some(tile) = tile else { continue };
            for item in &tile.scene.items {
                let node = item.node.artwork();
                write!(out, "{node:?}{:?}{:?}", item.local, item.reach).ok();
                left.extend(names(&item.node));
            }
            for image in tile.scene.images.values() {
                write!(out, "{:?}", Arc::as_ptr(image)).ok();
            }
        }
    }

    /// Finds everything the patterns in `scene` repeat. `document` is not expanded.
    pub fn prepare(scene: &Scene, document: &Document, known: Option<&Known>) -> Self {
        let mut found = Self::default();
        let mut left: Vec<(String, String)> = Vec::new();
        let ask = |items: &[Item], left: &mut Vec<(String, String)>| {
            for item in items {
                let id = &item.node.id;
                left.extend(names(&item.node).map(|name| (id.clone(), name.to_owned())));
            }
        };
        ask(&scene.items, &mut left);
        if left.is_empty() {
            return found;
        }
        let mut finder = Finder {
            scene,
            document,
            known,
            above: None,
            pages: HashMap::new(),
        };
        let mut seen = HashSet::new();
        while let Some((layer, source)) = left.pop() {
            if document.pattern_loops(&layer, &source) {
                found.loops.insert((layer, source.clone()));
            }
            if !seen.insert(source.clone()) {
                continue;
            }
            if let Some(tile) = finder.find(&source) {
                ask(&tile.scene.items, &mut left);
                found.tiles.insert(source, tile);
            }
        }
        if let Some(known) = known {
            found.keep_pictures(&known.kept.patterns);
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Takes over the tiles that look the same in `old`, with the pictures that were drawn of them.
    pub fn keep_pictures(&mut self, old: &Self) {
        let same = |source: &&String| self.agree(old, vec![("", source.as_str())]);
        let same: Vec<_> = self.tiles.keys().filter(same).cloned().collect();
        for source in same {
            if let Some(tile) = old.tiles.get(&source) {
                self.tiles.insert(source, tile.clone());
            }
        }
    }
}

struct Finder<'a> {
    scene: &'a Scene,
    document: &'a Document,
    known: Option<&'a Known<'a>>,
    /// The layer around each layer, read when first needed.
    above: Option<HashMap<&'a str, &'a str>>,
    /// Scenes of top-level layers that are not in `scene`.
    pages: HashMap<String, Scene>,
}

impl Finder<'_> {
    fn root(&mut self, id: &str) -> Option<String> {
        let first = id.split('/').next()?;
        let document = self.document;
        let above = self.above.get_or_insert_with(|| {
            let nodes = document.nodes.values();
            let pairs = nodes.flat_map(|node| {
                let children = node.children.iter();
                children.map(|child| (child.as_str(), node.id.as_str()))
            });
            pairs.collect()
        });
        let mut root = document.nodes.get(first)?.id.as_str();
        while let Some(parent) = above.get(root) {
            root = parent;
        }
        Some(root.to_owned())
    }

    fn find(&mut self, id: &str) -> Option<Arc<Tile>> {
        let cut = |scene: &Scene| Tile::cut(scene, *scene.index.get(id)?).map(Arc::new);
        if self.scene.index.contains_key(id) {
            return cut(self.scene);
        }
        let root = self.root(id)?;
        if let Some(known) = self.known {
            if known.stale.contains(root.as_str()) {
                if known.fresh.index.contains_key(id) {
                    return cut(known.fresh);
                }
            } else if known.kept.index.contains_key(id) {
                return cut(known.kept);
            } else if let Some(tile) = known.kept.patterns.tiles.get(id) {
                return Some(tile.clone());
            }
        }
        if !self.pages.contains_key(&root) {
            let part = self.document.expanded_roots(vec![root.clone()]).ok()?;
            let scene = resolve_expanded(&part, &self.scene.images);
            self.pages.insert(root.clone(), scene);
        }
        cut(self.pages.get(&root)?)
    }
}
