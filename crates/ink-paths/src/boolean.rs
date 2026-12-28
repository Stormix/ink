use std::panic::{AssertUnwindSafe, catch_unwind};

use ink_model::{BooleanOp, Kind, Layout, Node, ShapeStyle, Sizing, StrokeAlign};
use kurbo::{BezPath, Shape};
use linesweeper::{BinaryOp, FillRule, binary_op_with_eps};

use crate::cleanup::clean;
use crate::convert::{from_bez, to_bez};
use crate::geometry::{placement, refit, transform};
use crate::shape::outline;

/// Clipping treats points this close as equal. Paths are stored as `f32`, so edges that should
/// coincide differ by rounding that grows with their distance from the origin.
fn clip_tolerance(area: kurbo::Rect) -> f64 {
    let size = area.width().max(area.height());
    let reach = [area.x0, area.y0, area.x1, area.y1]
        .into_iter()
        .fold(0., |a: f64, b| a.max(b.abs()));
    0.5 * f32::EPSILON as f64 * size.max(reach)
}

/// Combines sibling shapes into one path node, in the order given.
///
/// Subtract removes every later shape from the first. The result is a copy of the first node with
/// its identity, name and appearance, holding the new path. Rotation is baked into the path. Open
/// contours count as closed, and strokes do not contribute area.
pub fn boolean(nodes: &[Node], operation: BooleanOp) -> Result<Node, String> {
    let [first, _, ..] = nodes else {
        return Err("A boolean operation needs at least two shapes".into());
    };
    let shapes = nodes
        .iter()
        .map(|node| {
            if !node.children.is_empty() {
                return Err(format!(
                    "“{}” contains other layers and cannot be combined",
                    node.name
                ));
            }
            let mut path = outline(node).ok_or_else(|| {
                format!(
                    "“{}” has no outline. Use rectangles, ellipses, frames or paths",
                    node.name
                )
            })?;
            transform(&mut path, placement(node));
            for contour in &mut path.contours {
                contour.closed = true;
            }
            let even_odd = node.kind == Kind::Path && node.even_odd;
            Ok((to_bez(&path), even_odd))
        })
        .collect::<Result<Vec<_>, String>>()?;

    let (result, origin) = combine_paths(shapes, operation)?;
    let mut node = Node {
        kind: Kind::Path,
        path: from_bez(&result),
        x: origin.x as f32,
        y: origin.y as f32,
        width: 0.,
        height: 0.,
        rotation: 0.,
        flip_x: false,
        flip_y: false,
        radius: 0.,
        shape: ShapeStyle::default(),
        even_odd: false,
        view_box: None,
        clip: false,
        layout: Layout::default(),
        width_mode: Sizing::Fixed,
        height_mode: Sizing::Fixed,
        component: false,
        ..first.clone()
    };
    if first.kind != Kind::Path && node.appearance.stroke.align.is_none() {
        // Boxes and ellipses keep their stroke inside unless told otherwise, and paths do not.
        node.appearance.stroke.align = Some(StrokeAlign::Inside);
    }
    refit(&mut node);
    Ok(node)
}

fn combine(
    a: &BezPath,
    b: &BezPath,
    rule: FillRule,
    op: BinaryOp,
    size: f64,
    tolerance: f64,
) -> Result<BezPath, String> {
    // linesweeper is a beta that asserts its invariants. A panic here would take down the document
    // owner that every client shares.
    let contours = catch_unwind(AssertUnwindSafe(|| {
        binary_op_with_eps(a, b, rule, op, tolerance)
    }))
    .map_err(|_| "These shapes could not be combined. Move one slightly and try again".to_string())?
    .map_err(|error| format!("These shapes could not be combined: {error}"))?;
    // Curvature makes the gap between coincident curves follow the square root of the clip
    // tolerance, and the factor keeps a margin over what clipping produces.
    Ok(clean(
        &contours,
        0.2 * (tolerance * size).sqrt(),
        (size * 1e-5).max(tolerance),
    ))
}

/// Combine paths in drawing coordinates, preserving holes even when fill rules differ.
pub fn union_paths(shapes: Vec<(BezPath, bool)>) -> Result<BezPath, String> {
    let (path, origin) = combine_paths(shapes, BooleanOp::Union)?;
    Ok(kurbo::Affine::translate(origin) * path)
}

fn combine_paths(
    shapes: Vec<(BezPath, bool)>,
    operation: BooleanOp,
) -> Result<(BezPath, kurbo::Vec2), String> {
    try_combine(shapes, operation)?.ok_or_else(|| "The operation leaves an empty shape".into())
}

/// The combined path and where its origin goes, or `None` when no area is left.
pub(crate) fn try_combine(
    shapes: Vec<(BezPath, bool)>,
    operation: BooleanOp,
) -> Result<Option<(BezPath, kurbo::Vec2)>, String> {
    // Work near the origin and scale tolerances to the artwork, so small icons keep their detail
    // and far-off artwork keeps its precision.
    let area = shapes
        .iter()
        .map(|(shape, _)| shape.bounding_box())
        .reduce(|a, b| a.union(b))
        .unwrap_or_default();
    let size = area.width().max(area.height());
    if !size.is_finite() || size <= 0. {
        return Ok(None);
    }
    let origin = area.origin().to_vec2();
    let tolerance = clip_tolerance(area);
    let operation = match operation {
        BooleanOp::Union => BinaryOp::Union,
        BooleanOp::Subtract => BinaryOp::Difference,
        BooleanOp::Intersect => BinaryOp::Intersection,
        BooleanOp::Xor => BinaryOp::Xor,
    };
    let mut result: Option<BezPath> = None;
    for (shape, even_odd) in shapes {
        let mut shape = kurbo::Affine::translate(-origin) * shape;
        if even_odd {
            // Clipping takes one rule for both sides, so settle this shape's own holes first.
            let rule = FillRule::EvenOdd;
            shape = combine(
                &shape,
                &BezPath::new(),
                rule,
                BinaryOp::Union,
                size,
                tolerance,
            )?;
        }
        result = Some(match result {
            None => shape,
            Some(so_far) => {
                let rule = FillRule::NonZero;
                combine(&so_far, &shape, rule, operation, size, tolerance)?
            }
        });
    }
    let result = result.filter(|path| !path.is_empty());
    Ok(result.map(|path| (path, origin)))
}
