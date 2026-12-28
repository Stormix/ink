//! Takes layers from a scene that is already laid out instead of laying them out again.
//!
//! Each top-level layer is resolved and laid out on its own. What it shows depends only on the
//! layers inside it, on components, and on the document's design system, fonts and assets.

use crate::{
    Item, Scene, arrange, motion, next_layout, paint,
    patterns::{Known, Patterns},
};
use ink_model::{Document, EffectKind, Node, Shader, Source, is_video_mime};
use std::{
    collections::{HashMap, HashSet},
    panic::resume_unwind,
    sync::Arc,
    thread,
};

/// Copying fewer layers than this is not worth another thread.
const SHARE: usize = 8192;
const MOST_THREADS: usize = 4;

/// What an edit left alone in a scene, and new layouts for the rest.
pub struct Update<'a> {
    kept: &'a Scene,
    /// Top-level layers that the edit changed, added or removed.
    stale: HashSet<&'a str>,
    fresh: Scene,
    /// The edited document, for layers that patterns repeat from pages that are not drawn.
    whole: &'a Document,
}

/// A top-level layer and everything in it.
struct Piece<'a> {
    scene: &'a Scene,
    start: usize,
    /// Where it goes in the new scene.
    base: usize,
    items: &'a [Item],
}

impl Scene {
    /// The scene of one page, which `Document::page_view` made from the document this one shows.
    /// `None` unless this is an editor scene with all of the page's layers.
    pub fn page(&self, page: &Document) -> Option<Self> {
        self.expanded.as_ref()?;
        let same = Update {
            kept: self,
            stale: HashSet::new(),
            fresh: Self::default(),
            whole: page,
        };
        same.scene(page)
    }

    /// `resolve_for_editor(after)`, when this is that scene for `before`. See `update`.
    pub fn updated(&self, before: &Document, after: &Document) -> Option<Self> {
        self.update(before, after)?.scene(after)
    }

    /// Lays out the top-level layers that differ, when this is the editor scene for `before`. Both
    /// documents have to be valid.
    ///
    /// `None` when the edit can reach further than the layers it changed.
    pub fn update<'a>(&'a self, before: &'a Document, after: &'a Document) -> Option<Update<'a>> {
        self.expanded.as_ref()?;
        if before.design != after.design
            || before.fonts != after.fonts
            || before.assets != after.assets
        {
            return None;
        }
        let stale = self.stale_roots(before, after)?;

        let roots = after.roots.iter();
        let roots = roots.filter(|root| stale.contains(root.as_str()));
        let part = after.expanded_roots(roots.cloned().collect()).ok()?;
        let mut fresh = arrange(&part, &self.images);
        // Overrides in an instance make a new copy of a shader each time. Drawing finds a program
        // by the address of its source, so keep the one that has a program already.
        for item in &mut fresh.items {
            if shaders(&item.node).next().is_some()
                && let Some(old) = self.get(&item.node.id)
                && old.node.appearance == item.node.appearance
            {
                item.node.appearance.clone_from(&old.node.appearance);
            }
        }
        Some(Update {
            kept: self,
            stale,
            fresh,
            whole: after,
        })
    }

    fn stale_roots<'a>(
        &'a self,
        before: &'a Document,
        after: &'a Document,
    ) -> Option<HashSet<&'a str>> {
        // An edit that leaves the same hierarchy can follow the existing parent links.
        if before.roots == after.roots && before.nodes.keys().eq(after.nodes.keys()) {
            let mut stale = HashSet::new();
            for (old, new) in before.nodes.values().zip(after.nodes.values()) {
                if old == new {
                    continue;
                }
                if old.children != new.children || old.component != new.component {
                    return moved_roots(before, after);
                }
                let mut item = self.get(&old.id)?;
                loop {
                    if before.nodes.get(&item.node.id)?.component {
                        return None;
                    }
                    let Some(index) = item.parent_index else {
                        stale.insert(item.node.id.as_str());
                        break;
                    };
                    item = &self.items[index];
                }
            }
            return Some(stale);
        }
        moved_roots(before, after)
    }

    /// Layers here that can differ from another scene. The rest were taken from the same layout,
    /// so nothing about them has to be compared.
    pub fn changed_items<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = &'a Item> {
        let mut same = false;
        self.items.iter().filter(move |item| {
            if item.parent_index.is_none() {
                let layout = self.layouts.get(&item.node.id);
                same = layout.is_some() && layout == other.layouts.get(&item.node.id);
            }
            !same
        })
    }
}

