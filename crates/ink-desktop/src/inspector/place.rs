//! Position and dimensions in the parent’s coordinate system.

use ink_model::{Direction, Kind, Sizing};
use rune::{El, LineCap, Shape, col, el, row, text};
use serde_json::json;

use super::{align_controls, every, set_all};
use crate::{
    canvas_tools,
    edit::is_flowed,
    icons::{self, icon},
    settings::t,
    shapes,
    state::Ink,
    theme::{ink, kit, space},
    widgets::{block, field, linked_field, select},
};

fn placement(s: &Ink, id: &str) -> Direction {
    let shown = s.shown();
    if is_flowed(shown, id) {
        shown
            .parent(id)
            .and_then(|id| shown.node(id))
            .map_or(Direction::Free, |n| n.layout.direction)
    } else {
        Direction::Free
    }
}

pub(super) fn sections(s: &Ink, layer: &mut Vec<El>, compact: bool) -> Vec<El> {
    let first = placement(s, &s.selection[0]);
    let position = s
        .selection
        .iter()
        .all(|id| placement(s, id) == first)
        .then_some(first);
    let mut actions = Vec::new();
    let mut body = Vec::new();
    let wet = ink().wet.is_some() && !compact;
    let rounded = every(s, |n| matches!(n.kind, Kind::Frame | Kind::Rectangle)) == Some(true);
    let wide = crate::extensions::right_width(s) >= 272.;
    let axis = match position {
        Some(Direction::Free) => cells(
            field(s, "x", "X", "Horizontal position"),
            field(s, "y", "Y", "Vertical position"),
        ),
        other => {
            let (glyph, name) = match other {
                Some(Direction::Row) => (&icons::LAYOUT_ROW, "In row"),
                Some(Direction::Column) => (&icons::LAYOUT_COLUMN, "In column"),
                Some(Direction::Grid) => (&icons::LAYOUT_GRID, "In grid"),
                _ => (&icons::LAYOUT_NONE, "Mixed placement"),
            };
            row()
                .h(space::REGULAR)
                .px(space::ROW)
                .gap(space::LABEL)
                .items_center()
                .fill(ink().context.cell)
                .child(icon(glyph, 12.).color(kit().c.icon_muted))
                .child(
                    text(t(name))
                        .font(kit().ty.ui)
                        .color(kit().c.text_muted)
                        .truncate(),
                )
        }
    };
    let dimensions = cells(
        linked_field(s, layer, "width", "width", "W", "Width"),
        linked_field(s, layer, "height", "height", "H", "Height"),
    );
    let mut turn = field(s, "rotation", "Turn", "Rotation in degrees");
    if wet && let Some(wet) = ink().wet {
        let k = kit();
        let mut dial = el()
            .key("turn-dial")
            .size(18., 18.)
            .mr(10.)
            .shrink_by(0.)
            .fill(k.c.bg_base)
            .border(1., k.c.border_base)
            .a11y_hidden();
        if let Ok(angle) = s.fields["rotation"].text.parse::<f32>() {
            let (sin, cos) = angle.to_radians().sin_cos();
            dial = dial.shape(Shape::new().line(
                [9., 9.],
                [9. + 7.5 * sin, 9. - 7.5 * cos],
                2.,
                LineCap::Butt,
                wet.line,
            ));
        }
        turn = turn.child(dial);
    }
    let last = if rounded && !wet {
        let label = if (wide && s.single().is_none()) || crate::extensions::right_width(s) >= 332. {
            "Corner"
        } else {
            "R"
        };
        cells(
            turn,
            linked_field(s, layer, "radius", "radius", label, "Corner radius"),
        )
    } else {
        turn.h(space::REGULAR)
    };
    let values = col()
        .key("place-fields")
        .grow(1.)
        .min_w(0.)
        .gap(1.)
        .child(axis)
        .child(dimensions)
        .child(last);
    let mut group = row().key("place-values").gap(space::LABEL);
    if !wet
        && wide
        && let Some(id) = s.single()
    {
        group = group.child(drawing(s, id, first).key("place-drawing"));
    }
    let mut sections = Vec::new();
    let group = group.child(values);
    if wet {
        sections.push(group.px(space::EDGE).pb(10.));
        if rounded {
            body.push(
                linked_field(s, layer, "radius", "radius", "Corner", "Corner radius")
                    .h(space::REGULAR),
            );
        }
    } else {
        body.push(group);
    }
    let fits = every(s, |n| {
        n.kind == Kind::Text || n.layout.direction != Direction::Free
    }) == Some(true);
    let fills = s.selection.iter().all(|id| is_flowed(s.shown(), id));
    if fits || fills {
        let mut options = vec![("fixed", "Fixed")];
        if fits {
            options.push(("fit", "Fit"));
        }
        if fills {
            options.push(("fill", "Fill"));
        }
        let name = |mode| match mode {
            Sizing::Fixed => "fixed",
            Sizing::Fit => "fit",
            Sizing::Fill => "fill",
        };
        let wide = every(s, |n| n.width_mode).map(name);
        let tall = every(s, |n| n.height_mode).map(name);
        body.push(
            cells(
                select(s, layer, "width-mode", "W", &options, wide, |s, mode, _| {
                    set_all(s, "Change sizing", "width_mode", json!(mode));
                }),
                select(
                    s,
                    layer,
                    "height-mode",
                    "H",
                    &options,
                    tall,
                    |s, mode, _| {
                        set_all(s, "Change sizing", "height_mode", json!(mode));
                    },
                ),
            )
            .key("sizing-modes"),
        );
    }
    if !compact && let Some((toggle, corners)) = shapes::corners(s) {
        actions.push(toggle);
        body.extend(corners);
    }
    actions.push(canvas_tools::place_menu(s, layer));
    if !compact {
        body.extend(canvas_tools::placement(s));
        if s.single().is_some() && position == Some(Direction::Free) {
            body.push(align_controls(s).h(space::REGULAR));
        }
    }
    body.extend(canvas_tools::limits(s, layer));
    body.extend(canvas_tools::scale(s));
    sections.push(block("Position & size", "Place", wet, actions, body));
    sections
}

