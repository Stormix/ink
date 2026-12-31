//! Pinned canvas actions and the complete tool picker share the command registry.

mod morph;
mod picker;
mod pictures;
pub(crate) use morph::Morph;
pub use morph::poll;

use rune::{El, Icon, Key, ScrollSpec, Side, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Placement, Popover};

use super::{
    Action, SEARCH, change,
    glyphs::{ICONS, NOTE, POLYGON},
    prefs, shortcut_label, t, tf,
};
use crate::{
    chat::place::{self, Dock, TOOL},
    icons,
    icons::icon,
    state::{Ink, Open, Tool},
    theme::kit,
    wet::{self, Pours as _},
    widgets::{Button, separator},
};

type Entry = (&'static str, &'static Icon, Option<Tool>);

const SELECT: Entry = ("tool-select", &icons::SELECT, Some(Tool::Select));
const SCALE: Entry = ("tool-scale", &icons::EXPAND, None);
const RECTANGLE: Entry = ("tool-rectangle", &icons::RECT, Some(Tool::Rectangle));
const ELLIPSE: Entry = ("tool-ellipse", &icons::ELLIPSE, Some(Tool::Ellipse));
const POLY: Entry = ("polygon", &POLYGON, Some(Tool::Polygon));
const PEN: Entry = ("tool-pen", &icons::PEN, Some(Tool::Pen));
const PENCIL: Entry = ("tool-pencil", &icons::PENCIL, Some(Tool::Pencil));
const NOTE_TOOL: Entry = ("note", &NOTE, Some(Tool::Note));
const PICTURE: Entry = ("place-image", &icons::IMAGE, None);

const DEFAULTS: &[Entry] = &[
    SELECT,
    ("tool-hand", &icons::HAND, Some(Tool::Hand)),
    ("tool-frame", &icons::FRAME, Some(Tool::Frame)),
    RECTANGLE,
    ELLIPSE,
    POLY,
    PEN,
    ("tool-text", &icons::TEXT, Some(Tool::Text)),
    NOTE_TOOL,
    PICTURE,
    ("comment", &icons::COMMENT, None),
    ("browser", &icons::BROWSER, None),
];

const EXTRA: &[Entry] = &[
    PENCIL,
    ("icons", &ICONS, None),
    ("prototype-links", &icons::LINK, None),
    ("play-prototype", &icons::PLAY, None),
    ("palette", &SEARCH, None),
    ("design-system", &icons::COMPONENT, None),
    ("fonts", &icons::FONTS, None),
    ("scripts", &icons::AGENT, None),
    ("interchange", &icons::IMPORT, None),
];

pub(super) fn glyph(id: &str) -> Option<&'static Icon> {
    DEFAULTS
        .iter()
        .chain(EXTRA)
        .find(|entry| entry.0 == id)
        .map(|entry| entry.1)
}

pub(super) fn defaults() -> Vec<String> {
    DEFAULTS.iter().map(|(id, ..)| (*id).into()).collect()
}

fn compact_pins(pins: &[String]) -> bool {
    crate::theme::ink().wet.is_some()
        && pins
            .iter()
            .map(String::as_str)
            .eq(DEFAULTS.iter().map(|entry| entry.0))
}

fn pinned(id: &str, pins: &[String], compact: bool) -> bool {
    if compact {
        return matches!(
            id,
            "tool-select"
                | "tool-hand"
                | "tool-frame"
                | "tool-rectangle"
                | "tool-pen"
                | "tool-text"
                | "place-image"
                | "note"
        );
    }
    pins.iter().any(|pin| pin == id)
}

pub fn pinned_count() -> usize {
    let pins = &prefs().toolbar;
    let compact = compact_pins(pins);
    DEFAULTS
        .iter()
        .chain(EXTRA)
        .filter(|entry| pinned(entry.0, pins, compact))
        .count()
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
        "tool-scale" => s.ext.canvas_tools.scaling && !crate::requests::commenting(s),
        _ => tool == Some(s.tool) && !crate::requests::commenting(s),
    }
}

fn tile(glyph: &'static Icon, selected: bool) -> El {
    let k = &*kit();
    let wet = crate::theme::ink().wet.is_some();
    let (width, height) = if wet {
        (32., place::WET_TOOL_HEIGHT)
    } else {
        (28., 28.)
    };
    let face = row()
        .size(width, height)
        .center()
        .group_press()
        .press_fill(k.c.pressed);
    let (face, color) = if selected {
        (
            face.fill(
                crate::theme::ink()
                    .wet
                    .map_or(k.c.layer_04, |ink| ink.chosen),
            ),
            k.c.text_base,
        )
    } else {
        (face.group_fill(k.c.surface_raised_hover), k.c.icon_base)
    };
    button()
        .size(
            if wet { width } else { TOOL },
            if wet { height } else { TOOL },
        )
        .shrink_by(0.)
        .center()
        .hover_group()
        .press_group()
        .child(face.child(icon(glyph, 16.).color(color).group_color(k.c.text_base)))
}

