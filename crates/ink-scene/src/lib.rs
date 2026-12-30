//! Resolves an Ink document into positioned items and draws them.
//!
//! The same resolved [`Scene`] drives hit testing, pixels, SVG and inspection, so the editor and
//! agents always agree on geometry. World space is the document's own coordinate space.
//!
//! - Rotation is in degrees clockwise about the centre of the box.
//! - The first child paints at the back.
//! - By default strokes sit inside rectangles, ellipses and frames, and are centred on paths and text.
//! - A `None` fill draws nothing, including for text.

mod boolean;
mod clickable;
mod color_space;
pub mod cutout;
pub mod deck;
mod effect_code;
pub mod export;
pub mod film;
mod geometry;
mod headroom;
mod hit;
mod html;
mod image;
mod layout;
mod light;
mod masks;
mod model;
mod motion;
mod paint;
mod patterns;
pub mod play;
pub mod polygon;
mod reduced_motion;
mod reuse;
pub mod screenshot;
#[doc(hidden)]
pub mod shader;
mod style;
mod svg;
pub mod text;
pub mod tidy;
mod tiles;
mod tilt;

pub use self::image::{Image, is_picture, still};
pub use clickable::{Clickable, clickable, visit_prototype_actions};
pub use effect_code::{
    EffectCode, EffectControl, EffectFile, EffectList, EffectPlace, EffectSetting, EffectSource,
    EffectTarget, effect_code, effect_places, effect_problems,
};
pub use export::*;
pub use headroom::gain_tile;
pub use ink_mesh::{Camera, Clip, Model, Slot, clips as model_clips, outline as model_outline, slots as model_slots};
pub use model::{OpenModel, model_camera, open_model};
pub use motion::Clock;
pub use paint::{can_preview_shader, png, png_of, png_size, raster, thumbnail};
pub use reuse::Update;
pub use shader::{
    Fault as ShaderFault, ShaderCost, ShaderEstimate, ShaderLevel, ShaderTiming, TILE_SIDE,
    check as check_shader,
};
pub use svg::svg;
pub use tiles::{tile, tile_in};

use ink_model::{Command, Document, Drawn, Kind, Light, Node, PathData, Point, Rect};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tiny_skia::{Path, Transform};

/// Page views, animation frames and successive edits share resolved nodes until one changes.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(transparent)]
pub struct ResolvedNode(Arc<Node>);

impl std::ops::Deref for ResolvedNode {
    type Target = Node;

    fn deref(&self) -> &Node {
        &self.0
    }
}

impl std::ops::DerefMut for ResolvedNode {
    fn deref_mut(&mut self) -> &mut Node {
        Arc::make_mut(&mut self.0)
    }
}

/// One layer in paint order. Layers inside an instance have ids like `instance/child`.
#[derive(Clone, Debug)]
pub struct Item {
    /// Instances are already resolved here. Sizes stay as authored; see `local` for results.
    pub node: ResolvedNode,
    /// Upright world bounds of the box, after rotation.
    pub bounds: Rect,
    pub parent: Option<String>,
    /// Resolved box in the parent's coordinates, before this node's own rotation.
    pub local: Rect,
    grid_cell: Option<Rect>,
    /// World bounds of everything painted, including shadows, strokes and children.
    pub reach: Rect,
    /// False when the layer or any ancestor is hidden.
    pub visible: bool,
    /// True when the layer or any ancestor is locked.
    pub locked: bool,
    /// Shaped text with line positions, for text layers.
    pub text: Option<Arc<text::Block>>,
    outline: Option<Arc<Path>>,
    /// What a boolean group's layers come to, in its own space.
    combined: Option<Arc<PathData>>,
    /// Part of the outline of a boolean group around it, which draws it.
    absorbed: bool,
    /// Maps the node's own space, with its origin at the box corner, into the world.
    world: Transform,
    parent_index: Option<usize>,
    /// The layers it draws. A boolean group draws none; see `boolean::members`.
    children: Vec<usize>,
    /// Children paint outside the box or its rounded corners.
    overflows: bool,
    /// The document's light, when some of the layer's effects follow it.
    light: Option<Light>,
    /// How a moment turns it out of the page. Everything else about it is as if it lay flat, except
    /// `reach`, which is what shows.
    tilted: Option<tilt::Tilted>,
    /// The part of its stroke that a moment draws.
    drawn: Option<Drawn>,
}

/// Decoded images by asset.
/// The inspector needs a map of resolved nodes. A script or renderer usually needs only
/// the scene items. Freeze their references here so animating a scene cannot change its map.
#[derive(Debug)]
enum Expanded {
    Ready(Arc<Document>),
    Deferred {
        base: Box<Document>,
        layers: Vec<ResolvedNode>,
        value: std::sync::OnceLock<Arc<Document>>,
    },
}

impl Expanded {
    fn deferred(document: &Document, items: &[Item]) -> Self {
        Self::Deferred {
            base: Box::new(document.clone_without_nodes()),
            layers: items.iter().map(|item| item.node.clone()).collect(),
            value: std::sync::OnceLock::new(),
        }
    }

    fn document(&self) -> &Arc<Document> {
        match self {
            Self::Ready(document) => document,
            Self::Deferred { base, layers, value } => value.get_or_init(|| {
                let mut document = base.clone_without_nodes();
                let mut sorted: Vec<_> = layers.iter().collect();
                sorted.sort_unstable_by(|a, b| a.id.cmp(&b.id));
                document.nodes = sorted.into_iter()
                    .map(|node| (node.id.clone(), (**node).clone()))
                    .collect();
                Arc::new(document)
            }),
        }
    }
}

