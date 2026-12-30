use crate::text::Fonts;
use ink_model::{Align, Direction, Document, Kind, Node, Rect, Sizing};
use std::collections::HashMap;
use taffy::{
    AlignContent, AlignItems, AlignSelf, AvailableSpace, FlexDirection, FlexWrap, LengthPercentage,
    LengthPercentageAuto, NodeId, Size, Style, TaffyTree,
    prelude::{TaffyMaxContent, auto, length, zero},
};

mod grid;

pub type Boxes<'a> = HashMap<&'a str, Rect>;

/// Computes every node's box relative to its parent. Rotation and flips do not affect layout.
pub fn solve<'a>(document: &'a Document, fonts: &'a Fonts) -> (Boxes<'a>, Boxes<'a>) {
    let mut solver = Solver {
        document,
        fonts,
        boxes: HashMap::new(),
        cells: HashMap::new(),
        extents: HashMap::new(),
        grids: HashMap::new(),
    };
    for id in &document.roots {
        let Some(node) = document.nodes.get(id) else {
            continue;
        };
        let size = solver.size(node, [None, None]);
        solver.put(node, size);
        solver.place(node, size);
    }
    (solver.boxes, solver.cells)
}

pub fn container(node: &Node) -> bool {
    matches!(node.kind, Kind::Frame | Kind::Group | Kind::Instance)
}

/// Whether a node is a row or column.
fn flows(node: &Node) -> bool {
    container(node) && matches!(node.layout.direction, Direction::Row | Direction::Column)
}

fn grids(node: &Node) -> bool {
    container(node) && node.layout.direction == Direction::Grid
}

/// Whether a node decides where its children go.
fn arranges(node: &Node) -> bool {
    flows(node) || grids(node)
}

/// Whether a size is one that the node's limits gave it. Such a fitted node has a set size, which
/// its children can fill and wrap in.
fn held(node: &Node, axis: usize, size: f32) -> bool {
    let [min, max] = node.flow.limits(axis);
    min.is_some_and(|min| size <= min + 0.001) || max.is_some_and(|max| size >= max - 0.001)
}

/// Whether an axis has a size of its own instead of one that comes from the content.
fn is_set(node: &Node, axis: usize, size: f32) -> bool {
    modes(node)[axis] != Sizing::Fit || held(node, axis, size)
}

fn main_axis(node: &Node) -> usize {
    usize::from(node.layout.direction == Direction::Column)
}

/// Whether the row, column or grid around a node leaves its position alone.
fn floats(node: &Node) -> bool {
    node.flow.absolute
}

/// Nothing inside gives this node a size.
fn is_empty(document: &Document, node: &Node) -> bool {
    match node.kind {
        Kind::Text => node.text.is_empty(),
        _ if container(node) => !node
            .children
            .iter()
            .filter_map(|id| document.nodes.get(id))
            .any(|child| child.visible && !(arranges(node) && floats(child))),
        _ => false,
    }
}

fn fallback(node: &Node) -> [Option<f32>; 2] {
    [node.flow.width_fallback, node.flow.height_fallback]
}

/// Size of a text layer whose lines fit in `width`, or in its largest width without one.
fn text_size(fonts: &Fonts, node: &Node, width: Option<f32>) -> [f32; 2] {
    let mut block = fonts.shape(node, width, None);
    let limit = node.flow.limit(0, block.width);
    if width.is_none() && limit < block.width {
        block = fonts.shape(node, Some(limit), None);
    }
    [block.width, block.height]
}