impl Update<'_> {
    /// The scene of one page of the edited document.
    pub fn page(&self, document: &Document, page: &str) -> Option<Scene> {
        let on_page = |root: &&String| {
            let node = document.nodes.get(*root);
            node.is_some_and(|node| node.page_id == page)
        };
        self.scene(&Document {
            roots: document.roots.iter().filter(on_page).cloned().collect(),
            ..document.clone_without_nodes()
        })
    }

    /// The scene of the edited document or of one of its page views. Reads no layers from it.
    pub fn scene(&self, document: &Document) -> Option<Scene> {
        let pieces = self.pieces(&document.roots)?;
        let mut scene = gather(&pieces);
        let mut assets = document.assets.values();
        if assets.any(|asset| is_video_mime(&asset.mime)) {
            let mut videos = Vec::new();
            for item in scene.items.iter().filter(|item| item.visible) {
                motion::find_videos(document, &item.node, &mut videos);
            }
            scene.videos = videos.into();
        }
        scene.expanded = Some(Arc::new(crate::Expanded::deferred(document, &scene.items)));
        let kept = self.kept;
        scene.shaders = Arc::new(if kept.shaders.skipped {
            // Fewer layers can leave room for programs that did not fit before.
            paint::Programs::prepare(&scene.items)
        } else {
            let fits = |new: &&Item| {
                let old = kept.get(&new.node.id);
                old.is_some_and(|old| same_shaders(old, new))
            };
            let changed = scene.changed_items(kept).filter(|item| !fits(item));
            let changed: Vec<&Item> = changed.collect();
            let mut programs = kept.shaders.subset(&scene.items);
            programs.refresh(&changed);
            programs
        });
        let known = Known {
            kept,
            fresh: &self.fresh,
            stale: &self.stale,
        };
        scene.patterns = Arc::new(Patterns::prepare(&scene, self.whole, Some(&known)));
        self.renew(&mut scene);
        Some(scene)
    }

    /// Marks top-level layers as changed when a pattern in them repeats something that changed.
    fn renew(&self, scene: &mut Scene) {
        let old = &self.kept.patterns;
        let mut roots = HashSet::new();
        for (index, item) in scene.items.iter().enumerate() {
            if !scene.patterns.match_on(old, &item.node) {
                let above = |index: &usize| scene.items[*index].parent_index;
                let root = std::iter::successors(Some(index), above).last();
                roots.insert(scene.items[root.unwrap_or(index)].node.id.clone());
            }
        }
        if !roots.is_empty() {
            let layout = next_layout();
            let layouts = Arc::make_mut(&mut scene.layouts);
            layouts.extend(roots.into_iter().map(|root| (root, layout)));
        }
    }

    fn pieces(&self, roots: &[String]) -> Option<Vec<Piece<'_>>> {
        let mut base = 0;
        let piece = |root: &String| {
            let scene = if self.stale.contains(root.as_str()) {
                &self.fresh
            } else {
                self.kept
            };
            let start = *scene.index.get(root)?;
            let (first, rest) = scene.items[start..].split_first()?;
            if first.parent_index.is_some() {
                return None;
            }
            let inside = rest.iter().take_while(|item| item.parent_index.is_some());
            let end = start + 1 + inside.count();
            let piece = Piece {
                scene,
                start,
                base,
                items: &scene.items[start..end],
            };
            base += piece.items.len();
            Some(piece)
        };
        roots.iter().map(piece).collect()
    }
}

/// Puts copies of the layers in one scene, without what covers all of them.
fn gather(pieces: &[Piece]) -> Scene {
    let count: usize = pieces.iter().map(|piece| piece.items.len()).sum();
    let share = count
        .div_ceil((count / SHARE).clamp(1, MOST_THREADS))
        .max(1);
    let mut shares = pieces.chunk_by(|a, b| a.base / share == b.base / share);
    let first = shares.next().unwrap_or_default();
    thread::scope(|scope| {
        let rest: Vec<_> = shares
            .map(|share| scope.spawn(move || copies(share, 0)))
            .collect();
        let mut scene = describe(pieces, count);
        scene.items = copies(first, count);
        for share in rest {
            let mut items = share.join().unwrap_or_else(|panic| resume_unwind(panic));
            scene.items.append(&mut items);
        }
        scene
    })
}

