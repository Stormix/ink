//! Boolean groups, whose outline follows the layers in them.

use std::collections::BTreeMap;

use ink_model::{
    BooleanOp, EffectKind, Fill, Kind, Layout, Node, PathData, Rect, ShapeStyle, Sizing, Source,
};
use kurbo::Affine;

use crate::boolean::try_combine;
use crate::convert::{from_bez, to_bez};
use crate::geometry::{placed, refit, transform};
use crate::shape::sized;

type Nodes = BTreeMap<String, Node>;

/// One layer of a boolean group.
#[derive(Clone, Debug, PartialEq)]
pub struct Operand {
    /// In the layer's own space.
    pub path: PathData,
    pub even_odd: bool,
    /// Maps the layer's own space into the group's, in the order of an SVG matrix.
    pub place: [f64; 6],
}

/// The outline of a boolean group in its own space, which is empty when nothing is left. Fill it
/// with the non-zero rule.
///
/// Subtract removes every later layer from the first. Open contours count as closed, and strokes
/// do not contribute area.
pub fn combine(operands: Vec<Operand>, operation: BooleanOp) -> Result<PathData, String> {
    let shapes = operands
        .into_iter()
        .map(|mut operand| {
            transform(&mut operand.path, Affine::new(operand.place));
            for contour in &mut operand.path.contours {
                contour.closed = true;
            }
            (to_bez(&operand.path), operand.even_odd)
        })
        .collect();
    Ok(
        try_combine(shapes, operation)?.map_or_else(PathData::default, |(path, origin)| {
            from_bez(&(Affine::translate(origin) * path))
        }),
    )
}

/// The path that looks like a boolean group, with the group's identity and appearance.
///
/// `nodes` supplies the geometry, with variables resolved. The path gets a box of its own unless
/// something about the group refers to the old one or `keep_box` is set.
pub fn flatten(nodes: &Nodes, group: &Node, keep_box: bool) -> Result<Node, String> {
    let shown = nodes.get(&group.id).unwrap_or(group);
    let operation = shown
        .boolean()
        .ok_or_else(|| format!("“{}” is not a boolean group", group.name))?;
    let [width, height] = size(nodes, shown, [None; 2]);
    let path = contents(nodes, shown, [width, height], operation)?;
    if path.contours.is_empty() {
        return Err("The operation leaves an empty shape".into());
    }
    let mut node = Node {
        kind: Kind::Path,
        children: Vec::new(),
        path,
        x: shown.x,
        y: shown.y,
        width,
        height,
        width_mode: Sizing::Fixed,
        height_mode: Sizing::Fixed,
        even_odd: false,
        view_box: Some(Rect {
            x: 0.,
            y: 0.,
            width,
            height,
        }),
        radius: 0.,
        clip: false,
        layout: Layout::default(),
        shape: ShapeStyle::default(),
        ..group.clone()
    };
    node.appearance.stroke.align = Some(group.stroke_align());
    let has_box = width > 0. && height > 0.;
    if !(has_box && (keep_box || uses_box(group))) {
        node.view_box = None;
        refit(&mut node);
    }
    Ok(node)
}

/// The upright box around a layer in its parent, after its own rotation.
pub fn placed_box(nodes: &Nodes, id: &str) -> Option<Rect> {
    let node = nodes.get(id)?;
    let [width, height] = size(nodes, node, [None; 2]).map(f64::from);
    let bounds =
        placed(node, width, height).transform_rect_bbox(kurbo::Rect::new(0., 0., width, height));
    Some(Rect {
        x: bounds.x0 as f32,
        y: bounds.y0 as f32,
        width: bounds.width() as f32,
        height: bounds.height() as f32,
    })
}

/// Whether the look or behavior of a layer depends on its box as well as its outline.
fn uses_box(node: &Node) -> bool {
    let appearance = &node.appearance;
    let mut paints = appearance.fills.iter().chain(&appearance.stroke.paints);
    let design = &node.design;
    !matches!(node.fill, None | Some(Fill::Solid { .. }))
        || appearance.soft_edge.is_some()
        || paints.any(|paint| {
            paint.pattern.is_some() || !matches!(paint.source, Source::Solid { .. })
        })
        || appearance
            .effects
            .iter()
            .any(|effect| matches!(effect.kind, EffectKind::Glass(_) | EffectKind::Shader(_)))
        || appearance.fade.is_some()
        || appearance.dissolve.is_some()
        || appearance.is_textured()
        || !design.motion.is_empty()
        || !design.prototype.is_empty()
        || ["x", "y", "width", "height"]
            .iter()
            .any(|field| design.bindings.contains_key(*field))
}

fn contents(
    nodes: &Nodes,
    group: &Node,
    room: [f32; 2],
    operation: BooleanOp,
) -> Result<PathData, String> {
    let mut operands = Vec::with_capacity(group.children.len());
    for child in group.children.iter().filter_map(|id| nodes.get(id)) {
        if !child.visible {
            continue;
        }
        let [width, height] = size(nodes, child, room.map(Some));
        let path = match child.boolean() {
            Some(operation) => contents(nodes, child, [width, height], operation)?,
            None => match sized(child, width, height) {
                Some(path) => path,
                None => continue,
            },
        };
        operands.push(Operand {
            path,
            even_odd: child.kind == Kind::Path && child.even_odd,
            place: placed(child, width.into(), height.into()).as_coeffs(),
        });
    }
    combine(operands, operation)
}

/// The size of a layer in a parent without a row, column or grid.
fn size(nodes: &Nodes, node: &Node, room: [Option<f32>; 2]) -> [f32; 2] {
    let own = [node.width, node.height];
    let at = [node.x, node.y];
    let modes = [node.width_mode, node.height_mode];
    let fallback = [node.flow.width_fallback, node.flow.height_fallback];
    [0, 1].map(|axis| {
        let size = match modes[axis] {
            Sizing::Fill => match room[axis] {
                Some(room) => (room - at[axis]).max(0.),
                None => fallback[axis].unwrap_or(own[axis]),
            },
            Sizing::Fit if matches!(node.kind, Kind::Frame | Kind::Group) => {
                let children = node.children.iter().filter_map(|id| nodes.get(id));
                children
                    .filter(|child| child.visible)
                    .map(|child| [child.x, child.y][axis] + size(nodes, child, [None; 2])[axis])
                    .reduce(f32::max)
                    .map_or_else(|| fallback[axis].unwrap_or(0.), |far| far.max(0.))
            }
            Sizing::Fixed | Sizing::Fit => own[axis],
        };
        node.flow.limit(axis, size)
    })
}
