//! Resolves an Ink document into positioned items and draws them.
//!
//! The same resolved [`Scene`] drives hit testing, pixels, SVG and inspection, so the editor and
//! agents always agree on geometry. World space is the document's own coordinate space.
//!
//! - Rotation is in degrees clockwise about the centre of the box.
//! - The first child paints at the back.
//! - By default strokes sit inside rectangles, ellipses and frames, and are centred on paths and text.
//! - A `None` fill draws nothing, including for text.

pub mod deck;
pub mod export;
mod clickable;
mod geometry;
mod hit;
mod html;
mod image;
mod layout;
mod motion;
mod paint;
pub mod play;
mod style;
mod svg;
pub mod text;
mod tiles;

pub use self::image::is_picture;
pub use clickable::{Clickable, clickable};
pub use export::*;
pub use paint::{png, png_of, raster, thumbnail};
pub use svg::svg;
pub use tiles::tile;

use ink_model::{Command, Document, Kind, Node, Point, Rect, Sizing};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use tiny_skia::{Path, Transform};

/// One layer in paint order. Layers inside an instance have ids like `instance/child`.
#[derive(Clone, Debug)]
pub struct Item {
    /// Instances are already resolved here. Sizes stay as authored; see `local` for results.
    pub node: Node,
    /// Upright world bounds of the box, after rotation.
    pub bounds: Rect,
    pub parent: Option<String>,
    /// Resolved box in the parent's coordinates, before this node's own rotation.
    pub local: Rect,
    /// World bounds of everything painted, including shadows, strokes and children.
    pub reach: Rect,
    /// False when the layer or any ancestor is hidden.
    pub visible: bool,
    /// True when the layer or any ancestor is locked.
    pub locked: bool,
    /// Shaped text with line positions, for text layers.
    pub text: Option<Arc<text::Block>>,
    outline: Option<Arc<Path>>,
    /// Maps the node's own space, with its origin at the box corner, into the world.
    world: Transform,
    parent_index: Option<usize>,
    children: Vec<usize>,
    /// Children paint outside the box or its rounded corners.
    overflows: bool,
}

/// Decoded images by asset.
type Images = BTreeMap<String, Arc<image::Image>>;

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub items: Vec<Item>,
    index: HashMap<String, usize>,
    expanded: Option<Arc<Document>>,
    images: Images,
    depth: usize,
}

impl Item {
    /// World corners in order: top left, top right, bottom right, bottom left, before rotation.
    pub fn corners(&self) -> [Point; 4] {
        geometry::corners(self.world, self.frame())
    }

    /// Converts a world point into this node's space, where the box starts at zero.
    pub fn to_local(&self, point: Point) -> Point {
        let inverse = self.world.invert().unwrap_or_default();
        geometry::map(inverse, point)
    }

    /// Converts a point in this node's space, such as a path anchor, into the world.
    pub fn to_world(&self, point: Point) -> Point {
        geometry::map(self.world, point)
    }

    /// Rotation in the world, in degrees clockwise.
    pub fn angle(&self) -> f32 {
        geometry::turn(self.world)
    }

    pub fn path_to_world(&self, point: Point) -> Point {
        self.to_world(ink_paths::from_view(
            &self.node,
            self.local.width,
            self.local.height,
            point,
        ))
    }

    pub fn world_to_path(&self, point: Point) -> Point {
        ink_paths::to_view(
            &self.node,
            self.local.width,
            self.local.height,
            self.to_local(point),
        )
    }

    /// Maps the node's own space into its parent's.
    fn placement(&self) -> Transform {
        geometry::placement(self.local, &self.node)
    }

    fn frame(&self) -> Rect {
        Rect {
            x: 0.,
            y: 0.,
            width: self.local.width,
            height: self.local.height,
        }
    }
}

impl Scene {
    pub fn get(&self, id: &str) -> Option<&Item> {
        self.index.get(id).map(|index| &self.items[*index])
    }

