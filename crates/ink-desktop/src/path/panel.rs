//! The inspector while a path is being edited.

use rune::{El, row, text};

use super::{
    Focus, anchor, can_join, delete_anchor, duplicate_points, edited, is_cutting, join, points,
    set_closed, set_cutting, set_smooth, straighten,
};
use crate::{
    icons,
    settings::{t, tn},
    shapes::{fill_rule, glyphs},
    state::Ink,
    theme::kit,
    widgets::{choices, field, mini, pair, section as block},
};

pub fn section(s: &Ink) -> El {
    let k = &*kit();
    let done = mini(
        "done-path".into(),
        &icons::CLOSE,
        t("Finish editing"),
        |s, _| s.editing = None,
    );
    let (Some(editing), Some(node)) = (&s.editing, edited(s, s.shown())) else {
        return block("Path", vec![done], vec![]);
    };
    let note = |message: &str| {
        text(message)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
    };
    let chosen = points(s);
    let cutting = is_cutting(s);

    let mut tools = row().gap(2.).h(28.).ml(-3.).items_center().child(
        mini("path-cut".into(), &glyphs::CUT, t("Cut path"), move |s, _| {
            set_cutting(s, !cutting);
        })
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

    let mut body = vec![tools];
    if cutting {
        body.push(note(t("Press the path to cut it, or drag a line across it.")));
    } else if chosen.is_empty() {
        body.push(note(t(
            "Select anchors or a segment. Alt-press the path to add an anchor.",
        )));
    }
    if anchor(s).is_some() {
        body.push(pair(
            field(s, "anchor_x", "X", "Anchor x"),
            field(s, "anchor_y", "Y", "Anchor y"),
        ));
    }

    let selected = || {
        chosen
            .iter()
            .filter_map(|at| node.path.contours.get(at.contour)?.anchors.get(at.index))
    };
    let first = selected().next().map(|anchor| anchor.smooth);
    let smooth = first.filter(|smooth| selected().all(|anchor| anchor.smooth == *smooth));
    let mut contours = node
        .path
        .contours
        .iter()
        .enumerate()
        .filter(|(at, _)| chosen.is_empty() || chosen.iter().any(|point| point.contour == *at))
        .map(|(_, contour)| contour.closed);
    let closed = contours
        .next()
        .filter(|first| contours.all(|closed| closed == *first));
    let ends = choices(
        "closed",
        &[
            (&icons::OPEN_PATH, "Open path"),
            (&icons::CLOSED_PATH, "Closed path"),
        ],
        closed.map(usize::from),
        |s, index| set_closed(s, index == 1),
    );
    body.push(if chosen.is_empty() {
        ends
    } else {
        let kind = choices(
            "anchor-kind",
            &[(&icons::CORNER, "Corner"), (&icons::SMOOTH, "Smooth")],
            smooth.map(usize::from),
            |s, index| set_smooth(s, index == 1),
        );
        pair(kind, ends)
    });
    if node.kind == ink_model::Kind::Path && (node.path.contours.len() > 1 || node.even_odd) {
        body.push(fill_rule(s, node.even_odd));
    }
    let title = match (editing.focus, chosen.len()) {
        (Focus::Segment(..), _) => t("Segment").to_owned(),
        (Focus::Handle(..), _) => t("Handle").to_owned(),
        (_, 0) => t("Path").to_owned(),
        (_, count) => tn(count, "{0} anchor", "{0} anchors"),
    };
    block(&title, vec![done], body)
}
