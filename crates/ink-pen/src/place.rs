//! Turns affine transforms into the position, size, rotation and flips of a layer.

use ink_model::{Node, Point};
use kurbo::{Affine, Rect, Vec2};

/// Maps a layer's own space into its parent's. A flip mirrors the box about its center before the
/// rotation, as in the renderer.
pub fn space(node: &Node) -> Affine {
    let center = Vec2::new(node.width as f64 / 2., node.height as f64 / 2.);
    let side = |flipped| if flipped { -1. } else { 1. };
    Affine::translate((node.x as f64, node.y as f64))
        * Affine::translate(center)
        * Affine::rotate((node.rotation as f64).to_radians())
        * Affine::scale_non_uniform(side(node.flip_x), side(node.flip_y))
        * Affine::translate(-center)
}

/// Lengths of the transformed unit vectors.
pub fn scales(affine: Affine) -> [f64; 2] {
    let [a, b, c, d, ..] = affine.as_coeffs();
    [a.hypot(b), c.hypot(d)]
}

/// One factor for lengths that cannot stretch, such as type and stroke widths.
pub fn scale(affine: Affine) -> f64 {
    affine.determinant().abs().sqrt()
}

pub fn is_even(affine: Affine) -> bool {
    let [x, y] = scales(affine);
    (x - y).abs() <= 1e-3 * x.max(y)
}

/// Whether right angles stay right, so a box is still a box.
pub fn keeps_boxes(affine: Affine) -> bool {
    let [a, b, c, d, ..] = affine.as_coeffs();
    let [x, y] = scales(affine);
    x > 0. && y > 0. && (a * c + b * d).abs() <= 1e-3 * x * y
}

/// Places a layer so that its box covers `bounds` after `affine`. A skew is left out.
pub fn place(node: &mut Node, affine: Affine, bounds: Rect) {
    let [a, b, c, d, ..] = affine.as_coeffs();
    let [x, y] = scales(affine);
    let mut turn = if x > 0. { b.atan2(a) } else { (-c).atan2(d) };
    (node.flip_x, node.flip_y) = (false, false);
    if affine.determinant() < 0. {
        let other = (-b).atan2(-a);
        if other.abs() < turn.abs() {
            turn = other;
            node.flip_x = true;
        } else {
            node.flip_y = true;
        }
    }
    let degrees = turn.to_degrees();
    node.rotation = if degrees.abs() < 1e-3 {
        0.
    } else {
        degrees as f32
    };
    let (width, height) = (bounds.width() * x, bounds.height() * y);
    let center = affine * bounds.center();
    node.width = tidy(width);
    node.height = tidy(height);
    node.x = tidy(center.x - width / 2.);
    node.y = tidy(center.y - height / 2.);
}

/// Drops the noise that chained transforms leave behind.
pub fn tidy(value: f64) -> f32 {
    let near = value.round();
    if (value - near).abs() < 1e-4 {
        near as f32 + 0.
    } else {
        value as f32
    }
}

/// Maps points into fractions of a box.
pub fn fractions(bounds: Rect) -> Affine {
    let side = |length: f64| 1. / length.max(1e-3);
    Affine::scale_non_uniform(side(bounds.width()), side(bounds.height()))
        * Affine::translate((-bounds.x0, -bounds.y0))
}

pub fn point(point: kurbo::Point) -> Point {
    Point {
        x: point.x as f32 + 0.,
        y: point.y as f32 + 0.,
    }
}