fn cells(a: El, b: El) -> El {
    let cell = |field: El| field.grow(1.).min_w(0.).h(space::REGULAR);
    row().gap(1.).child(cell(a)).child(cell(b))
}

fn drawing(s: &Ink, id: &str, position: Direction) -> El {
    let k = &*kit();
    let mut shape = Shape::new();
    let frame = row()
        .size(76., 86.)
        .shrink_by(0.)
        .center()
        .fill(ink().context.cell);
    let mut inside = el().size(58., 58.).border(1., k.c.border_base);
    if position == Direction::Free {
        let mark = k.c.text_muted;
        shape = shape
            .line([0., 29.], [17., 29.], 1., LineCap::Butt, mark)
            .line([29., 0.], [29., 16.], 1., LineCap::Butt, mark)
            .line([0.5, 26.], [0.5, 32.], 1., LineCap::Butt, mark)
            .line([26., 0.5], [32., 0.5], 1., LineCap::Butt, mark);
        inside = inside.child(
            el().absolute(17., 16.)
                .size(24., 26.)
                .fill(ink().field)
                .border(1., k.c.text_base),
        );
    } else {
        let shown = s.shown();
        if let Some(parent) = shown.parent(id).and_then(|id| shown.local(id)) {
            let scale = (50. / parent.width.max(1.)).min(50. / parent.height.max(1.));
            let bounds = |v: f32, size: f32| (29. + (v - size / 2.) * scale).clamp(2., 56.);
            for child in shown
                .siblings(id)
                .iter()
                .filter(|child| child.as_str() != id)
                .take(48)
                .map(String::as_str)
                .chain([id])
            {
                let Some(item) = shown.item(child) else {
                    continue;
                };
                if !item.visible || item.node.flow.absolute {
                    continue;
                }
                let rect = item.local;
                let x = bounds(rect.x, parent.width);
                let y = bounds(rect.y, parent.height);
                let w = (bounds(rect.x + rect.width, parent.width) - x - 1.).max(1.);
                let h = (bounds(rect.y + rect.height, parent.height) - y - 1.).max(1.);
                let color = if child == id {
                    k.c.text_base
                } else {
                    k.c.text_faint.alpha(0.45)
                };
                shape = shape.line(
                    [x, y + h / 2.],
                    [x + w, y + h / 2.],
                    h,
                    LineCap::Butt,
                    color,
                );
            }
        }
    }
    frame.child(inside.shape(shape)).a11y_hidden()
}