/// Copies of the layers, for their place in the new scene.
fn copies(pieces: &[Piece], room: usize) -> Vec<Item> {
    let count = pieces.iter().map(|piece| piece.items.len()).sum::<usize>();
    let mut items = Vec::with_capacity(room.max(count));
    for piece in pieces {
        let shift = |index: &mut usize| *index = *index - piece.start + piece.base;
        for item in piece.items {
            let mut item = item.clone();
            item.parent_index.iter_mut().for_each(shift);
            item.children.iter_mut().for_each(shift);
            items.push(item);
        }
    }
    items
}

/// A scene that knows where its layers go, but does not have them yet.
fn describe(pieces: &[Piece], count: usize) -> Scene {
    let mut scene = Scene::default();
    scene.index.reserve(count);
    let mut layouts = HashMap::new();
    let mut levels: Vec<usize> = Vec::new();
    for piece in pieces {
        let from = piece.scene;
        let root = &piece.items[0].node.id;
        if let Some(layout) = from.layouts.get(root) {
            layouts.insert(root.clone(), *layout);
        }
        levels.clear();
        for (offset, item) in piece.items.iter().enumerate() {
            for asset in item.node.images() {
                if !scene.images.contains_key(asset)
                    && let Some(image) = from.images.get(asset)
                {
                    scene.images.insert(asset.into(), image.clone());
                }
            }
            let parent = item.parent_index;
            let level = parent.map_or(1, |parent| levels[parent - piece.start] + 1);
            levels.push(level);
            scene.depth = scene.depth.max(level);
            let id = item.node.id.clone();
            scene.index.insert(id, piece.base + offset);
        }
    }
    scene.layouts = Arc::new(layouts);
    scene
}

/// When the hierarchy changed, both the previous and the new parents need layout.
fn moved_roots<'a>(before: &'a Document, after: &'a Document) -> Option<HashSet<&'a str>> {
    let edited = after
        .nodes
        .iter()
        .filter(|(id, node)| before.nodes.get(*id) != Some(*node))
        .map(|(id, _)| id);
    let removed = before
        .nodes
        .keys()
        .filter(|id| !after.nodes.contains_key(*id));
    let changed = edited.chain(removed).map(String::as_str).collect();
    let mut stale = holders(before, &changed)?;
    stale.extend(holders(after, &changed)?);
    Some(stale)
}

/// The top-level layers that changed layers are in. `None` when one belongs to a component, which
/// instances anywhere can show, or is not on these pages.
fn holders<'a>(document: &'a Document, changed: &HashSet<&str>) -> Option<HashSet<&'a str>> {
    let exists = |id: &&&str| document.nodes.contains_key(**id);
    let mut left = changed.iter().filter(exists).count();
    let mut holders = HashSet::new();
    let mut stack: Vec<_> = document.roots.iter().map(|id| (id, id, false)).collect();
    while left > 0 {
        let (root, id, shared) = stack.pop()?;
        let node = document.nodes.get(id)?;
        let shared = shared || node.component;
        if changed.contains(id.as_str()) {
            if shared {
                return None;
            }
            left -= 1;
            holders.insert(root.as_str());
        }
        stack.extend(node.children.iter().map(|child| (root, child, shared)));
    }
    Some(holders)
}

/// Whether a program prepared for one version of a layer also fits another. Drawing finds it by the
/// address of its source, so an equal copy of a shader does not count.
fn same_shaders(old: &Item, new: &Item) -> bool {
    old.visible == new.visible
        && old.node.opacity == new.node.opacity
        && old.node.appearance == new.node.appearance
        && shaders(&old.node)
            .zip(shaders(&new.node))
            .all(|(a, b)| std::ptr::eq(a.pen_ref(), b.pen_ref()))
}

fn shaders(node: &Node) -> impl Iterator<Item = &Shader> {
    let look = &node.appearance;
    let paints = look.fills.iter().chain(&look.stroke.paints);
    let paints = paints.filter_map(|paint| match &paint.source {
        Source::Shader { shader } => Some(shader),
        _ => None,
    });
    let effects = look.effects.iter().filter_map(|effect| match &effect.kind {
        EffectKind::Shader(shader) => Some(shader),
        _ => None,
    });
    paints.chain(effects)
}
