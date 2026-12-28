//! Boolean groups in the inspector: making one, changing how it combines its shapes and turning it
//! into a path. The reference is `design/Boolean groups.ink`.

use ink_model::{BooleanOp, Node};
use rune::{El, Icon};
use serde_json::json;

use super::{change, sections::button};
use crate::{
    edit, icons,
    inspector::note,
    settings::tf,
    state::{Ink, is_virtual, patch},
    widgets::{action_choices, choices, section},
};

const OPERATIONS: [(BooleanOp, &Icon, &str); 4] = [
    (BooleanOp::Union, &icons::UNION, "Union"),
    (BooleanOp::Subtract, &icons::SUBTRACT, "Subtract"),
    (BooleanOp::Intersect, &icons::INTERSECT, "Intersect"),
    (BooleanOp::Xor, &icons::EXCLUDE, "Exclude"),
];

pub fn glyph(operation: BooleanOp) -> &'static Icon {
    match operation {
        BooleanOp::Union => &icons::UNION,
        BooleanOp::Subtract => &icons::SUBTRACT,
        BooleanOp::Intersect => &icons::INTERSECT,
        BooleanOp::Xor => &icons::EXCLUDE,
    }
}

/// The boolean groups that the selected layer is or is in, innermost first. While they are open,
/// all of their shapes can be seen and clicked, also where the outline leaves them out.
pub fn open(s: &Ink) -> Vec<&str> {
    let shown = s.shown();
    s.single()
        .into_iter()
        .flat_map(|id| shown.ancestry(id))
        .filter(|id| shown.node(id).is_some_and(Node::is_boolean))
        .collect()
}

/// The Combine section, for layers that can be combined or already are.
pub fn combine(s: &Ink, first: &Node) -> Option<El> {
    let shown = s.shown();
    let body = if s.selection.len() > 1 {
        vec![action_choices(
            s,
            "combine",
            &[
                (&icons::UNION, "union"),
                (&icons::SUBTRACT, "subtract"),
                (&icons::INTERSECT, "intersect"),
                (&icons::EXCLUDE, "exclude"),
            ],
        )]
    } else if let Some(operation) = first.boolean() {
        let id = s.single()?;
        let mut body = vec![choices(
            "operation",
            &OPERATIONS.map(|(_, glyph, label)| (glyph, label)),
            OPERATIONS.iter().position(|(own, ..)| *own == operation),
            |s, index| {
                let (operation, _, label) = OPERATIONS[index];
                change(s, label, |_| {
                    Some(patch([("shape", json!({ "boolean": operation }))]))
                });
            },
        )];
        if shown.item(id).is_some_and(ink_scene::Item::leaves_nothing) {
            body.push(note(
                "These shapes leave nothing to draw. Move them or choose another operation.",
            ));
        } else if !is_virtual(id) && !shown.is_instance(id) {
            body.push(button("outline", "Convert to path", edit::outline));
        }
        body
    } else {
        let around = shown.node(shown.parent(s.single()?)?)?;
        around.boolean()?;
        vec![note(&tf(
            "This shape is part of {0}, which draws its own fill, stroke and effects.",
            &[&around.name],
        ))]
    };
    Some(section("Combine", vec![], body))
}
