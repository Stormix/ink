//! Canvas marks are already in screen coordinates. Keep their casing one point at every zoom.

use rune::{Color, El, LineCap, LineJoin, Path, Shape, StrokeStyle};

use crate::theme::opposite;

/// Rune owns the caret's location and blink. The transparent field only paints editing marks.
pub fn field_marks(field: El, color: Color) -> El {
    let edge = opposite(color);
    field
        .caret(color, color.alpha(0.25))
        .drop_shadow(-1., 0., 0., edge)
        .drop_shadow(1., 0., 0., edge)
}

pub fn outline(shape: Shape, points: [[f32; 2]; 4], width: f32, color: Color) -> Shape {
    let style = StrokeStyle::new().with_join(LineJoin::Miter);
    shape
        .stroke_styled(
            points,
            true,
            width + 2.,
            style.clone(),
            opposite(color).alpha(color.a),
        )
        .stroke_styled(points, true, width, style, color)
}

pub fn stroke(shape: Shape, points: Vec<[f32; 2]>, width: f32, color: Color) -> Shape {
    shape
        .stroke(points.clone(), width + 2., opposite(color).alpha(color.a))
        .stroke(points, width, color)
}

pub fn line(shape: Shape, a: [f32; 2], b: [f32; 2], width: f32, color: Color) -> Shape {
    shape
        .line(
            a,
            b,
            width + 2.,
            LineCap::Square,
            opposite(color).alpha(color.a),
        )
        .line(a, b, width, LineCap::Butt, color)
}

pub fn curve(
    shape: Shape,
    path: &ink_model::PathData,
    width: f32,
    style: &StrokeStyle,
    color: Color,
) -> Shape {
    let path = Path::from_svg(&ink_paths::to_svg(path));
    shape
        .stroke_path_styled(&path, width + 2., style, opposite(color).alpha(color.a))
        .stroke_path_styled(&path, width, style, color)
}

pub fn handle(
    shape: Shape,
    [x, y]: [f32; 2],
    size: f32,
    round: bool,
    width: f32,
    [fill, edge]: [Color; 2],
) -> Shape {
    let layer = |shape: Shape, extra: f32, color: Color| {
        let half = size / 2. + extra;
        shape.rounded_rect(
            [x - half, y - half, half * 2., half * 2.],
            if round { half } else { 0. },
            color,
        )
    };
    let shape = layer(shape, width + 1., opposite(edge));
    let shape = layer(shape, width, edge);
    layer(shape, 0., fill)
}

pub fn square(shape: Shape, at: [f32; 2], size: f32, fill: Color, edge: Color) -> Shape {
    handle(shape, at, size, false, 1., [fill, edge])
}
