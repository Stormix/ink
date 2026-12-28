//! What the selected layers' color codes are for: sRGB or Display P3.

use std::sync::OnceLock;

use ink_model::{ColorSpace, Patch};
use rune::El;
use serde_json::json;

use super::{act, paints::note};
use crate::{
    settings::{prefs, t},
    state::Ink,
    widgets::{folded_section, section, select},
};

const SPACES: [(&str, &str); 2] = [("srgb", "sRGB"), ("display_p3", "Display P3")];

fn name(space: Option<ColorSpace>) -> &'static str {
    match space {
        None => "srgb",
        Some(ColorSpace::DisplayP3) => "display_p3",
    }
}

/// Whether windows ask for a surface past sRGB. A surface can't change its kind, so this keeps the
/// preference Ink started with.
pub fn is_wide_window() -> bool {
    static WIDE: OnceLock<bool> = OnceLock::new();
    *WIDE.get_or_init(|| prefs().wide_colour)
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> El {
    let shown = s.shown();
    let nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let spaces: Vec<_> = nodes.map(|node| node.appearance.color_space).collect();
    let first = spaces.first().copied().flatten();
    let shared = spaces.iter().all(|space| *space == first);
    let mut body = vec![select(
        s,
        layer,
        "color-space",
        "",
        &SPACES,
        shared.then(|| name(first)),
        |s, picked, _| {
            let space =
                (picked == name(Some(ColorSpace::DisplayP3))).then_some(ColorSpace::DisplayP3);
            act(s, "Change colour space", |s, ids| {
                let changed = |id: &&String| {
                    let node = s.committed().node(id);
                    node.is_some_and(|node| node.appearance.color_space != space)
                };
                let set = |id: &String| {
                    let look = json!({ "color_space": space });
                    s.set(id, Patch::from_iter([("appearance".to_owned(), look)]))
                };
                ids.iter().filter(changed).flat_map(set).collect()
            });
        },
    )];
    if shared && first.is_some() {
        body.push(note(t(if is_wide_window() {
            "Shown in P3 as far as this screen allows."
        } else {
            "This window shows sRGB. PNG, JPEG and WebP exports keep P3."
        })));
    }
    if spaces.iter().all(Option::is_none) {
        folded_section("color-space", "Colour space", body)
    } else {
        section("Colour space", vec![], body)
    }
}