pub fn tools(s: &Ink, dock: &Dock, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let prefs = prefs();
    let pins = &prefs.toolbar;
    let compact = compact_pins(pins);
    let wet = crate::theme::ink().wet.is_some();
    let mut out = col()
        .key("tools")
        .size(dock.bounds.w, dock.bounds.h)
        .fill(k.c.layer_01)
        .hit()
        .on_background_press(|_: &mut Ink| {})
        .wheel_passes_below()
        .shrink_by(0.)
        .role("toolbar")
        .focus_group()
        .focus_group_memory(true)
        .label(t("Tools"));
    if wet {
        out = out.px(3.).py(3.).gap(1.);
    }
    let slot = |tile: El, index: usize| {
        if wet {
            tile.size(32., place::WET_TOOL_HEIGHT)
                .mt(if place::rail_break(index) { 8. } else { 0. })
        } else {
            tile
        }
    };
    let mut shown = 0;
    let mut selected = None;
    let mut overflow = 0;
    let mut hidden = None;
    for &entry in DEFAULTS.iter().chain(EXTRA) {
        let (id, glyph, tool) = match (wet, entry.0) {
            (true, "note") => PICTURE,
            (true, "place-image") => NOTE_TOOL,
            _ => entry,
        };
        let grouped =
            wet && id == RECTANGLE.0 && picker::has_shape(s) && !crate::requests::commenting(s);
        let active = active(s, id, tool) || grouped;
        let pinned = pinned(id, pins, compact);
        let glyph = if id == SELECT.0 && s.ext.canvas_tools.scaling {
            SCALE.1
        } else if wet && id == RECTANGLE.0 {
            picker::current_icon(s)
        } else {
            glyph
        };
        if shown == dock.count || !pinned {
            if pinned {
                overflow += 1;
            }
            if active && id != "prototype-links" && !(compact && picker::has_shape(s)) {
                hidden = Some(glyph);
            }
            continue;
        }
        let Some(action) = Action::find(id) else {
            continue;
        };
        let family_menu =
            wet && (id == PICTURE.0 || matches!(tool, Some(Tool::Rectangle | Tool::Frame)));
        let mut button = tile(glyph, active)
            .wheel_passes_below()
            .label(t(action.title))
            .help(t(action.title))
            .help_side(Side::Right)
            .help_keys(action.caps());
        if !family_menu {
            button = button.on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx));
        }
        // The panel bodies already use their action IDs as keys.
        button = match id {
            "design-system" | "fonts" | "scripts" | "interchange" => {
                button.key(format!("tools/panel/{id}"))
            }
            _ => button.key(id),
        };
        if tool.is_some() || matches!(id, "comment" | "prototype-links") {
            button = button.a11y_selected(active);
        }
        let button = match tool {
            _ if wet && id == PICTURE.0 => pictures::menu(s, button, layer),
            _ if family_menu => picker::menu(s, button, id, layer),
            Some(Tool::Select) => family(s, button, id, &[SELECT, SCALE], layer),
            Some(Tool::Pen | Tool::Pencil) => family(s, button, id, &[PEN, PENCIL], layer),
            Some(Tool::Rectangle | Tool::Ellipse | Tool::Polygon) => {
                family(s, button, id, &[RECTANGLE, ELLIPSE, POLY], layer)
            }
            _ => button,
        };
        if active {
            selected = Some(shown);
        }
        out = out.child(slot(button, shown));
        shown += 1;
    }
    if hidden.is_some() || s.open == Some(Open::MoreTools) {
        selected = Some(shown);
    }
    let out = out.child(slot(more(s, dock, hidden, overflow, layer), shown));
    k.elevate(
        wet::segments("tools", true, selected, out),
        &k.elevation.floating,
    )
}

static CORNER: Icon = Icon {
    name: "ink-tool-family",
    view: 4.,
    body: r#"<path fill="currentColor" d="M4 0V4H0Z"/>"#,
};

fn family(s: &Ink, button: El, id: &'static str, entries: &[Entry], layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(id));
    let show = move |s: &mut Ink, tx: &mut Tx| {
        s.open = Some(Open::Select(id));
        tx.focus(format!("tools/family/{id}"), tx.by_keys());
    };
    let trigger = button
        .child(if crate::theme::ink().wet.is_some() {
            crate::widgets::dot(k.c.icon_faint, 3.).absolute(26., 25.)
        } else {
            icon(&CORNER, 4.).absolute(25., 25.).color(k.c.icon_faint)
        })
        .help_row(t("Hold or press Right Arrow for related tools"))
        .on_long_press(move |s: &mut Ink, _, tx| show(s, tx))
        .on_secondary_press(move |s: &mut Ink, _, tx| show(s, tx))
        .on_key_preview(move |s: &mut Ink, e, tx| {
            if e.key != Key::Right || e.mods.cmd || e.mods.alt || e.mods.shift {
                return false;
            }
            show(s, tx);
            true
        });
    let mut popover = Popover::new(format!("tools/related/{id}"))
        .label(t("Related tools"))
        .trigger(trigger)
        .open(open)
        .focus_return_key(id)
        .placement(Placement::Right)
        .gutter(8.)
        .width(TOOL * entries.len() as f32)
        .padding(0.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        let mut group = row().role("toolbar").focus_group();
        let mut current = None;
        for &(name, glyph, tool) in entries {
            let Some(action) = Action::find(name) else {
                continue;
            };
            let selected =
                active(s, name, tool) && !(name == SELECT.0 && s.ext.canvas_tools.scaling);
            if selected {
                current = Some(group.children.len());
            }
            group = group.child(
                tile(glyph, selected)
                    .key(format!("tools/family/{name}"))
                    .a11y_selected(selected)
                    .label(t(action.title))
                    .help(t(action.title))
                    .help_keys(action.caps())
                    .on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx)),
            );
        }
        popover = popover.child(wet::segments(id, false, current, group));
    }
    popover.pour_right(k, layer).wheel_passes_below()
}

