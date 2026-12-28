use ink_model::{Node, PathData, Point, Rect};
use kurbo::{Affine, ParamCurve, ParamCurveNearest, Shape, Vec2};

use crate::convert::{k, p, segment, segment_count, to_bez};

/// The closest place on a path to some point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    pub contour: usize,
    /// Index of the anchor the segment leaves.
    pub segment: usize,
    /// Position along the segment, from 0 to 1.
    pub t: f32,
    pub point: Point,
    pub distance: f32,
}

/// Finds the closest drawn point. Returns `None` when the path has no segments.
pub fn nearest(path: &PathData, point: Point) -> Option<Nearest> {
    let target = k(point);
    path.contours
        .iter()
        .enumerate()
        .flat_map(|(contour, data)| {
            (0..segment_count(data)).map(move |index| (contour, index, segment(data, index)))
        })
        .map(|(contour, index, curve)| {
            let hit = curve.nearest(target, 1e-3);
            Nearest {
                contour,
                segment: index,
                t: hit.t as f32,
                point: p(curve.eval(hit.t)),
                distance: hit.distance_sq.sqrt() as f32,
            }
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}

/// Tight bounds of the drawn curves, without handles or stroke width.
pub fn bounds(path: &PathData) -> Option<Rect> {
    if path
        .contours
        .iter()
        .all(|contour| contour.anchors.is_empty())
    {
        return None;
    }
    let bounds = to_bez(path).bounding_box();
    Some(Rect {
        x: bounds.x0 as f32,
        y: bounds.y0 as f32,
        width: bounds.width() as f32,
        height: bounds.height() as f32,
    })
}

pub fn translate(path: &mut PathData, x: f32, y: f32) {
    transform(path, Affine::translate((x as f64, y as f64)));
}

/// Scales about the path origin.
pub fn scale(path: &mut PathData, x: f32, y: f32) {
    transform(path, Affine::scale_non_uniform(x as f64, y as f64));
}

pub(crate) fn transform(path: &mut PathData, affine: Affine) {
    for anchor in path
        .contours
        .iter_mut()
        .flat_map(|contour| &mut contour.anchors)
    {
        anchor.position = p(affine * k(anchor.position));
        for handle in [&mut anchor.incoming, &mut anchor.outgoing]
            .into_iter()
            .flatten()
        {
            *handle = p(affine * k(*handle));
        }
    }
}

/// Reverses drawing direction, which turns a filled contour into a hole and back.
pub fn reverse(path: &mut PathData, contour: usize) -> Result<(), String> {
    let contour = path
        .contours
        .get_mut(contour)
        .ok_or_else(|| format!("The path has no contour {contour}"))?;
    contour.anchors.reverse();
    for anchor in &mut contour.anchors {
        std::mem::swap(&mut anchor.incoming, &mut anchor.outgoing);
    }
    Ok(())
}

/// Maps a node's local space into its parent's.
pub(crate) fn placement(node: &Node) -> Affine {
    placed(node, node.width.into(), node.height.into())
}

/// `placement` at another size.
pub(crate) fn placed(node: &Node, width: f64, height: f64) -> Affine {
    let center = Vec2::new(width / 2., height / 2.);
    let side = |flipped: bool| if flipped { -1. } else { 1. };
    Affine::translate((node.x as f64, node.y as f64))
        * Affine::translate(center)
        * Affine::rotate((node.rotation as f64).to_radians())
        * Affine::scale_non_uniform(side(node.flip_x), side(node.flip_y))
        * Affine::translate(-center)
}

/// Fits a path node's box to its curves after an edit without moving the drawing. A path with a
/// viewBox keeps both, so its coordinates stay those of the file it came from.
pub fn refit(node: &mut Node) {
    if node.view_box.is_some() {
        return;
    }
    let Some(bounds) = bounds(&node.path) else {
        return;
    };
    let middle = kurbo::Point::new(
        bounds.x as f64 + bounds.width as f64 / 2.,
        bounds.y as f64 + bounds.height as f64 / 2.,
    );
    let center = placement(node) * middle;
    translate(&mut node.path, -bounds.x, -bounds.y);
    node.width = bounds.width;
    node.height = bounds.height;
    node.x = (center.x - bounds.width as f64 / 2.) as f32;
    node.y = (center.y - bounds.height as f64 / 2.) as f32;
}
