//! Pinned canvas actions and the complete tool picker share the command registry.

use std::f32::consts::FRAC_PI_2;

use rune::{El, Icon, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Placement, Popover};

use super::{
    Action, SEARCH, change,
    glyphs::{ICONS, NOTE, POLYGON},
    prefs, shortcut_label, t, tf,
};
use crate::{
    icons,
    state::{Ink, Open, Tool},
    theme::kit,
    widgets::{bar, separator},
};

type Entry = (&'static str, &'static Icon, Option<Tool>);

const DEFAULTS: &[Entry] = &[
    ("tool-select", &icons::SELECT, Some(Tool::Select)),
    ("tool-hand", &icons::HAND, Some(Tool::Hand)),
    ("tool-frame", &icons::FRAME, Some(Tool::Frame)),
    ("tool-rectangle", &icons::RECT, Some(Tool::Rectangle)),
    ("tool-ellipse", &icons::ELLIPSE, Some(Tool::Ellipse)),
    ("polygon", &POLYGON, Some(Tool::Polygon)),
    ("tool-pen", &icons::PEN, Some(Tool::Pen)),
    ("tool-text", &icons::TEXT, Some(Tool::Text)),
    ("note", &NOTE, Some(Tool::Note)),
    ("place-image", &icons::IMAGE, None),
    ("comment", &icons::COMMENT, None),
];

const EXTRA: &[Entry] = &[
    ("icons", &ICONS, None),
    ("browser", &icons::BROWSER, None),
    ("prototype-links", &crate::prototype::LINK, None),
    ("play-prototype", &crate::prototype::PLAY, None),
    ("palette", &SEARCH, None),
    ("design-system", &icons::COMPONENT, None),
    ("fonts", &icons::FONTS, None),
    ("scripts", &icons::AGENT, None),
    ("interchange", &icons::IMPORT, None),
];

pub(super) fn defaults() -> Vec<String> {
    DEFAULTS.iter().map(|(id, ..)| (*id).into()).collect()
}

const BUTTON: f32 = 36.;
const PADDING: f32 = 7.;
const GAP: f32 = 4.;
const MIN_STEP: f32 = 35.;
const BASE: f32 = PADDING * 2. + BUTTON;

pub fn min_width() -> f32 {
    BASE + MIN_STEP * prefs().toolbar.len() as f32
}

fn button() -> El {
    let k = &*kit();
    row()
        .role("button")
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 0., k.c.border_focus)
}

fn active(s: &Ink, id: &str, tool: Option<Tool>) -> bool {
    match id {
        "prototype-links" => crate::prototype::links_shown(s),
        "comment" => crate::requests::commenting(s),
        _ => tool == Some(s.tool) && !crate::requests::commenting(s),
    }
}

pub fn tools(s: &Ink, available: f32, layer: &mut Vec<El>) -> (El, f32) {
    let k = &*kit();
    let prefs = prefs();
    let pins = &prefs.toolbar;
    let room = (available - BASE).max(0.);
    let count = pins.len().min((room / MIN_STEP) as usize);
    let step = (room / count.max(1) as f32)
        .clamp(MIN_STEP, BUTTON + GAP)
        .floor();
    let mut out = bar("tools")
        .px(PADDING)
        .gap(GAP)
        .shrink_by(0.)
        .role("toolbar")
        .label(t("Tools"));
    let mut shown = 0;
    let mut hidden = None;
    for &(id, glyph, tool) in DEFAULTS.iter().chain(EXTRA) {
        let active = active(s, id, tool);
        if shown == count || !pins.iter().any(|pin| pin == id) {
            if active && id != "prototype-links" {
                hidden = Some(glyph);
            }
            continue;
        }
        let Some(action) = Action::find(id) else {
            continue;
        };
        // The panel bodies already use their action IDs as keys.
        let button = match id {
            "design-system" | "fonts" | "scripts" | "interchange" => {
                button().key(format!("tools/panel/{id}"))
            }
            _ => button().key(id),
        };
        let mut button = button
            .size(step - GAP, BUTTON)
            .center()
            .radius(k.radius.md)
            .label(t(action.title))
            .help(t(action.title))
            .help_above()
            .help_keys(action.caps());
        if tool.is_some() || matches!(id, "comment" | "prototype-links") {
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
                .on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx))
                .child(icon(glyph, 20.).color(color)),
        );
        shown += 1;
    }
    let width = BASE + shown as f32 * step;
    let overflow = pins.len() - count;
    (out.child(more(s, hidden, overflow, layer)).w(width), width)
}

