//! What the inspector shows for shapes.

use ink_model::{ArcShape, Kind, Node, ShapeStyle, Stroke};
use rune::{El, text};
use rune_kit::{Button, ButtonVariant, ControlSize};
use serde_json::json;

use super::{change, glyphs, icons, notes, shape_patch, smoothing};
use crate::{
    edit,
    path,
    settings::t,
    state::{Ink, is_virtual, patch},
    theme::kit,
    widgets::{choices, field, mini, pair, section},
};

pub fn sections(s: &Ink, first: &Node, layer: &mut Vec<El>) -> Vec<El> {
    let nodes: Vec<&Node> = s
        .selection
        .iter()
        .filter_map(|id| s.shown().node(id))
        .collect();
    let every = |test: &dyn Fn(&Node) -> bool| nodes.iter().all(|node| test(node));
    let mut out = vec![];
    if every(&|n| n.shape.note.is_some()) {
        out.extend(notes::inspector(s, first, layer));
    }
    if every(&|n| n.shape.polygon.is_some()) {
        out.push(section(
            "Polygon",
            vec![],
            vec![pair(
                field(s, "sides", "N", "Number of sides"),
                rune::el(),
            )],
        ));
    }
    if every(&|n| n.kind == Kind::Ellipse) {
        out.push(arc(s, first.shape.arc));
    }
    if let Some(id) = s.single() {
        let own = !is_virtual(id) && !s.shown().is_instance(id);
        match first.kind {
            Kind::Path => out.push(outline(s, first)),
            Kind::Rectangle | Kind::Ellipse if own => out.push(section(
                "Path",
                vec![],
                vec![button("outline", "Convert to path", edit::outline)],
            )),
            _ => {}
        }
        out.extend(icons::inspector(first));
    }
    out
}

pub(super) fn button(key: &'static str, label: &str, press: impl Fn(&mut Ink) + 'static) -> El {
    Button::new(t(label))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key)
}

/// The button that sets each corner on its own, their fields once they are, and how smooth they are.
/// None unless every selected layer has four corners.
pub fn corners(s: &Ink) -> Option<(El, Vec<El>)> {
    let shown = s.shown();
    let mut nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let apart = nodes.clone().next()?.shape.corners.is_some();
    if !nodes.all(|n| {
        matches!(n.kind, Kind::Rectangle | Kind::Frame) && n.shape.polygon.is_none()
    }) {
        return None;
    }
    let label = if apart {
        "Use one radius"
    } else {
        "Set each corner"
    };
    let toggle = mini("corners".into(), &glyphs::CORNERS, label, move |s, _| {
        change(s, "Round corners", |node| {
            let corners = (!apart).then_some([node.radius; 4]);
            let shape = ShapeStyle {
                corners,
                ..node.shape.clone()
            };
            let mut fields = shape_patch(node, &shape);
            if let (true, Some(radii)) = (apart, node.shape.corners) {
                fields.insert("radius".into(), json!(radii[0]));
            }
            Some(fields)
        });
    });
    let mut body = if apart {
        vec![
            pair(
                field(s, "corner_tl", "TL", "Top left radius"),
                field(s, "corner_tr", "TR", "Top right radius"),
            ),
            pair(
                field(s, "corner_bl", "BL", "Bottom left radius"),
                field(s, "corner_br", "BR", "Bottom right radius"),
            ),
        ]
    } else {
        vec![]
    };
    body.extend(smoothing::slider(s));
    Some((toggle, body))
}

fn arc(s: &Ink, arc: Option<ArcShape>) -> El {
    let current = match arc {
        None => 0,
        Some(arc) if arc.inner >= 1. => 3,
        Some(arc) if arc.sweep.abs() >= 360. => 2,
        Some(_) => 1,
    };
    let kinds = choices(
        "arc-kind",
        &[
            (&glyphs::WHOLE, "Whole ellipse"),
            (&glyphs::SLICE, "Pie slice"),
            (&glyphs::RING, "Ring"),
            (&glyphs::ARC, "Open arc"),
        ],
        Some(current),
        |s, index| change(s, "Change arc", |node| Some(preset(node, index))),
    );
    let mut body = vec![kinds];
    if arc.is_some() {
        body.push(pair(
            field(s, "arc_start", "∠", "Start angle"),
            field(s, "arc_sweep", "↻", "Sweep angle"),
        ));
        body.push(pair(
            field(s, "arc_inner", "%", "Size of the hole"),
            rune::el(),
        ));
    }
    section("Arc", vec![], body)
}

/// A whole ellipse, slice, ring or open arc, keeping the angles that still make sense.
fn preset(node: &Node, index: usize) -> ink_model::Patch {
    let old = node.shape.arc.unwrap_or_default();
    let part = if old.sweep.abs() < 360. { old.sweep } else { 270. };
    let arc = match index {
        0 => None,
        1 => Some(ArcShape {
            sweep: part,
            inner: if old.inner < 1. { old.inner } else { 0. },
            ..old
        }),
        2 => Some(ArcShape {
            sweep: 360.,
            inner: if old.inner > 0. && old.inner < 1. {
                old.inner
            } else {
                0.6
            },
            ..old
        }),
        _ => Some(ArcShape {
            sweep: part,
            inner: 1.,
            ..old
        }),
    };
    let shape = ShapeStyle {
        arc,
        ..node.shape.clone()
    };
    let mut fields = shape_patch(node, &shape);
    // An open arc is a line, so its color moves from the fill to a stroke.
    if index == 3 && node.stroke.is_none() {
        let color = match &node.fill {
            Some(ink_model::Fill::Solid { color }) => color.clone(),
            _ => "#191918".into(),
        };
        fields.insert("stroke".into(), json!(Stroke { color, width: 4. }));
        fields.insert("fill".into(), json!(null));
    }
    fields
}

fn outline(s: &Ink, node: &Node) -> El {
    let mut body = vec![button("edit-path", "Edit anchors", |s| {
        if let Some(id) = s.single().map(str::to_owned) {
            path::begin(s, &id);
        }
    })];
    if node.path.contours.len() > 1 || node.even_odd {
        body.push(fill_rule(s, node.even_odd));
    }
    if let Some(view) = node.view_box {
        let k = &*kit();
        let [x, y, w, h] =
            [view.x, view.y, view.width, view.height].map(crate::overlay::number);
        body.push(
            text(format!("viewBox {x} {y} {w} {h}"))
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .selectable(true)
                .truncate(),
        );
    }
    section("Path", vec![], body)
}

/// How overlapping contours fill.
pub fn fill_rule(_: &Ink, even_odd: bool) -> El {
    choices(
        "fill-rule",
        &[
            (&glyphs::NON_ZERO, "Fill overlaps by direction"),
            (&glyphs::EVEN_ODD, "Leave overlaps open"),
        ],
        Some(usize::from(even_odd)),
        |s, index| {
            change(s, "Change fill rule", |node| {
                (node.kind == Kind::Path).then(|| patch([("even_odd", json!(index == 1))]))
            });
        },
    )
}
