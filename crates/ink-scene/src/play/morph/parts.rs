//! The tree of layers that is drawn between two views. Everything in it has a size and a place
//! already, so nothing flows again.

use super::{
    mix::{self, number, numbers},
    pairs::Side,
};
use crate::{Images, Item, geometry, geometry::Radii};
use ink_model::{Kind, Node, Point, Rect, TextAlign, VerticalAlign};
use std::collections::{BTreeMap, HashMap};
use tiny_skia::Transform;

/// Where a layer is on the screen.
#[derive(Clone, Copy)]
struct Pose {
    center: Point,
    size: [f32; 2],
    angle: f32,
    is_mirrored: bool,
}

impl Pose {
    fn of(item: &Item) -> Self {
        let size = [item.local.width, item.local.height];
        Self {
            center: item.to_world(Point {
                x: size[0] / 2.,
                y: size[1] / 2.,
            }),
            size,
            angle: item.angle(),
            is_mirrored: geometry::is_mirrored(item.world),
        }
    }

    fn upright(area: Rect) -> Self {
        Self {
            center: Point {
                x: area.x + area.width / 2.,
                y: area.y + area.height / 2.,
            },
            size: [area.width, area.height],
            angle: 0.,
            is_mirrored: false,
        }
    }

    fn toward(self, to: Self, at: f32) -> Self {
        // The short way round.
        let mut turn = (to.angle - self.angle + 180.).rem_euclid(360.) - 180.;
        if turn == -180. {
            turn = 180.;
        }
        Self {
            center: Point {
                x: number(self.center.x, to.center.x, at),
                y: number(self.center.y, to.center.y, at),
            },
            size: numbers(self.size, to.size, at),
            angle: self.angle + turn * at,
            is_mirrored: to.is_mirrored,
        }
    }

    fn world(self) -> Transform {
        let [x, y] = self.size.map(|side| side / 2.);
        let side = if self.is_mirrored { -1. } else { 1. };
        Transform::from_translate(self.center.x, self.center.y)
            .pre_rotate_at(self.angle, 0., 0.)
            .pre_scale(side, 1.)
            .pre_translate(-x, -y)
    }

    /// Where a version of this layer goes that only fades, while the layer turns into `other`.
    /// Text keeps its size, so that its lines stay as they are.
    fn faded(self, other: Self, node: &Node) -> Self {
        let mut pose = other;
        if self.is_mirrored != other.is_mirrored {
            (pose.angle, pose.is_mirrored) = (self.angle, self.is_mirrored);
        }
        if node.kind == Kind::Text {
            let across = match node.typography.align {
                TextAlign::Start | TextAlign::Left | TextAlign::Justify => -0.5,
                TextAlign::Center => 0.,
                TextAlign::Right => 0.5,
            };
            let down = match node.typography.vertical_align {
                VerticalAlign::Top => -0.5,
                VerticalAlign::Middle => 0.,
                VerticalAlign::Bottom => 0.5,
            };
            let by = Point {
                x: (other.size[0] - self.size[0]) * across,
                y: (other.size[1] - self.size[1]) * down,
            };
            let turn = Transform::from_translate(pose.center.x, pose.center.y);
            pose.center = geometry::map(turn.pre_rotate_at(pose.angle, 0., 0.), by);
            pose.size = self.size;
        }
        pose
    }
}

enum Spot {
    /// At the place its node says, in the layer around it.
    Rests,
    /// From one place on the screen to another.
    Moves(Pose, Pose),
    /// Over the layer around it, and this much past its left, top, right and bottom.
    Covers([f32; 4], [f32; 4]),
}

/// A layer of the pictures in between.
pub(super) struct Part {
    parent: Option<usize>,
    spot: Spot,
    from: Node,
    /// `None` when it looks the same all the time.
    to: Option<Node>,
}

pub(super) fn name(part: usize) -> String {
    part.to_string()
}

/// Puts a node where a transform from the space around it says.
fn settle(node: &mut Node, place: Transform, [width, height]: [f32; 2]) {
    let middle = Point {
        x: width / 2.,
        y: height / 2.,
    };
    let center = geometry::map(place, middle);
    (node.width, node.height) = (width, height);
    (node.x, node.y) = (center.x - middle.x, center.y - middle.y);
    node.rotation = geometry::turn(place);
    (node.flip_x, node.flip_y) = (geometry::is_mirrored(place), false);
}

