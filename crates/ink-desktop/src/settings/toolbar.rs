//! The canvas tools, drawn from the action list so their names and keys agree everywhere.

use rune::{El, Icon};

use super::{
    SEARCH,
    actions::{self, caps, perform},
    glyphs::{ICONS, NOTE, POLYGON},
    t,
};
use crate::{
    icons,
    state::{Ink, Tool},
    widgets::{bar, separator, tool_button},
};

const TOOLS: [(&str, &Icon, Option<Tool>); 11] = [
    ("tool-select", &icons::SELECT, Some(Tool::Select)),
    ("tool-hand", &icons::HAND, Some(Tool::Hand)),
    ("tool-frame", &icons::FRAME, Some(Tool::Frame)),
    ("tool-rectangle", &icons::RECT, Some(Tool::Rectangle)),
    ("tool-ellipse", &icons::ELLIPSE, Some(Tool::Ellipse)),
    ("polygon", &POLYGON, Some(Tool::Polygon)),
    ("tool-pen", &icons::PEN, Some(Tool::Pen)),
    ("tool-text", &icons::TEXT, Some(Tool::Text)),
    ("note", &NOTE, Some(Tool::Note)),
    ("icons", &ICONS, None),
    ("place-image", &icons::IMAGE, None),
];

pub fn tools(s: &Ink, _: &mut Vec<El>) -> El {
    let mut out = bar("tools").shrink_by(0.).role("toolbar").label(t("Tools"));
    let palette = std::iter::once(("palette", &SEARCH, None));
    for (id, glyph, tool) in TOOLS.into_iter().chain(palette) {
        let Some(action) = actions::all().find(|action| action.id == id) else {
            continue;
        };
        if id == "palette" {
            out = out.child(separator());
        }
        let keys = action.shortcut().map(caps).unwrap_or_default();
        out = out.child(tool_button(
            action.id,
            glyph,
            action.title,
            &keys,
            tool == Some(s.tool),
            move |s, tx| perform(s, action, tx),
        ));
    }
    out
}
