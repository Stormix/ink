//! The slider that eases rounded corners into their sides. The reference is
//! `design/Smooth corners.ink`.

use ink_model::Node;
use rune::{El, row, text};
use rune_kit::headless::Slider;
use serde_json::json;

use crate::{
    inspector,
    overlay::number,
    settings::t,
    state::{Ink, patch},
    theme::kit,
    widgets::{CONTROL, is_tight},
};

const LABEL: &str = "Smoothing";

/// None while every selected layer has square corners, which have nothing to smooth.
pub fn slider(s: &Ink) -> Option<El> {
    let shown = s.shown();
    let nodes: Vec<&Node> = s.selection.iter().filter_map(|id| shown.node(id)).collect();
    let is_round = |node: &&Node| {
        let radii = node.shape.corners.unwrap_or([node.radius; 4]);
        radii.iter().any(|radius| *radius > 0.)
    };
    if !nodes.iter().any(is_round) {
        return None;
    }
    let value = nodes.first()?.shape.smoothing;
    let said = if nodes.iter().all(|node| node.shape.smoothing == value) {
        format!("{}%", number((value * 100.).round()))
    } else {
        t("Mixed").to_owned()
    };
    let k = &*kit();
    let line = row()
        .h(CONTROL)
        .gap(6.)
        .items_center()
        .child(
            text(t(LABEL))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(
            crate::widgets::slider(
                Slider::new("corner-smoothing", value)
                    .range(0.0..=1.0)
                    .step(0.01)
                    .label(t(LABEL))
                    .value_text(said.clone())
                    .on_change(set),
            )
            .w(if is_tight() { 60. } else { 82. }),
        )
        .child(
            text(said)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .w(40.)
                .truncate(),
        );
    Some(line)
}

fn set(s: &mut Ink, value: f32, done: bool) {
    let grab = inspector::grab(s);
    let fields = patch([("shape", json!({ "smoothing": value }))]);
    let ids = grab.ids.iter();
    let commands = ids.flat_map(|id| s.set(id, fields.clone())).collect();
    if done {
        s.apply_from(grab.base, "Smooth corners", commands);
    } else {
        s.preview(commands);
    }
}