fn between(outer: Transform, inner: Transform) -> Transform {
    outer.invert().unwrap_or_default().pre_concat(inner)
}

fn box_of(node: &Node) -> Rect {
    Rect {
        x: node.x,
        y: node.y,
        width: node.width,
        height: node.height,
    }
}

/// The layers at a moment. Parents come before what is in them.
pub(super) fn draw(parts: &[Part], at: f32) -> BTreeMap<String, Node> {
    // With the size of each part, and where the layer that it covers begins in it.
    let mut worlds: Vec<(Transform, [f32; 2], [f32; 2])> = Vec::with_capacity(parts.len());
    let mut nodes = BTreeMap::new();
    for (index, part) in parts.iter().enumerate() {
        let mut node = match &part.to {
            Some(to) => mix::node(&part.from, to, at),
            None => part.from.clone(),
        };
        let around = part.parent.map(|parent| worlds[parent]);
        let (around, room, start) = around.unwrap_or_default();
        let mut inset = [0.; 2];
        match part.spot {
            Spot::Rests => {
                node.x += start[0];
                node.y += start[1];
            }
            Spot::Moves(from, to) => {
                let pose = from.toward(to, at);
                settle(&mut node, between(around, pose.world()), pose.size);
            }
            Spot::Covers(from, to) => {
                let [left, top, right, bottom] = numbers(from, to, at);
                (node.x, node.y) = (-left, -top);
                inset = [left, top];
                node.width = room[0] + left + right;
                node.height = room[1] + top + bottom;
            }
        }
        let world = around.pre_concat(geometry::placement(box_of(&node), &node));
        worlds.push((world, [node.width, node.height], inset));
        node.id = name(index);
        nodes.insert(node.id.clone(), node);
    }
    nodes
}

/// What is around a layer at the start.
#[derive(Clone, Copy)]
struct Around {
    part: usize,
    world: Transform,
    /// Of everything around it together.
    opacity: f32,
}

/// How far a clip reaches past a layer at the start and at the end, and its corners.
#[derive(PartialEq)]
struct Hole {
    past: [[f32; 4]; 2],
    corners: [Radii; 2],
}

/// How a layer cuts off what is in it.
struct Clip {
    /// The layer in the first view.
    old: Option<usize>,
    /// For what was in it before, and for what comes in from elsewhere.
    holes: [Hole; 2],
}

/// A frame that only clips.
fn window(corners: Radii) -> Node {
    let mut node = mix::frame();
    node.clip = true;
    node.shape.corners = Some(corners.0);
    node.shape.smoothing = corners.1;
    node
}

#[derive(Clone, Copy)]
enum Layer {
    Old(usize),
    New(usize),
}

struct Builder<'a> {
    from: &'a Side<'a>,
    to: &'a Side<'a>,
    images: &'a Images,
    /// Layers of the second view that have some in them that move.
    holds: Vec<bool>,
    parts: Vec<Part>,
}

pub(super) fn build(from: &Side, to: &Side, images: &Images) -> Vec<Part> {
    let mut holds = vec![false; to.items.len()];
    for index in (0..to.items.len()).rev() {
        if let Some(parent) = to.items[index].parent_index {
            holds[parent] |= holds[index] || to.mates[index].is_some();
        }
    }
    let mut builder = Builder {
        from,
        to,
        images,
        holds,
        parts: vec![],
    };
    let mut stage = mix::frame();
    if let Some(root) = to.items.first() {
        (stage.width, stage.height) = (root.local.width, root.local.height);
    }
    let around = Around {
        part: builder.add(None, Spot::Rests, stage, None),
        world: Transform::identity(),
        opacity: 1.,
    };
    builder.fill(&from.tops(), &to.tops(), around, None);
    builder.parts
}

/// How far an area on the screen reaches past the sides of a box.
fn margins(world: Transform, size: [f32; 2], area: Rect) -> [f32; 4] {
    let area = geometry::cover(world.invert().unwrap_or_default(), area);
    let past = [
        -area.x,
        -area.y,
        area.x + area.width - size[0],
        area.y + area.height - size[1],
    ];
    past.map(|past| past.max(0.))
}

