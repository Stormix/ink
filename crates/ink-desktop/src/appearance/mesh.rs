//! Mesh gradient settings in the inspector.

use ink_model::Mesh;
use rune::{El, row, text};

use super::{
    field::{Field, Part},
    handles::{self, Mode},
    paints::{change_source, handle_toggle, note},
    picker,
    stack::Spot,
};
use crate::{icons, settings::t, state::Ink, theme::kit, widgets::mini};
use ink_model::Source;

fn edit(s: &mut Ink, spot: Spot, edit: impl Fn(&mut Mesh) -> bool) {
    change_source(s, spot, |source, _| match source {
        Source::Mesh { mesh } => edit(mesh),
        _ => false,
    });
}

/// The row and column of the selected vertex, or the middle of the mesh.
fn place(s: &Ink, spot: Spot, mesh: &Mesh) -> (u32, u32) {
    let across = mesh.columns + 1;
    match handles::vertex(s, spot) {
        Some(vertex) => (vertex as u32 % across, vertex as u32 / across),
        None => (mesh.columns / 2, mesh.rows / 2),
    }
}

fn counter(
    label: &'static str,
    count: u32,
    [less, more]: [&'static str; 2],
    spot: Spot,
    change: impl Fn(&mut Mesh, (u32, u32), bool) -> bool + Clone + 'static,
) -> El {
    let k = &*kit();
    let step = move |add: bool| {
        let change = change.clone();
        move |s: &mut Ink, _: &mut rune::Tx| {
            let Some(paint) = super::field::first_paint(s, spot) else {
                return;
            };
            let Source::Mesh { mesh } = &paint.source else {
                return;
            };
            let at = place(s, spot, mesh);
            edit(s, spot, |mesh| change(mesh, at, add));
            handles::select_vertex(s, None);
        }
    };
    row()
        .gap(4.)
        .items_center()
        .child(
            text(t(label))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .grow(1.),
        )
        .child(mini(
            format!("mesh-less/{label}"),
            &icons::MINUS,
            less,
            step(false),
        ))
        .child(
            row()
                .size(22., 22.)
                .center()
                .child(text(count.to_string()).font(k.ty.ui).color(k.c.text_base)),
        )
        .child(mini(
            format!("mesh-more/{label}"),
            &icons::PLUS,
            more,
            step(true),
        ))
}

pub fn settings(s: &Ink, layer: &mut Vec<El>, spot: Spot, mesh: &Mesh) -> Vec<El> {
    let mut out = vec![
        counter(
            "Columns",
            mesh.columns,
            ["Remove a column", "Add a column"],
            spot,
            |mesh, (column, _), add| {
                if add {
                    mesh.split_column(column.min(mesh.columns - 1))
                } else {
                    mesh.remove_column(column)
                }
            },
        ),
        counter(
            "Rows",
            mesh.rows,
            ["Remove a row", "Add a row"],
            spot,
            |mesh, (_, row), add| {
                if add {
                    mesh.split_row(row.min(mesh.rows - 1))
                } else {
                    mesh.remove_row(row)
                }
            },
        ),
    ];
    let toggle = handle_toggle(s, spot, Mode::Mesh, "Edit on the canvas");
    let color = match handles::vertex(s, spot).filter(|vertex| *vertex < mesh.points.len()) {
        Some(vertex) => picker::color(s, layer, Field::Color(spot, Part::Vertex(vertex))),
        None => note(t("Select a point on the canvas to change its colour.")),
    };
    out.push(
        row()
            .gap(4.)
            .items_center()
            .child(color.grow(1.).min_w(0.))
            .child(toggle),
    );
    out
}