fn more(
    s: &Ink,
    dock: &Dock,
    hidden: Option<&'static Icon>,
    overflow: usize,
    layer: &mut Vec<El>,
) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::MoreTools);
    let label = t("More tools");
    const WIDE: f32 = 592.;
    const GAP: f32 = 8.;
    // Rune fits the popup beside its anchor and leaves 8 points at the window edge.
    let narrow = s.view.size[0] - dock.bounds.end() < WIDE + GAP + 8.;
    let search = crate::theme::ink().wet.is_some() && overflow == 0 && hidden.is_none();
    let toggle = move |s: &mut Ink, tx: &mut Tx| {
        s.open = (!open).then_some(Open::MoreTools);
        if !open {
            tx.focus("tools/run/tool-select", tx.by_keys());
        }
    };
    let trigger = tile(hidden.unwrap_or(&icons::MORE), hidden.is_some() || open)
        .key("more-tools")
        .wheel_passes_below()
        .label(label)
        .help(t("More tools and toolbar pins"))
        .help_side(Side::Right);
    let trigger = if search {
        trigger
            .label(t("Search commands"))
            .help(t("Search commands"))
            .help_row(t("Hold or press Right Arrow for related tools"))
            .on_press(|s: &mut Ink, tx: &mut Tx| Action::find("palette").unwrap().perform(s, tx))
            .on_secondary_press(move |s: &mut Ink, _, tx| toggle(s, tx))
            .on_long_press(move |s: &mut Ink, _, tx| toggle(s, tx))
            .on_key_preview(move |s: &mut Ink, e, tx| {
                if e.key != Key::Right {
                    return false;
                }
                toggle(s, tx);
                true
            })
    } else {
        trigger.on_press(toggle)
    };
    let mut picker = Popover::new("tools-menu")
        .label(label)
        .open(open)
        .trigger(trigger)
        .focus_return_key("more-tools")
        .placement(Placement::RightEnd)
        .gutter(GAP)
        .width(if narrow { 336. } else { WIDE })
        .padding(8.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        picker = picker.child(choices(s, overflow, narrow));
    }
    picker.pour_right(k, layer).wheel_passes_below()
}

fn choices(s: &Ink, overflow: usize, narrow: bool) -> El {
    let k = &*kit();
    let prefs = prefs();
    let mut columns = [Vec::new(), Vec::new()];
    let compact = compact_pins(&prefs.toolbar);
    let rows = (DEFAULTS.len() + EXTRA.len()).div_ceil(2);
    for (i, &(id, glyph, tool)) in DEFAULTS.iter().chain(EXTRA).enumerate() {
        let Some(action) = Action::find(id) else {
            continue;
        };
        let pinned = pinned(id, &prefs.toolbar, compact);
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
                    .px(8.)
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
            .shrink_by(0.)
            .items_center()
            .gap(2.)
            .child(wet::row(id, k.c.bg_base, color, choice))
            .child(pin(action, pinned));
        columns[i / rows].push(item);
    }
    let [left, right] = columns;
    let tools = if narrow {
        col()
            .key("tools/choices")
            .w_full()
            .h(rows as f32 * 32.)
            .scroll(ScrollSpec::default())
            .children(left)
            .children(right)
    } else {
        row()
            .w_full()
            .gap(8.)
            .child(col().w(0.).grow(1.).children(left))
            .child(separator().mx(0.).h_full())
            .child(col().w(0.).grow(1.).children(right))
    };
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
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M14 3L21 10M15 4L9 9L5 9L15 19L15 15L20 9M10 14L3 21"/>"#,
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
    let button = k
        .interactive(button)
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
                if compact_pins(&p.toolbar) {
                    p.toolbar.retain(|pin| self::pinned(pin, &[], true));
                }
                if pinned {
                    p.toolbar.retain(|pin| pin != id);
                } else {
                    p.toolbar.push(id.to_owned());
                }
            })
        })
        .child(icon(&PIN, 16.).color(color));
    wet::wet(id, wet::From::Foot, k.c.bg_base, color, button)
}