    /// Where the boxes of some layers start on the page, before each layer's own rotation.
    pub fn starts(&self, ids: Vec<String>) -> Result<Vec<(String, Point)>, String> {
        let start = |id: String| {
            let item = self.get(&id);
            let item = item.ok_or_else(|| format!("There is no layer {id}"))?;
            let (width, height) = (item.local.width, item.local.height);
            let middle = item.to_world(Point {
                x: width / 2.,
                y: height / 2.,
            });
            let at = Point {
                x: middle.x - width / 2.,
                y: middle.y - height / 2.,
            };
            Ok((id, at))
        };
        ids.into_iter().map(start).collect()
    }

    /// The resolved layers used by the inspector and layer tree for an editor scene.
    pub fn expanded(&self) -> Option<&Arc<Document>> {
        self.expanded.as_ref()
    }

    /// Preview independent root layers using only this page's resolved artwork.
    /// Any change that could affect other layers needs the normal layout pass.
    pub fn preview_move(&self, document: &Document, commands: &[Command]) -> Option<Self> {
        let mut moves = Vec::with_capacity(commands.len());
        for command in commands {
            let Command::Update { id, patch } = command else {
                return None;
            };
            let index = *self.index.get(id)?;
            let node = document.nodes.get(id)?;
            if patch.len() != 2
                || self.items[index].parent.is_some()
                || !node.children.is_empty()
                || node.kind == Kind::Instance
                || node.component
                || !node.design.bindings.is_empty()
                || !node.design.styles.is_empty()
            {
                return None;
            }
            let at = Point {
                x: patch.get("x")?.as_f64()? as f32,
                y: patch.get("y")?.as_f64()? as f32,
            };
            if !at.is_valid() {
                return None;
            }
            moves.push((index, at));
        }
        let mut scene = self.clone();
        let expanded = Arc::make_mut(scene.expanded.as_mut()?);
        for (index, at) in moves {
            let item = &mut scene.items[index];
            let node = expanded.nodes.get_mut(&item.node.id)?;
            (node.x, node.y) = (at.x, at.y);
            (item.node.x, item.node.y) = (at.x, at.y);
            (item.local.x, item.local.y) = (at.x, at.y);
            item.world = item.placement();
            item.bounds = geometry::cover(item.world, item.frame());
            measure_reach(&mut scene.items, index);
        }
        Some(scene)
    }

    /// Union of everything visible. `None` when there is nothing to see.
    pub fn extent(&self) -> Option<Rect> {
        self.items
            .iter()
            .filter(|item| item.parent_index.is_none() && item.visible)
            .map(|item| item.reach)
            .reduce(geometry::union)
    }
}

/// Lays out a document. An invalid document resolves to an empty scene.
pub fn resolve(document: &Document) -> Scene {
    resolve_inner(document, false)
}

/// Keep the same component expansion for editing so the window needn't repeat it.
pub fn resolve_for_editor(document: &Document) -> Scene {
    resolve_inner(document, true)
}

/// `resolve_for_editor` with a layer in one of its states.
pub fn resolve_posed(document: &Document, owner: &str, state: &str) -> Scene {
    let Ok(mut expanded) = document.expanded() else {
        return Scene::default();
    };
    expanded.pose(owner, state);
    let mut scene = resolve_expanded(&expanded, &Images::new());
    scene.expanded = Some(Arc::new(expanded));
    scene
}

fn resolve_inner(document: &Document, retain: bool) -> Scene {
    let Ok(expanded) = document.expanded() else {
        return Scene::default();
    };
    let mut scene = resolve_expanded(&expanded, &Images::new());
    if retain {
        scene.expanded = Some(Arc::new(expanded));
    }
    scene
}

/// Lays out a document that is expanded already. `known` has decoded images by asset, which saves
/// reading them again.
pub(crate) fn resolve_expanded(document: &Document, known: &Images) -> Scene {
    let depth = depth(document);
    let mut scene = with_stack(depth, || build(document, known));
    scene.depth = depth;
    scene
}