type Images = BTreeMap<String, Arc<image::Image>>;

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub items: Vec<Item>,
    index: HashMap<String, usize>,
    expanded: Option<Arc<Expanded>>,
    images: Images,
    /// Video assets that visible layers paint with, from back to front.
    videos: Arc<[String]>,
    shaders: Arc<paint::Programs>,
    seconds: f32,
    pointer: Option<Point>,
    depth: usize,
    /// Models are drawn quickly, because the next picture is on its way.
    hurried: bool,
    /// The layers that patterns repeat.
    patterns: Arc<patterns::Patterns>,
    /// The layout pass each top-level layer comes from. Where two scenes agree, that layer and
    /// everything in it are the same in both.
    layouts: Arc<HashMap<String, u64>>,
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
        self.expanded.as_ref().map(|expanded| expanded.document())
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
        scene.layouts = Arc::default();
        let mut expanded = self.expanded()?.clone();
        let document = Arc::make_mut(&mut expanded);
        for (index, at) in moves {
            let item = &mut scene.items[index];
            let node = document.nodes.get_mut(&item.node.id)?;
            (node.x, node.y) = (at.x, at.y);
            (item.node.x, item.node.y) = (at.x, at.y);
            (item.local.x, item.local.y) = (at.x, at.y);
            item.world = item.placement();
            item.bounds = geometry::cover(item.world, item.frame());
            measure_reach(&mut scene.items, index);
        }
        scene.expanded = Some(Arc::new(Expanded::Ready(expanded)));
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
    scene.patterns = Arc::new(patterns::Patterns::prepare(&scene, document, None));
    scene.expanded = Some(Arc::new(Expanded::Ready(Arc::new(expanded))));
    scene
}

fn resolve_inner(document: &Document, retain: bool) -> Scene {
    let Ok(expanded) = document.expanded() else {
        return Scene::default();
    };
    let mut scene = resolve_isolated(&expanded, document);
    if retain {
        scene.expanded = Some(Arc::new(Expanded::Ready(Arc::new(expanded))));
    }
    scene
}

/// Lay out an expanded subtree without reapplying styles or bindings.
/// Pattern tiles can refer to layers outside it in the source document.
pub fn resolve_isolated(expanded: &Document, source: &Document) -> Scene {
    let mut scene = resolve_expanded(expanded, &Images::new());
    scene.patterns = Arc::new(patterns::Patterns::prepare(&scene, source, None));
    scene
}

/// Lays out a document that is expanded already. `known` has decoded images by asset, which saves
/// reading them again.
pub(crate) fn resolve_expanded(document: &Document, known: &Images) -> Scene {
    let mut scene = arrange(document, known);
    scene.shaders = Arc::new(paint::Programs::prepare(&scene.items));
    scene
}

/// `resolve_expanded` without preparing shaders.
fn arrange(document: &Document, known: &Images) -> Scene {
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
    let (boxes, cells) = layout::solve(document, &fonts);
    let mut scene = Scene::default();
    let mut videos = Vec::new();
    let mut stack: Vec<_> = document.roots.iter().rev().map(|id| (id, None)).collect();
    while let Some((id, parent_index)) = stack.pop() {
        let Some(node) = document.nodes.get(id) else {
            continue;
        };
        let local = boxes.get(id.as_str()).copied().unwrap_or_default();
        let index = scene.items.len();
        let parent = parent_index.map(|parent: usize| &mut scene.items[parent]);
        let (base, visible, locked, absorbed) =
            parent.map_or((Transform::identity(), true, false, false), |parent| {
                let combines = parent.node.is_boolean();
                if !combines {
                    parent.children.push(index);
                }
                let absorbed = combines || parent.absorbed;
                (parent.world, parent.visible, parent.locked, absorbed)
            });
        let world = base.pre_concat(geometry::placement(local, node));
        let text = (node.kind == Kind::Text)
            .then(|| fonts.place(node, local));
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
        if visible && node.visible {
            motion::find_videos(document, node, &mut videos);
        }
        scene.index.insert(id.clone(), index);
        stack.extend(node.children.iter().rev().map(|child| (child, Some(index))));
        scene.items.push(Item {
            node: ResolvedNode(Arc::new(node.clone())),
            bounds,
            parent: parent_index.map(|parent| scene.items[parent].node.id.clone()),
            local,
            grid_cell: cells.get(id.as_str()).copied(),
            reach: bounds,
            visible: visible && node.visible,
            locked: locked || node.locked,
            text,
            outline,
            combined: None,
            absorbed,
            world,
            parent_index,
            children: Vec::new(),
            overflows: false,
            light: node.appearance.light.and(document.design.light),
            tilted: None,
            drawn: None,
        });
    }
    // Children always follow their parent, so walking backwards sees them first.
    for index in (0..scene.items.len()).rev() {
        boolean::draw(&mut scene.items, index);
        measure_reach(&mut scene.items, index);
    }
    let layout = next_layout();
    let roots = document.roots.iter();
    scene.layouts = Arc::new(roots.map(|id| (id.clone(), layout)).collect());
    scene.videos = videos.into();
    scene
}

fn next_layout() -> u64 {
    static LAYOUTS: AtomicU64 = AtomicU64::new(0);
    LAYOUTS.fetch_add(1, Ordering::Relaxed)
}

/// The width a text layer's lines have to fit in.
fn wrap(node: &Node, local: Rect) -> Option<f32> {
    // The slack keeps rounding from wrapping a line that was measured to fit exactly.
    (!node.hugs_text()).then_some(local.width + 0.01)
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
    let inside = masks::inside(items, &item.children);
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
    let reach = paint::effect_reach(item, reach);
    items[index].reach = tilt::lean(&mut items[index], reach);
    items[index].overflows = overflows;
}
