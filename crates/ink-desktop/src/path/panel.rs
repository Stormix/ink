//! The path preview and its editing controls.

mod preview;

use crate::widgets::Button;
use ink_model::Node;
use rune::{El, row, text};
use rune_kit::{ButtonVariant, ControlSize};

use super::{
    Editing, Focus, anchor, can_join, delete_anchor, duplicate_points, edited, is_cutting, join,
    set_closed, set_cutting, set_smooth, straighten,
};
use crate::{
    icons,
    settings::{t, tf, tn},
    shapes::{fill_rule, glyphs},
    state::Ink,
    theme::{ink, kit},
    widgets::{choices, field, mini, pair, section as block},
};

pub fn section(s: &Ink) -> El {
    let k = &*kit();
    let mut actions = vec![];
    let node = if s.editing.is_some() {
        actions.push(if ink().wet.is_some() {
            Button::new(t("Done"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Small)
                .help(t("Finish editing"))
                .on_press(|s: &mut Ink| s.editing = None)
                .build(k)
                .key("done-path")
        } else {
            mini(
                "done-path".into(),
                &icons::CLOSE,
                t("Finish editing"),
                |s, _| s.editing = None,
            )
        });
        edited(s, s.shown())
    } else {
        s.single()
            .and_then(|id| s.shown().node(id))
            .map(std::borrow::Cow::Borrowed)
    };
    let Some(node) = node.as_deref() else {
        return block("Points", actions, vec![]);
    };
    let mut body = vec![];
    if let Some(editing) = &s.editing {
        let wet = ink().wet.is_some();
        if !wet {
            body.push(preview::drawing(s, node));
        }
        controls(s, editing, node, &mut body);
        if wet {
            body.push(preview::drawing(s, node));
        }
    } else {
        body.push(preview::drawing(s, node));
        body.push(
            Button::new(t("Edit anchors"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut Ink| {
                    if let Some(id) = s.single().map(str::to_owned) {
                        super::begin(s, &id);
                    }
                })
                .build(k)
                .key("edit-path"),
        );
    }
    if node.kind == ink_model::Kind::Path && (node.path.contours.len() > 1 || node.even_odd) {
        body.push(fill_rule(s, node.even_odd));
    }
    if let Some(view) = node.view_box {
        let [x, y, w, h] = [view.x, view.y, view.width, view.height].map(crate::overlay::number);
        body.push(
            text(format!("viewBox {x} {y} {w} {h}"))
                .key("path/view-box")
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .selectable(true)
                .truncate(),
        );
    }
    block("Points", actions, body)
}

fn controls(s: &Ink, editing: &Editing, node: &Node, body: &mut Vec<El>) {
    let k = &*kit();
    let note = |message: &str| {
        text(message)
            .key("path/note")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
    };
    let chosen = &editing.points;
    let cutting = is_cutting(s);
    let wet = ink().wet.is_some();
    if wet {
        let total: usize = node.path.contours.iter().map(|c| c.anchors.len()).sum();
        let count = if chosen.is_empty() {
            tn(total, "{0} point", "{0} points")
        } else {
            let label = if chosen.len() == 1 {
                "{0} point of {1}"
            } else {
                "{0} points of {1}"
            };
            tf(label, &[&chosen.len().to_string(), &total.to_string()])
        };
        body.push(
            text(count)
                .key("path/count")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
        if !chosen.is_empty() {
            let mut segment = row().key("anchor-kind").padding(2.).fill(ink().field);
            for (index, label) in ["Turns", "Flows"].into_iter().enumerate().rev() {
                let smooth = index == 1;
                let selected = chosen.iter().all(|pt| {
                    node.path
                        .contours
                        .get(pt.contour)
                        .and_then(|c| c.anchors.get(pt.index))
                        .is_some_and(|a| a.smooth == smooth)
                });
                let button = Button::new(t(label))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .pressed(selected)
                    .on_press(move |s: &mut Ink| set_smooth(s, smooth))
                    .build(k)
                    .key(format!("anchor-kind/{index}"))
                    .grow(1.)
                    .min_w(0.);
                segment = segment.child(if selected {
                    button.fill(ink().row)
                } else {
                    button
                });
            }
            body.push(segment);
        }
        body.extend(super::thickness::control(s, node, chosen));
    }

    let mut tools = row().key("path/tools").gap(2.).h(28.).items_center().child(
        mini(
            "path-cut".into(),
            &glyphs::CUT,
            t("Cut path"),
            move |s, _| {
                set_cutting(s, !cutting);
            },
        )
        .fill(if cutting {
            crate::theme::ink().row
        } else {
            k.c.white.alpha(0.)
        }),
    );
    if !chosen.is_empty() {
        tools = tools.child(mini(
            "path-duplicate".into(),
            &glyphs::COPY,
            t("Duplicate anchors"),
            |s, _| duplicate_points(s),
        ));
    }
    if can_join(s) {
        tools = tools.child(mini(
            "path-join".into(),
            &glyphs::JOIN,
            t("Join endpoints"),
            |s, _| join(s),
        ));
    }
    if matches!(editing.focus, Focus::Segment(..)) {
        tools = tools.child(mini(
            "path-straighten".into(),
            &glyphs::STRAIGHT,
            t("Straighten segment"),
            |s, _| straighten(s),
        ));
    }
    if !chosen.is_empty() {
        let label = match editing.focus {
            Focus::Handle(..) => "Delete handle",
            Focus::Segment(..) => "Delete segment",
            Focus::Points => "Delete anchors",
        };
        tools = tools.child(mini(
            "delete-anchor".into(),
            &icons::TRASH,
            t(label),
            |s, _| {
                delete_anchor(s);
            },
        ));
    }

    let description = match (editing.focus, chosen.len()) {
        (Focus::Segment(..), _) => Some(t("Segment").to_owned()),
        (Focus::Handle(..), _) => Some(t("Handle").to_owned()),
        (_, 0 | 1) => None,
        _ if wet => None,
        (_, count) => Some(tn(count, "{0} anchor", "{0} anchors")),
    };
    body.push(tools.children(description.map(|title| {
        text(title)
            .key("path/selection")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .min_w(0.)
            .truncate()
    })));
    if cutting {
        body.push(note(t(
            "On the canvas, press the path to cut it or drag a line across it.",
        )));
    } else if chosen.is_empty() {
        body.push(note(t(
            "Select anchors or a segment. Alt-press the path to add an anchor.",
        )));
    }
    if anchor(s).is_some() {
        body.push(
            pair(
                field(s, "anchor_x", "X", "Anchor x"),
                field(s, "anchor_y", "Y", "Anchor y"),
            )
            .key("path/coordinates"),
        );
    }

    let selected = || {
        chosen
            .iter()
            .filter_map(|at| node.path.contours.get(at.contour)?.anchors.get(at.index))
    };
    let first = selected().next().map(|anchor| anchor.smooth);
    let smooth = first.filter(|smooth| selected().all(|anchor| anchor.smooth == *smooth));
    let contours = &node.path.contours;
    let closed = if chosen.is_empty() {
        let first = contours.first().map(|c| c.closed);
        first.filter(|first| contours.iter().all(|c| c.closed == *first))
    } else {
        let mut values = chosen
            .iter()
            .filter_map(|at| contours.get(at.contour).map(|c| c.closed));
        values.next().filter(|first| values.all(|v| v == *first))
    };
    let ends = choices(
        "closed",
        &[
            (&icons::OPEN_PATH, "Open path"),
            (&icons::CLOSED_PATH, "Closed path"),
        ],
        closed.map(usize::from),
        |s, index| set_closed(s, index == 1),
    );
    body.push(if chosen.is_empty() || wet {
        ends
    } else {
        let kind = choices(
            "anchor-kind",
            &[(&icons::CORNER, "Corner"), (&icons::SMOOTH, "Smooth")],
            smooth.map(usize::from),
            |s, index| set_smooth(s, index == 1),
        );
        pair(kind, ends).key("path/anchor-options")
    });
}