enum Content<'a> {
    Text(&'a Node),
    Grid(&'a Node),
    Fixed(Size<f32>),
}

struct Solver<'a> {
    document: &'a Document,
    fonts: &'a Fonts,
    boxes: Boxes<'a>,
    cells: Boxes<'a>,
    /// Content size of free containers, which does not depend on the space around them.
    extents: HashMap<&'a str, [f32; 2]>,
    /// Sizes of grids by the space they were given, since nested ones are measured repeatedly.
    grids: HashMap<(&'a str, [Option<u32>; 2]), [f32; 2]>,
}

struct Flow<'a> {
    tree: TaffyTree<Content<'a>>,
    members: Vec<(NodeId, &'a Node)>,
    /// Sizes found for fitted rows and columns, so that what stretches across them can fill.
    settled: HashMap<&'a str, [Option<f32>; 2]>,
}

impl<'a> Solver<'a> {
    fn children(&self, node: &'a Node) -> impl Iterator<Item = &'a Node> + use<'a> {
        let document = self.document;
        node.children
            .iter()
            .filter_map(move |id| document.nodes.get(id))
    }

    fn put(&mut self, node: &'a Node, [width, height]: [f32; 2]) {
        self.boxes.insert(
            &node.id,
            Rect {
                x: node.x,
                y: node.y,
                width,
                height,
            },
        );
    }

    /// Size of a node that no row or column controls. Fill reaches the parent's far edge when
    /// the parent's size is known, and otherwise uses the node's fallback or own size.
    fn size(&mut self, node: &'a Node, parent: [Option<f32>; 2]) -> [f32; 2] {
        let start = [node.x, node.y];
        self.size_in(
            node,
            [0, 1].map(|axis| parent[axis].map(|space| (space - start[axis]).max(0.))),
        )
    }

    /// Size of a node that can fill `room`.
    fn size_in(&mut self, node: &'a Node, room: [Option<f32>; 2]) -> [f32; 2] {
        let empty = is_empty(self.document, node);
        let fallback = fallback(node);
        let own = [node.width, node.height];
        let [width, height] = [0, 1].map(|axis| {
            let size = match modes(node)[axis] {
                Sizing::Fixed => Some(own[axis]),
                Sizing::Fill => room[axis].or(fallback[axis]).or(Some(own[axis])),
                Sizing::Fit => fallback[axis].filter(|_| empty),
            };
            size.map(|size| node.flow.limit(axis, size))
        });
        if let (Some(width), Some(height)) = (width, height) {
            return [width, height];
        }
        let content = match node.kind {
            Kind::Text => text_size(self.fonts, node, width),
            _ if grids(node) => self.grid_size(node, [width, height]),
            _ if flows(node) => {
                let size = [width, height];
                self.flow(node, size, size.map(|side| side.is_some()), false)
            }
            _ if container(node) => self.extent(node),
            _ => [node.width, node.height],
        };
        [
            width.unwrap_or_else(|| node.flow.limit(0, content[0])),
            height.unwrap_or_else(|| node.flow.limit(1, content[1])),
        ]
    }

    fn extent(&mut self, node: &'a Node) -> [f32; 2] {
        if let Some(extent) = self.extents.get(node.id.as_str()) {
            return *extent;
        }
        let mut extent = [0_f32; 2];
        for child in self.children(node).filter(|child| child.visible) {
            let size = self.size(child, [None, None]);
            extent = [
                extent[0].max(child.x + size[0]),
                extent[1].max(child.y + size[1]),
            ];
        }
        self.extents.insert(&node.id, extent);
        extent
    }

    fn place(&mut self, node: &'a Node, size: [f32; 2]) {
        if grids(node) {
            self.place_grid(node, size);
            return;
        }
        if flows(node) {
            // The length of a fitted row comes from its children, so it leaves them nothing to
            // fill. When it wraps, the same goes for the height its lines add up to.
            let main = main_axis(node);
            let definite = [0, 1]
                .map(|axis| is_set(node, axis, size[axis]) || axis != main && !node.layout.wrap);
            self.flow(node, size.map(Some), definite, true);
            return;
        }
        for child in self.children(node) {
            let size = self.size(child, size.map(Some));
            self.put(child, size);
            self.place(child, size);
        }
    }

    /// Lays out a row or column together with the rows and columns directly nested in it.
    /// `definite` tells which axes have space that filling children can share.
    fn flow(
        &mut self,
        node: &'a Node,
        mut size: [Option<f32>; 2],
        mut definite: [bool; 2],
        commit: bool,
    ) -> [f32; 2] {
        let (mut flow, mut measured) = self.arrange(node, size, definite, HashMap::new());
        // Heights can depend on widths through wrapped text, but not the other way around.
        for axis in 0..2 {
            let mut settled = std::mem::take(&mut flow.settled);
            let mut again = false;
            if size[axis].is_none() && held(node, axis, measured[axis]) {
                size[axis] = Some(node.flow.limit(axis, measured[axis]));
                definite[axis] = true;
                again = true;
            } else if !definite[axis] && self.stretches(node, axis) {
                size[axis] = Some(measured[axis]);
                definite[axis] = true;
                again = true;
            }
            for (id, member) in &flow.members {
                let found = flow
                    .tree
                    .layout(*id)
                    .expect("members come from this tree")
                    .size;
                let found = [found.width, found.height][axis];
                let limited = flows(member)
                    && modes(member)[axis] == Sizing::Fit
                    && held(member, axis, found);
                if limited || self.stretches(member, axis) {
                    settled.entry(&member.id).or_default()[axis] =
                        Some(member.flow.limit(axis, found));
                    again = true;
                }
            }
            if again {
                (flow, measured) = self.arrange(node, size, definite, settled);
            }
        }
        if commit {
            self.place_floating(node, measured);
            for (id, member) in &flow.members {
                let layout = flow.tree.layout(*id).expect("members come from this tree");
                self.boxes.insert(
                    &member.id,
                    Rect {
                        x: layout.location.x,
                        y: layout.location.y,
                        width: layout.size.width,
                        height: layout.size.height,
                    },
                );
                let size = [layout.size.width, layout.size.height];
                if flows(member) {
                    self.place_floating(member, size);
                } else {
                    self.place(member, size);
                }
            }
            self.park_hidden(node);
            for (_, member) in flow.members.iter().filter(|(_, member)| flows(member)) {
                self.park_hidden(member);
            }
        }
        measured
    }

    /// Whether a row or column fits its content across, while a layout inside fills that space.
    /// Layers in a row or column that wraps fill their line instead.
    fn stretches(&self, node: &'a Node, axis: usize) -> bool {
        flows(node)
            && !node.layout.wrap
            && axis != main_axis(node)
            && modes(node)[axis] == Sizing::Fit
            && self.children(node).any(|child| {
                child.visible
                    && !floats(child)
                    && arranges(child)
                    && modes(child)[axis] == Sizing::Fill
            })
    }

    fn arrange(
        &mut self,
        node: &'a Node,
        size: [Option<f32>; 2],
        definite: [bool; 2],
        settled: HashMap<&'a str, [Option<f32>; 2]>,
    ) -> (Flow<'a>, [f32; 2]) {
        let mut flow = Flow {
            tree: TaffyTree::new(),
            members: Vec::new(),
            settled,
        };
        flow.tree.disable_rounding();
        let mut style = lines(node, size, Style::DEFAULT);
        style.size = Size {
            width: size[0].map_or(auto(), length),
            height: size[1].map_or(auto(), length),
        };
        let root = self.branch(&mut flow, node, style, definite);
        flow.tree
            .compute_layout_with_measure(root, Size::MAX_CONTENT, |inputs, _, content, style| {
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.,
                    |known, space| self.measure(known, space, content),
                )
            })
            .expect("every id comes from this tree");
        let measured = flow.tree.layout(root).expect("root was just added").size;
        (flow, [measured.width, measured.height])
    }

    /// Layers that opted out of a row or column sit at their own position in its box.
    fn place_floating(&mut self, node: &'a Node, size: [f32; 2]) {
        for child in self.children(node).filter(|child| floats(child)) {
            let size = self.size(child, size.map(Some));
            self.put(child, size);
            self.place(child, size);
        }
    }

    /// Hidden layers leave the flow but keep a box so they can still be inspected.
    fn park_hidden(&mut self, node: &'a Node) {
        let hidden = |child: &&Node| !child.visible && !floats(child);
        for child in self.children(node).filter(hidden) {
            let size = self.size(child, [None, None]);
            let [top, _, _, left] = node.layout.padding;
            let [width, height] = size;
            self.boxes.insert(
                &child.id,
                Rect {
                    x: left,
                    y: top,
                    width,
                    height,
                },
            );
            self.place(child, size);
        }
    }

    fn branch(
        &mut self,
        flow: &mut Flow<'a>,
        node: &'a Node,
        style: Style,
        definite: [bool; 2],
    ) -> NodeId {
        let shown: Vec<_> = self
            .children(node)
            .filter(|child| child.visible && !floats(child))
            .collect();
        let main = main_axis(node);
        let fills_across = |child: &&Node| modes(child)[1 - main] == Sizing::Fill;
        // Lines share what is left across, so that layers can fill it.
        let mut style = style;
        if node.layout.wrap && shown.iter().any(fills_across) {
            style.align_content = AlignContent::STRETCH;
        }
        // With nothing else to size a fitted cross axis, filling children keep their own size.
        // They always do in lines, because each line is as tall as what is in it.
        let only_fill = node.layout.wrap || shown.iter().all(fills_across);
        let mut ids = Vec::with_capacity(shown.len());
        for child in shown {
            let own = [child.width, child.height];
            let mut style = Style::DEFAULT;
            style.flex_shrink = 0.;
            if node.flow.include_stroke {
                let [_, outside] = child.stroke_extents();
                style.margin = edges(outside).map(LengthPercentageAuto::from);
            }
            let fallback = fallback(child);
            // Size when there is nothing to fill. Only layouts need their own one set, because they
            // would report the size of their content.
            let kept = [0, 1].map(|axis| {
                let size = fallback[axis].or(arranges(child).then_some(own[axis]));
                size.map(|size| child.flow.limit(axis, size))
            });
            let empty = is_empty(self.document, child);
            let settled = flow.settled.get(child.id.as_str()).copied();
            let settled = settled.unwrap_or_default();
            let mut sides = [None; 2];
            let mut inner = [false; 2];
            let mut least = [None; 2];
            // Size reported for an axis the flow leaves open.
            let mut natural = own;
            for axis in 0..2 {
                match modes(child)[axis] {
                    Sizing::Fixed => {
                        sides[axis] = Some(child.flow.limit(axis, own[axis]));
                        inner[axis] = true;
                    }
                    Sizing::Fit => {
                        if let Some(size) = settled[axis].or(fallback[axis].filter(|_| empty)) {
                            sides[axis] = Some(child.flow.limit(axis, size));
                            inner[axis] = true;
                        }
                    }
                    Sizing::Fill if axis == main && definite[axis] => {
                        style.flex_grow = 1.;
                        style.flex_shrink = 1.;
                        style.flex_basis = zero();
                        least[axis] = Some(0.);
                        inner[axis] = true;
                    }
                    Sizing::Fill if axis != main => {
                        style.align_self = Some(AlignSelf::STRETCH);
                        inner[axis] = definite[axis];
                        if definite[axis] || !only_fill {
                            natural[axis] = 0.;
                        } else if let Some(size) = kept[axis] {
                            natural[axis] = size;
                            least[axis] = Some(size);
                        }
                    }
                    Sizing::Fill => {
                        if let Some(size) = kept[axis] {
                            sides[axis] = Some(size);
                            inner[axis] = true;
                        }
                    }
                }
            }
            if flows(child) {
                style = lines(child, sides, style);
            }
            style.size = Size {
                width: sides[0].map_or(auto(), length),
                height: sides[1].map_or(auto(), length),
            };
            let limits = [0, 1].map(|axis| {
                let [min, max] = child.flow.limits(axis);
                [
                    least[axis].map_or(min, |least| Some(min.map_or(least, |min| min.max(least)))),
                    max,
                ]
            });
            style.min_size = Size {
                width: limits[0][0].map_or(auto(), length),
                height: limits[1][0].map_or(auto(), length),
            };
            style.max_size = Size {
                width: limits[0][1].map_or(auto(), length),
                height: limits[1][1].map_or(auto(), length),
            };
            let id = if flows(child) {
                self.branch(flow, child, style, inner)
            } else {
                let content = if child.kind == Kind::Text {
                    Content::Text(child)
                } else if grids(child) {
                    Content::Grid(child)
                } else {
                    if container(child) && sides.contains(&None) {
                        let extent = self.extent(child);
                        for axis in 0..2 {
                            if modes(child)[axis] == Sizing::Fit {
                                natural[axis] = extent[axis];
                            }
                        }
                    }
                    Content::Fixed(Size {
                        width: natural[0],
                        height: natural[1],
                    })
                };
                flow.tree
                    .new_leaf_with_context(style, content)
                    .expect("a new leaf always fits")
            };
            flow.members.push((id, child));
            ids.push(id);
        }
        flow.tree
            .new_with_children(style, &ids)
            .expect("children come from this tree")
    }

    fn measure(
        &mut self,
        known: Size<Option<f32>>,
        space: Size<AvailableSpace>,
        content: Option<&mut Content<'a>>,
    ) -> Size<f32> {
        let natural = match content {
            None => Size::ZERO,
            Some(Content::Fixed(size)) => *size,
            Some(Content::Grid(node)) => {
                let [width, height] = self.grid_size(node, [known.width, known.height]);
                Size { width, height }
            }
            Some(Content::Text(node)) => {
                let wrap = known.width.or(match (node.width_mode, space.width) {
                    (Sizing::Fit, _) | (_, AvailableSpace::MaxContent) => None,
                    (_, AvailableSpace::Definite(width)) => Some(width),
                    (_, AvailableSpace::MinContent) => Some(0.),
                });
                let [width, height] = text_size(self.fonts, node, wrap);
                Size { width, height }
            }
        };
        Size {
            width: known.width.unwrap_or(natural.width),
            height: known.height.unwrap_or(natural.height),
        }
    }
}