fn more(s: &Ink, hidden: Option<&'static Icon>, overflow: usize, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::MoreTools);
    let label = t("More tools");
    let mut trigger = button()
        .key("more-tools")
        .size(BUTTON, BUTTON)
        .center()
        .label(label)
        .help(t("More tools and toolbar pins"))
        .help_above()
        .radius(k.radius.md)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.open = (!open).then_some(Open::MoreTools);
            if !open {
                tx.focus("tools/run/tool-select", tx.by_keys());
            }
        });
    let color = if hidden.is_some() && !open {
        trigger = trigger.fill(k.c.bg_accent);
        k.c.submit_fg
    } else {
        k.c.text_base
    };
    let glyph = match hidden {
        Some(tool) => icon(tool, 18.),
        None => icon(&icons::MORE, 18.).rotate(FRAC_PI_2),
    };
    let trigger = k
        .overlay_state(trigger, rune_kit::State::Rest, open, true)
        .child(glyph.color(color));
    let mut picker = Popover::new("tools-menu")
        .label(label)
        .open(open)
        .trigger(trigger)
        .anchor_key("dock")
        .focus_return_key("more-tools")
        .placement(Placement::Top)
        .gutter(8.)
        .width(592.)
        .padding(8.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        picker = picker.child(choices(s, overflow));
    }
    picker.build(k, layer)
}

fn choices(s: &Ink, overflow: usize) -> El {
    let k = &*kit();
    let prefs = prefs();
    let mut columns = [Vec::new(), Vec::new()];
    let rows = (DEFAULTS.len() + EXTRA.len()).div_ceil(2);
    for (i, &(id, glyph, tool)) in DEFAULTS.iter().chain(EXTRA).enumerate() {
        let Some(action) = Action::find(id) else {
            continue;
        };
        let pinned = prefs.toolbar.iter().any(|pin| pin == id);
        let selected = active(s, id, tool);
        let color = if selected {
            k.c.text_accent
        } else {
            k.c.text_base
        };
        let choice = k
            .interactive(
                button()
                    .h(32.)
                    .grow(1.)
                    .items_center()
                    .px(9.)
                    .gap(8.)
                    .radius(k.radius.sm),
            )
            .key(format!("tools/run/{id}"))
            .label(t(action.title))
            .a11y_selected(selected)
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.open = None;
                action.perform(s, tx);
            })
            .child(icon(glyph, 16.).color(color))
            .child(text(t(action.title)).font(k.ty.ui_medium).color(color))
            .child(el().grow(1.))
            .children(action.shortcut().map(|keys| {
                text(shortcut_label(keys))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
            }));
        let item = row()
            .w_full()
            .items_center()
            .gap(2.)
            .child(choice)
            .child(pin(action, pinned));
        columns[i / rows].push(item);
    }
    let [left, right] = columns;
    let tools = row()
        .w_full()
        .gap(8.)
        .child(col().w(0.).grow(1.).children(left))
        .child(separator().mx(0.).h_full())
        .child(col().w(0.).grow(1.).children(right));
    let hint = if overflow == 0 {
        t("Pin to toolbar").to_owned()
    } else {
        super::tn(
            overflow,
            "{0} pinned tool in More",
            "{0} pinned tools in More",
        )
    };
    let footer = row()
        .w_full()
        .items_center()
        .pt(6.)
        .pl(8.)
        .gap(6.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(icon(&PIN, 16.).color(k.c.icon_muted))
        .child(text(hint).font(k.ty.small_medium).color(k.c.text_muted))
        .child(el().grow(1.))
        .child(
            Button::new(t("Restore defaults"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(|_: &mut Ink| change(|p| p.toolbar = defaults()))
                .build(k)
                .key("tools/restore"),
        );
    col()
        .w_full()
        .directional_focus()
        .gap(6.)
        .child(tools)
        .child(footer)
}

static PIN: Icon = Icon {
    name: "ink-toolbar-pin",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" d="M14 3L21 10M15 4L9 9L5 9L15 19L15 15L20 9M10 14L3 21"/>"#,
};

fn pin(action: &'static Action, pinned: bool) -> El {
    let k = &*kit();
    let id = action.id;
    let label = if pinned {
        "Unpin {0} from toolbar"
    } else {
        "Pin {0} to toolbar"
    };
    let mut button = button().size(30., 30.).center().radius(k.radius.sm);
    let color = if pinned {
        button = button.fill(k.c.bg_accent.alpha(0.12));
        k.c.text_accent
    } else {
        k.c.icon_muted
    };
    k.interactive(button)
        .key(format!("tools/pin/{id}"))
        .label(tf(label, &[t(action.title)]))
        .help(t(if pinned {
            "Unpin from toolbar"
        } else {
            "Pin to toolbar"
        }))
        .a11y_selected(pinned)
        .on_press(move |_: &mut Ink| {
            change(|p| {
                if pinned {
                    p.toolbar.retain(|pin| pin != id);
                } else {
                    p.toolbar.push(id.to_owned());
                }
            })
        })
        .child(icon(&PIN, 16.).color(color))
}
