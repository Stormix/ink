//! The tree of layers that is drawn between two views. Everything in it has a size and a place
//! already, so nothing flows again.

use super::{
    mix::{self, number, numbers},
    pairs::Side,
};
use crate::{Images, Item, geometry};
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
    let mut worlds: Vec<(Transform, [f32; 2])> = Vec::with_capacity(parts.len());
    let mut nodes = BTreeMap::new();
    for (index, part) in parts.iter().enumerate() {
        let mut node = match &part.to {
            Some(to) => mix::node(&part.from, to, at),
            None => part.from.clone(),
        };
        let around = part.parent.map(|parent| worlds[parent]);
        let (around, room) = around.unwrap_or_default();
        match part.spot {
            Spot::Rests => {}
            Spot::Moves(from, to) => {
                let pose = from.toward(to, at);
                settle(&mut node, between(around, pose.world()), pose.size);
            }
            Spot::Covers(from, to) => {
                let [left, top, right, bottom] = numbers(from, to, at);
                (node.x, node.y) = (-left, -top);
                node.width = room[0] + left + right;
                node.height = room[1] + top + bottom;
            }
        }
        let world = around.pre_concat(geometry::placement(box_of(&node), &node));
        worlds.push((world, [node.width, node.height]));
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
    builder.fill(&from.tops(), &to.tops(), around);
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
    fn fill(&mut self, old: &[usize], new: &[usize], around: Around) {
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
        for layer in order {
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
        let clip = self.clip(None, index, around.world);
        let part = self.hold(around.part, Spot::Rests, from, to, clip);
        let inside = self.to.inside(index);
        self.fill(&[], &inside, Around { part, ..around });
    }

    /// Adds a layer that is in both views.
    fn pair(&mut self, old: usize, new: usize, mut around: Around) {
        let (first, last) = (&self.from.items[old], &self.to.items[new]);
        let poses = [Pose::of(first), Pose::of(last)];
        if let Some(area) = self.cut(old, new) {
            let all = geometry::union(geometry::union(area, first.reach), last.reach);
            let spot = Spot::Moves(Pose::upright(area), Pose::upright(all));
            let node = Node {
                clip: true,
                ..mix::frame()
            };
            around.part = self.add(Some(around.part), spot, node, None);
        }
        let (mut from, mut to) = (mix::bare(first), mix::bare(last));
        from.opacity = self.strength(old, around);
        let inside = [self.from.inside(old), self.to.inside(new)];
        let is_full = inside.iter().any(|inside| !inside.is_empty());
        let clip = self.clip(Some(old), new, first.world);
        let within = Around {
            world: first.world,
            opacity: around.opacity * from.opacity,
            ..around
        };
        if mix::is_one(first, last) {
            let strokes = mix::level(&mut from, &mut to, self.images);
            let spot = Spot::Moves(poses[0], poses[1]);
            let part = self.hold(around.part, spot, from, to, clip);
            self.fill(&inside[0], &inside[1], Around { part, ..within });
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
                    ..Default::default()
                },
                ..mix::frame()
            };
            let spot = Spot::Moves(poses[0], poses[1]);
            let part = self.hold(around.part, spot, empty(from), empty(to), clip);
            self.fill(&inside[0], &inside[1], Around { part, ..within });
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

    /// Adds a layer that others go in, and gives the part they go in. A clip that has to reach
    /// further than the layer gets a part of its own.
    fn hold(
        &mut self,
        parent: usize,
        spot: Spot,
        mut from: Node,
        mut to: Node,
        clip: Option<[[f32; 4]; 2]>,
    ) -> usize {
        let is_loose = |past: &[f32; 4]| past.iter().any(|past| *past > 0.);
        let loose = clip.filter(|clip| clip.iter().any(is_loose));
        let is_own = clip.is_some() && loose.is_none();
        (from.clip, to.clip) = (is_own, is_own);
        let corners = [from.shape.corners, to.shape.corners];
        let part = self.add(Some(parent), spot, from, Some(to));
        let Some(loose) = loose else {
            return part;
        };
        let [first, last] = [0, 1].map(|end| {
            let mut node = Node {
                clip: true,
                ..mix::frame()
            };
            let corners = corners[end].filter(|_| !is_loose(&loose[end]));
            node.shape.corners = Some(corners.unwrap_or_default());
            node
        });
        let spot = Spot::Covers(loose[0], loose[1]);
        self.add(Some(part), spot, first, Some(last))
    }

    /// How far past a layer its clip reaches at the start and at the end, so that it only cuts
    /// off there what the views do. `None` when it clips in neither. `world` is where the layer
    /// is at the start.
    fn clip(&self, old: Option<usize>, new: usize, world: Transform) -> Option<[[f32; 4]; 2]> {
        let first = old.map(|old| &self.from.items[old]);
        let last = &self.to.items[new];
        let clips = first.is_some_and(|item| item.node.clip);
        if !clips && !last.node.clip {
            return None;
        }
        let mates = self.to.within(new).filter_map(|index| self.to.mates[index]);
        let strays = mates.filter(|mate| old.is_none_or(|old| !self.from.is_in(*mate, old)));
        let strays = strays.map(|mate| self.from.items[mate].reach);
        let own = first.filter(|_| !clips).map(|item| item.reach);
        let shown = strays.chain(own).reduce(geometry::union);
        let size = |item: &Item| [item.local.width, item.local.height];
        let start = shown.map(|area| margins(world, size(first.unwrap_or(last)), area));
        let end = if last.node.clip {
            [0.; 4]
        } else {
            margins(last.world, size(last), last.reach)
        };
        Some([start.unwrap_or_default(), end])
    }

    /// The area that a layer shows in at the start, when something cuts it off there that is not
    /// around it in the second view.
    fn cut(&self, old: usize, new: usize) -> Option<Rect> {
        let around = self.from.around(old).skip(1);
        let lost = around.filter(|index| {
            let mate = self.from.mates[*index];
            self.from.items[*index].node.clip
                && self.from.is_layer(*index)
                && !mate.is_some_and(|mate| self.to.is_in(new, mate))
        });
        let areas = lost.map(|index| self.from.items[index].bounds);
        let area = areas.reduce(|area, clip| {
            geometry::intersect(area, clip).unwrap_or(Rect {
                width: 0.,
                height: 0.,
                ..area
            })
        })?;
        (!geometry::covers(area, self.from.items[old].reach)).then_some(area)
    }
}
