//! The drawing dock and its less frequently used tools share the command registry.

use rune::{El, Icon, icon, row};
use rune_kit::{Menu, MenuItem, Placement};

use super::{
    Action, SEARCH,
    glyphs::{ICONS, NOTE, POLYGON},
    t,
};
use crate::{
    icons,
    state::{Ink, Open, Tool},
    theme::{kit, menu_kit},
    widgets::{bar, separator},
};

const TOOLS: [(&str, &Icon, Option<Tool>); 9] = [
    ("tool-select", &icons::SELECT, Some(Tool::Select)),
    ("tool-hand", &icons::HAND, Some(Tool::Hand)),
    ("tool-frame", &icons::FRAME, Some(Tool::Frame)),
    ("tool-rectangle", &icons::RECT, Some(Tool::Rectangle)),
    ("tool-ellipse", &icons::ELLIPSE, Some(Tool::Ellipse)),
    ("tool-pen", &icons::PEN, Some(Tool::Pen)),
    ("tool-text", &icons::TEXT, Some(Tool::Text)),
    ("place-image", &icons::IMAGE, None),
    ("ask-agent", &icons::MESSAGE, None),
];

/// The tool of the "More tools" menu that is in use.
fn extra(s: &Ink) -> Option<&'static Icon> {
    match s.tool {
        Tool::Polygon => Some(&POLYGON),
        Tool::Note => Some(&NOTE),
        _ => None,
    }
}

pub const WIDTH: f32 = 408.;

pub fn width(s: &Ink) -> f32 {
    if extra(s).is_some() {
        WIDTH + 16.
    } else {
        WIDTH
    }
}

pub fn tools(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let mut out = bar("tools")
        .px(7.)
        .shrink_by(0.)
        .role("toolbar")
        .label(t("Tools"));
    for (id, glyph, tool) in TOOLS {
        let Some(action) = Action::find(id) else {
            continue;
        };
        if id == "tool-frame" {
            out = out.child(separator().mx(5.).h(22.));
        } else if id == "ask-agent" {
            out = out.child(more(s, layer).ml(-1.));
        }
        let active = tool == Some(s.tool);
        let mut button = row()
            .key(id)
            .size(36., 36.)
            .center()
            .radius(k.radius.md)
            .role("button")
            .label(t(action.title))
            .help(t(action.title))
            .help_keys(action.caps());
        if tool.is_some() {
            button = button.a11y_selected(active);
        }
        let color = if active {
            button = button.fill(k.c.bg_accent);
            k.c.submit_fg
        } else {
            k.c.text_base
        };
        out = out.child(
            k.interactive(button)
                .on_press(move |s: &mut Ink, tx: &mut rune::Tx| action.perform(s, tx))
                .child(icon(glyph, 20.).color(color)),
        );
    }
    out.w(width(s))
}

fn more(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::MoreTools);
    let active = extra(s);
    let label = t("More tools");
    let mut trigger = row()
        .key("more-tools")
        .size(if active.is_some() { 36. } else { 20. }, 36.)
        .center()
        .role("button")
        .label(label)
        .help(label)
        .radius(k.radius.md);
    let color = if active.is_some() {
        trigger = trigger.fill(k.c.bg_accent);
        k.c.submit_fg
    } else {
        k.c.icon_muted
    };
    let trigger = k
        .overlay_state(trigger, rune_kit::State::Rest, open, true)
        .child(match active {
            Some(glyph) => icon(glyph, 20.).color(color),
            None => icon(&icons::CHEVRON_DOWN, 14.).color(color),
        });
    let mut menu = Menu::new("tools-menu")
        .label(label)
        .open(open)
        .trigger(trigger)
        .placement(Placement::TopEnd)
        .gutter(13.)
        .min_width(216.)
        .on_toggle(|s: &mut Ink| {
            s.open = (s.open != Some(Open::MoreTools)).then_some(Open::MoreTools)
        })
        .on_close(|s: &mut Ink| s.open = None);
    for (id, glyph) in [
        ("browser", &icons::BROWSER),
        ("polygon", &POLYGON),
        ("note", &NOTE),
        ("icons", &ICONS),
        ("prototype-links", &crate::prototype::LINK),
        ("play-prototype", &crate::prototype::PLAY),
        ("palette", &SEARCH),
    ] {
        if let Some(action) = Action::find(id) {
            let mut item = action.menu_item(action.title).icon(glyph);
            if id == "prototype-links" {
                item = item.checked(crate::prototype::links_shown(s));
            }
            menu = menu.item(item);
        }
    }
    menu.separator()
        .item(
            MenuItem::new(t("Tools and agents"))
                .icon(&icons::LAYOUT_NONE)
                .on_select(crate::extensions::open_tools),
        )
        .build(&menu_kit(), layer)
}