/// Runs recursive work for a hierarchy of the given depth. Deep ones get their own stack, since
/// the main thread only has 1 MB on Windows.
fn with_stack<T: Send>(depth: usize, work: impl FnOnce() -> T + Send) -> T {
    if depth <= 24 {
        return work();
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn_scoped(scope, work)
            .expect("the system can start a thread")
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn depth(document: &Document) -> usize {
    let mut deepest = 0;
    let mut stack: Vec<_> = document.roots.iter().map(|id| (id, 1)).collect();
    while let Some((id, level)) = stack.pop() {
        deepest = deepest.max(level);
        if let Some(node) = document.nodes.get(id) {
            stack.extend(node.children.iter().map(|id| (id, level + 1)));
        }
    }
    deepest
}

fn build(document: &Document, known: &Images) -> Scene {
    let fonts = text::Fonts::of(document);
    let boxes = layout::solve(document, &fonts);
    let mut scene = Scene::default();
    let mut stack: Vec<_> = document.roots.iter().rev().map(|id| (id, None)).collect();
    while let Some((id, parent_index)) = stack.pop() {
        let Some(node) = document.nodes.get(id) else {
            continue;
        };
        let local = boxes.get(id.as_str()).copied().unwrap_or_default();
        let index = scene.items.len();
        let parent = parent_index.map(|parent: usize| &mut scene.items[parent]);
        let (base, visible, locked) =
            parent.map_or((Transform::identity(), true, false), |parent| {
                parent.children.push(index);
                (parent.world, parent.visible, parent.locked)
            });
        let world = base.pre_concat(geometry::placement(local, node));
        let text = (node.kind == Kind::Text)
            .then(|| fonts.shape(node, wrap(node, local), Some(local.height)));
        let outline = geometry::curves(node, local).map(Arc::new);
        let bounds = geometry::cover(
            world,
            Rect {
                x: 0.,
                y: 0.,
                ..local
            },
        );
        for asset in node.images() {
            let load = || document.assets.get(asset).and_then(image::load);
            if !scene.images.contains_key(asset)
                && let Some(image) = known.get(asset).cloned().or_else(load)
            {
                scene.images.insert(asset.into(), image);
            }
        }
        scene.index.insert(id.clone(), index);
        stack.extend(node.children.iter().rev().map(|child| (child, Some(index))));
        scene.items.push(Item {
            node: node.clone(),
            bounds,
            parent: parent_index.map(|parent| scene.items[parent].node.id.clone()),
            local,
            reach: bounds,
            visible: visible && node.visible,
            locked: locked || node.locked,
            text,
            outline,
            world,
            parent_index,
            children: Vec::new(),
            overflows: false,
        });
    }
    // Children always follow their parent, so walking backwards sees them first.
    for index in (0..scene.items.len()).rev() {
        measure_reach(&mut scene.items, index);
    }
    scene
}

/// The width a text layer's lines have to fit in.
fn wrap(node: &Node, local: Rect) -> Option<f32> {
    // The slack keeps rounding from wrapping a line that was measured to fit exactly.
    (node.width_mode != Sizing::Fit).then_some(local.width + 0.01)
}

fn measure_reach(items: &mut [Item], index: usize) {
    let item = &items[index];
    let node = &item.node;
    let mut own = item.frame();
    let outline = item.text.as_ref().and_then(|text| text.outline.as_ref());
    if let Some(path) = outline.or(item.outline.as_deref()) {
        own = geometry::union(own, geometry::from_path(path));
    }
    let mut reach = geometry::cover(item.world, paint::stroke_reach(item, own));
    let inside = item
        .children
        .iter()
        .map(|child| &items[*child])
        .filter(|child| child.node.visible)
        .map(|child| child.reach)
        .reduce(geometry::union);
    let mut overflows = false;
    if let Some(inside) = inside {
        // A square this far inside the box clears its rounded corners.
        let inset = geometry::corner(
            item.local,
            ink_paths::radii(node, item.local.width, item.local.height),
        )
        .max()
            * (1. - std::f32::consts::FRAC_1_SQRT_2);
        overflows = !geometry::upright(item.world)
            || !geometry::covers(geometry::grow(item.bounds, -inset), inside);
        if node.clip {
            if let Some(inside) = geometry::intersect(item.bounds, inside) {
                reach = geometry::union(reach, inside);
            }
        } else {
            reach = geometry::union(reach, inside);
        }
    }
    let reach = paint::effect_reach(node, item.world, reach);
    items[index].reach = reach;
    items[index].overflows = overflows;
}
