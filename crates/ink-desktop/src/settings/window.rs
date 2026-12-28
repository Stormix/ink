//! The settings window: its sections on the left and the rows of one of them on the right.

use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog};

use super::{
    Action, Panel, Section, about, close, open, preferences, providers, shortcut_label, t, tf, tn,
    voice,
};
use crate::{
    icons::{self, icon},
    state::Ink,
    theme::{ink, kit, space},
    widgets::{PANEL_HEADER, mini, search_input, search_shell},
};

pub(super) const SEARCH: &str = "settings/search";
const HEIGHT: f32 = 620.;
const SECTIONS: f32 = 208.;
/// The window is too narrow for the sections' names.
const NARROW: f32 = 720.;

fn clear_search(s: &mut Ink, tx: &mut Tx) {
    s.ext.settings.search = TextEdit::new("");
    tx.focus(SEARCH, false);
}

fn search(s: &Ink) -> El {
    let state = &s.ext.settings;
    let input = search_input(&state.search, SEARCH, t("Search settings"))
        .on_edit(|s: &mut Ink| &mut s.ext.settings.search)
        .on_input_change(|s: &mut Ink, tx| {
            s.ext.settings.scrolled = false;
            tx.scroll_to_instant("settings/rows/search", 0., 0.);
        });
    let clear = (!state.search.text.is_empty())
        .then(|| mini("settings/search/clear".into(), &icons::CLOSE, "Clear search", clear_search));
    search_shell(input).children(clear)
}

fn section_row(section: Section, on: bool, narrow: bool) -> El {
    let k = &*kit();
    let tokens = ink();
    let (font, color, tint) = if on {
        (k.ty.ui_medium, tokens.on_row, tokens.on_row)
    } else {
        (k.ty.ui, k.c.text_muted, k.c.icon_muted)
    };
    let title = t(section.title());
    let mut choice = row()
        .key(format!("settings/section/{}", section.id()))
        .h(space::BAR)
        .shrink_by(0.)
        .items_center()
        .gap(space::ROW)
        .radius(k.radius.sm)
        .role("tab")
        .label(title)
        .a11y_selected(on);
    if on {
        choice = choice.fill(tokens.row);
    }
    let choice = k
        .interactive(choice)
        .on_press(move |s: &mut Ink, tx: &mut Tx| open(s, Panel::Settings(section), tx))
        .child(icon(section.glyph(), 16.).color(tint));
    if narrow {
        choice.w(space::BAR).center().help(title)
    } else {
        choice
            .w_full()
            .px(space::ROW)
            .child(text(title).font(font).color(color).truncate())
    }
}

fn sections(s: &Ink, shown: Option<Section>, narrow: bool) -> El {
    let k = &*kit();
    let width = if narrow {
        space::BAR + 2. * space::ROW
    } else {
        SECTIONS
    };
    let find = if narrow {
        mini(
            "settings/find".into(),
            &icons::SEARCH,
            "Search commands",
            |s, tx| open(s, Panel::Palette, tx),
        )
        .size(space::BAR, space::BAR)
    } else {
        search(s)
    };
    let mut list = col()
        .key("settings/sections")
        .w(width)
        .h_full()
        .shrink_by(0.)
        .px(space::ROW)
        .py(space::ROW)
        .gap(space::HAIR)
        .fill(k.c.bg_base)
        .role("tablist")
        .label(t("Settings"))
        .child(find)
        .child(el().h(space::TIGHT).shrink_by(0.));
    for (at, group) in Section::GROUPS.iter().enumerate() {
        if at > 0 {
            list = list.child(
                row()
                    .w_full()
                    .h(13.)
                    .shrink_by(0.)
                    .items_center()
                    .child(el().w_full().h(1.).fill(k.c.border_base)),
            );
        }
        for section in *group {
            list = list.child(section_row(*section, shown == Some(*section), narrow));
        }
    }
    list
}

fn header(title: &str, count: Option<String>, trailing: Option<El>, scrolled: bool) -> El {
    let k = &*kit();
    let edge = if scrolled { 1. } else { 0. };
    row()
        .w_full()
        .h(PANEL_HEADER)
        .shrink_by(0.)
        .pl(space::EDGE)
        .pr(14.)
        .gap(space::ROW)
        .items_center()
        .border_sides([0., 0., edge, 0.], k.c.border_base)
        .child(text(title).font(ink().title).color(k.c.text_base))
        .children(count.map(|count| text(count).font(k.ty.ui).color(k.c.text_muted)))
        .child(el().grow(1.))
        .children(trailing)
        .child(mini(
            "settings/close".into(),
            &icons::CLOSE,
            "Close",
            |s, _| close(s),
        ))
}

/// A way back to the defaults, while a section has a setting that differs.
fn reset(section: Section) -> Option<El> {
    preferences::is_changed(section).then(|| {
        Button::new(t("Reset section"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut Ink| preferences::reset(s, section))
            .build(&kit())
            .key("settings/reset")
    })
}

pub(super) fn build(s: &Ink, section: Section, layer: &mut Vec<El>) {
    // One provider or one word is edited in a window of its own, then Settings comes back.
    if (section == Section::Agents && providers::form_dialog(s, layer))
        || (section == Section::Voice && voice::form_dialog(s, layer))
    {
        return;
    }
    let k = &*kit();
    let state = &s.ext.settings;
    let width = (s.view.size[0] - 48.).clamp(440., space::DIALOG_LARGE);
    let height = (s.view.size[1] - 72.).clamp(320., HEIGHT);
    let narrow = width < NARROW;
    let query = state.search.text.trim();
    let mut popups = Vec::new();
    let (shown, id, title, count, trailing, rows) = if query.is_empty() || narrow {
        let rows = preferences::rows(s, section, &mut popups);
        let rows: Vec<El> = rows.into_iter().map(|row| row.el).collect();
        let trailing = match section {
            Section::News => about::all_releases(),
            _ => reset(section),
        };
        let title = t(section.title());
        (Some(section), section.id(), title, None, trailing, rows)
    } else {
        let (count, mut rows) = preferences::search(s, query, &mut popups);
        if rows.is_empty() {
            rows.push(
                text(tf(
                    "No setting matches. Try {0} for commands.",
                    &[&shortcut_label(Action::binding("palette"))],
                ))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap()
                    .pt(space::ROW),
            );
        }
        let count = tn(count, "{0} setting", "{0} settings");
        (None, "search", t("Results"), Some(count), None, rows)
    };
    let list = col()
        .key(format!("settings/rows/{id}"))
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(space::GROUP)
        .on_scroll_offset_state(|s: &mut Ink, at, tx| {
            let scrolled = at.offset[1] > 0.5;
            if s.ext.settings.scrolled == scrolled {
                tx.live_only();
            }
            s.ext.settings.scrolled = scrolled;
        })
        .child(
            col()
                .w_full()
                .px(space::EDGE)
                .pb(space::EDGE)
                .children(preferences::failure())
                .children(rows),
        );
    let main = col()
        .grow(1.)
        .min_w(0.)
        .h_full()
        .child(header(title, count, trailing, state.scrolled))
        .child(k.scroll_bar(list));
    let frame = row()
        .w_full()
        .h(height)
        .clip_rounded(k.radius.xl)
        .child(sections(s, shown, narrow))
        .child(el().w(1.).h_full().shrink_by(0.).fill(k.c.border_base))
        .child(main);
    Dialog::new("settings", t("Settings"))
        .open(true)
        .width(width)
        .height(height)
        .header(false)
        .body_padded(false)
        .child(frame)
        .on_close(close)
        .build(k, layer);
    layer.extend(popups);
}