impl Builder<'_> {
    fn add(&mut self, parent: Option<usize>, spot: Spot, from: Node, to: Option<Node>) -> usize {
        let index = self.parts.len();
        if let Some(parent) = parent {
            let parent = &mut self.parts[parent];
            for node in [Some(&mut parent.from), parent.to.as_mut()] {
                node.into_iter()
                    .for_each(|node| node.children.push(name(index)));
            }
        }
        self.parts.push(Part {
            parent,
            spot,
            from,
            to,
        });
        index
    }

    /// The opacity that makes a layer of the first view as strong as it is there.
    fn strength(&self, layer: usize, around: Around) -> f32 {
        let items = self.from.items;
        let own = items[layer].node.opacity;
        let all = self.from.around(layer);
        let all: f32 = all.map(|index| items[index].node.opacity).product();
        if around.opacity <= 0. {
            return own;
        }
        let strength = (all / around.opacity).min(1.);
        // Rounding would make it a little see-through.
        if (strength - own).abs() < 1e-4 {
            own
        } else {
            strength
        }
    }

    /// Adds what is in a layer. An old one that goes stays behind what was in front of it.
    fn fill(&mut self, old: &[usize], new: &[usize], around: Around, clip: Option<&Clip>) {
        let places: HashMap<usize, usize> = new.iter().copied().zip(0..).collect();
        let place = |layer: usize| {
            let mate = self.from.mates[layer]?;
            let mut around = self.to.around(mate);
            around.find_map(|layer| places.get(&layer).copied())
        };
        let mut gone = vec![vec![]; new.len() + 1];
        let mut lowest = new.len();
        for layer in old.iter().rev() {
            let all = std::iter::once(*layer).chain(self.from.within(*layer));
            lowest = all.filter_map(place).fold(lowest, usize::min);
            if self.from.mates[*layer].is_none() {
                gone[lowest].push(Layer::Old(*layer));
            }
        }
        let mut order = vec![];
        for (at, gone) in gone.into_iter().enumerate() {
            order.extend(gone.into_iter().rev());
            order.extend(new.get(at).copied().map(Layer::New));
        }
        let mut cover: Option<(&Hole, usize)> = None;
        for layer in order {
            let mut around = around;
            if let Some(clip) = clip {
                let comes_in = |new| self.is_stray(new, clip.old);
                let hole = match layer {
                    Layer::New(index) if comes_in(index) => &clip.holes[1],
                    _ => &clip.holes[0],
                };
                let last = cover.filter(|(last, _)| *last == hole);
                around.part = match last {
                    Some((_, part)) => part,
                    None => self.cover(around.part, hole),
                };
                cover = Some((hole, around.part));
            }
            match layer {
                Layer::Old(index) => {
                    let fade = [self.strength(index, around), 0.];
                    self.still(self.from, index, around.part, Some(fade));
                }
                Layer::New(index) => match self.to.mates[index] {
                    Some(mate) => self.pair(mate, index, around),
                    None if self.holds[index] => self.arrive(index, around),
                    None => {
                        let fade = [0., self.to.items[index].node.opacity];
                        self.still(self.to, index, around.part, Some(fade));
                    }
                },
            }
        }
    }

    /// Adds a layer with everything in it that has no mate, at its place in the one around it.
    fn still(&mut self, side: &Side, index: usize, part: usize, fade: Option<[f32; 2]>) {
        let mut node = self.resting(side, index);
        let to = fade.map(|[from, to]| {
            node.opacity = from;
            Node {
                opacity: to,
                ..node.clone()
            }
        });
        let own = self.add(Some(part), Spot::Rests, node, to);
        for child in side.inside(index) {
            if side.mates[child].is_none() {
                self.still(side, child, own, None);
            }
        }
    }

    fn resting(&self, side: &Side, index: usize) -> Node {
        let item = &side.items[index];
        let mut node = mix::bare(item);
        let around = item.parent_index.map(|parent| side.items[parent].world);
        let place = between(around.unwrap_or_default(), item.world);
        settle(&mut node, place, [item.local.width, item.local.height]);
        node
    }

    /// Adds a new layer that has some in it that were there before, so only it itself fades in.
    fn arrive(&mut self, index: usize, around: Around) {
        let to = self.resting(self.to, index);
        let from = mix::ghost(&to);
        let world = geometry::placement(box_of(&to), &to);
        let around = Around {
            world: around.world.pre_concat(world),
            ..around
        };
        self.hold(None, index, Spot::Rests, [from, to], around);
    }

    /// Adds a layer that is in both views.
    fn pair(&mut self, old: usize, new: usize, mut around: Around) {
        let (first, last) = (&self.from.items[old], &self.to.items[new]);
        let poses = [Pose::of(first), Pose::of(last)];
        if let Some((area, corners)) = self.cut(old, new) {
            let all = geometry::union(geometry::union(area, first.reach), last.reach);
            let spot = Spot::Moves(Pose::upright(area), Pose::upright(all));
            let [from, to] = [corners, Radii::default()].map(window);
            around.part = self.add(Some(around.part), spot, from, Some(to));
        }
        let (mut from, mut to) = (mix::bare(first), mix::bare(last));
        from.opacity = self.strength(old, around);
        let inside = [self.from.inside(old), self.to.inside(new)];
        let is_full = inside.iter().any(|inside| !inside.is_empty());
        let within = Around {
            world: first.world,
            opacity: around.opacity * from.opacity,
            ..around
        };
        if mix::is_one(first, last) {
            let strokes = mix::level(&mut from, &mut to, self.images);
            let spot = Spot::Moves(poses[0], poses[1]);
            self.hold(Some(old), new, spot, [from, to], within);
            if let Some(strokes) = strokes {
                self.dissolve(around.part, poses, strokes);
            }
            return;
        }
        self.dissolve(around.part, poses, [from.clone(), to.clone()]);
        if is_full {
            let empty = |node: Node| Node {
                opacity: node.opacity,
                shape: node.shape,
                appearance: ink_model::Appearance {
                    blend: last.node.appearance.blend,
                    adjust: node.appearance.adjust,
                    fade: node.appearance.fade,
                    dissolve: node.appearance.dissolve,
                    ..Default::default()
                },
                ..mix::frame()
            };
            let spot = Spot::Moves(poses[0], poses[1]);
            self.hold(Some(old), new, spot, [empty(from), empty(to)], within);
        }
    }

    /// Adds both versions of a layer, the old one over the new one.
    fn dissolve(&mut self, part: usize, poses: [Pose; 2], [old, new]: [Node; 2]) {
        let clear = |node: &Node| Node {
            opacity: 0.,
            ..node.clone()
        };
        let [first, last] = poses;
        let spot = Spot::Moves(last.faded(first, &new), last);
        self.add(Some(part), spot, clear(&new), Some(new));
        let spot = Spot::Moves(first, first.faded(last, &old));
        let gone = clear(&old);
        self.add(Some(part), spot, old, Some(gone));
    }

    /// Adds a layer and what is in it. `around` is what is around it, but in the space of the
    /// layer itself. A clip that is not just its box gets parts of its own.
    fn hold(
        &mut self,
        old: Option<usize>,
        new: usize,
        spot: Spot,
        [mut from, mut to]: [Node; 2],
        around: Around,
    ) {
        let clip = self.clip(old, new, around.world);
        let is_own = clip.as_ref().is_some_and(|clip| {
            let [inner, outer] = &clip.holes;
            let corners = [from.shape.corners, to.shape.corners];
            inner == outer && inner.past == [[0.; 4]; 2] && inner.corners.map(|radii| Some(radii.0)) == corners
        });
        (from.clip, to.clip) = (is_own, is_own);
        let clip = clip.filter(|_| !is_own);
        // A layer that clips has its border over what is in it.
        let is_over = clip.is_some()
            && self.to.items[new].node.clip
            && old.is_none_or(|old| self.from.items[old].node.clip);
        let border = is_over.then(|| mix::border([&mut from, &mut to]));
        let part = self.add(Some(around.part), spot, from, Some(to));
        let old = old.map(|old| self.from.inside(old));
        let new = self.to.inside(new);
        let within = Around { part, ..around };
        self.fill(&old.unwrap_or_default(), &new, within, clip.as_ref());
        if let Some([from, to]) = border.flatten() {
            let spot = Spot::Covers([0.; 4], [0.; 4]);
            self.add(Some(part), spot, from, Some(to));
        }
    }

    /// Adds what cuts off layers in another one.
    fn cover(&mut self, part: usize, hole: &Hole) -> usize {
        let [from, to] = hole.corners.map(window);
        let spot = Spot::Covers(hole.past[0], hole.past[1]);
        self.add(Some(part), spot, from, Some(to))
    }

    /// Whether a layer of the second view, or one in it, was not in `old` before.
    fn is_stray(&self, new: usize, old: Option<usize>) -> bool {
        let all = std::iter::once(new).chain(self.to.within(new));
        let mut mates = all.filter_map(|index| self.to.mates[index]);
        mates.any(|mate| old.is_none_or(|old| !self.from.is_in(mate, old)))
    }

    /// How a layer clips, so that it only cuts off at the start and at the end what the views do.
    /// `None` when it clips in neither. `world` is where the layer is at the start.
    fn clip(&self, old: Option<usize>, new: usize, world: Transform) -> Option<Clip> {
        let last = &self.to.items[new];
        let first = old.map(|old| &self.from.items[old]);
        let clips = [first.unwrap_or(last), last].map(|item| item.node.clip);
        if clips == [false; 2] {
            return None;
        }
        let size = |item: &Item| [item.local.width, item.local.height];
        let start = first.unwrap_or(last);
        let ends = [(start, world), (last, last.world)];
        let inner = [0, 1].map(|end| {
            let (item, world) = ends[end];
            if clips[end] {
                [0.; 4]
            } else {
                margins(world, size(item), item.reach)
            }
        });
        let mates = self.to.within(new).filter_map(|index| self.to.mates[index]);
        let strays = mates.filter(|mate| old.is_none_or(|old| !self.from.is_in(*mate, old)));
        let strays = strays.map(|mate| self.from.items[mate].reach);
        let strays = strays.reduce(geometry::union);
        let strays = strays.map_or([0.; 4], |area| margins(world, size(start), area));
        let outer = std::array::from_fn(|side| inner[0][side].max(strays[side]));
        let holes = [inner, [outer, inner[1]]].map(|past| Hole {
            past,
            corners: [0, 1].map(|end| {
                let is_box = clips[end] && past[end] == [0.; 4];
                let [width, height] = size(ends[end].0);
                let corners = is_box.then(|| Radii::of(&ends[end].0.node, width, height));
                corners.unwrap_or_default()
            }),
        });
        Some(Clip { old, holes })
    }

    /// The area that a layer shows in at the start and its corners, when something cuts it off
    /// there that is not around it in the second view.
    fn cut(&self, old: usize, new: usize) -> Option<(Rect, Radii)> {
        let around = self.from.around(old).skip(1);
        let lost = around.filter(|index| {
            let mate = self.from.mates[*index];
            self.from.items[*index].node.clip
                && self.from.is_layer(*index)
                && !mate.is_some_and(|mate| self.to.is_in(new, mate))
        });
        let lost: Vec<&Item> = lost.map(|index| &self.from.items[index]).collect();
        let areas = lost.iter().map(|item| item.bounds);
        let area = areas.reduce(|area, clip| {
            geometry::intersect(area, clip).unwrap_or(Rect {
                width: 0.,
                height: 0.,
                ..area
            })
        })?;
        let whole = lost.iter().find(|item| {
            let is_turned = item.angle().abs() > 1e-3 || geometry::is_mirrored(item.world);
            !is_turned && geometry::covers(area, item.bounds)
        });
        let corners = whole.map(|item| {
            let (width, height) = (item.local.width, item.local.height);
            Radii::of(&item.node, width, height)
        });
        let corners = corners.unwrap_or_default();
        // A square this far inside clears the rounded corners.
        let inset = corners.max() * (1. - std::f32::consts::FRAC_1_SQRT_2);
        let clear = geometry::grow(area, -inset);
        (!geometry::covers(clear, self.from.items[old].reach)).then_some((area, corners))
    }
}