fn modes(node: &Node) -> [Sizing; 2] {
    [node.width_mode, node.height_mode]
}

fn edges([top, right, bottom, left]: [f32; 4]) -> taffy::Rect<LengthPercentage> {
    taffy::Rect {
        left,
        right,
        top,
        bottom,
    }
    .map(length)
}

impl crate::Item {
    /// Includes the inside of strokes and respects the resolved size of the frame.
    pub fn layout_padding(&self) -> [f32; 4] {
        padding(&self.node, [Some(self.local.width), Some(self.local.height)])
    }
}

/// Space between a layout's edges and its children: top, right, bottom and left.
fn padding(node: &Node, size: [Option<f32>; 2]) -> [f32; 4] {
    let mut padding = node.layout.padding;
    if node.flow.include_stroke {
        let [inside, _] = node.stroke_extents();
        for (side, stroke) in padding.iter_mut().zip(inside) {
            *side += stroke;
        }
    }
    // Taffy grows a box to hold its padding, but a set size wins in Ink.
    for (size, [start, end]) in size.into_iter().zip([[3, 1], [0, 2]]) {
        if let Some(size) = size {
            padding[start] = padding[start].min(size);
            padding[end] = padding[end].min(size - padding[start]);
        }
    }
    padding
}

/// Adds how a row or column places its children to a style.
fn lines(node: &Node, size: [Option<f32>; 2], style: Style) -> Style {
    let layout = &node.layout;
    let main = main_axis(node);
    // A fitted row has room for everything on one line.
    let fits = modes(node)[main] == Sizing::Fit;
    let wraps = layout.wrap && (!fits || size[main].is_some_and(|size| held(node, main, size)));
    let mut gaps = [layout.gap; 2];
    if wraps {
        gaps[1 - main] = layout.line_gap();
    }
    let spread = match layout.align {
        Align::Start => AlignContent::START,
        Align::Center => AlignContent::CENTER,
        Align::End => AlignContent::END,
        Align::SpaceBetween => AlignContent::SPACE_BETWEEN,
        Align::SpaceAround => AlignContent::SPACE_AROUND,
    };
    Style {
        flex_direction: match layout.direction {
            Direction::Column => FlexDirection::Column,
            Direction::Row | Direction::Free | Direction::Grid => FlexDirection::Row,
        },
        flex_wrap: if wraps {
            FlexWrap::Wrap
        } else {
            FlexWrap::NoWrap
        },
        align_content: if wraps { spread } else { style.align_content },
        gap: Size {
            width: length(gaps[0]),
            height: length(gaps[1]),
        },
        padding: edges(padding(node, size)),
        justify_content: match layout.justify {
            Align::Start => AlignContent::START,
            Align::Center => AlignContent::CENTER,
            Align::End => AlignContent::END,
            Align::SpaceBetween => AlignContent::SPACE_BETWEEN,
            Align::SpaceAround => AlignContent::SPACE_AROUND,
        },
        // Spacing goes between lines and has no meaning for the layers in one.
        align_items: match layout.align {
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Start | Align::SpaceBetween | Align::SpaceAround => AlignItems::START,
        },
        ..style
    }
}
