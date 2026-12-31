//! Full-window Settings. The section commands also reach the nested Canvas and About pages.

pub(super) mod activity;
pub(super) use activity::Activity;

use crate::widgets::Button;
use rune::{El, Key, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, SegmentedControl};

use super::{
    Panel, Section, about, close, open, preferences, prefs, providers, t, tf, themes, tn, voice,
};
use crate::{
    icons::{self, icon},
    state::Ink,
    theme::{ink, kit, space},
    widgets::{bar, mini, search_input, search_shell, tool_button},
};

pub(super) const SEARCH: &str = "settings/search";
const WET_SECTIONS: [Section; 7] = [
    Section::Canvas,
    Section::Files,
    Section::Agents,
    Section::Voice,
    Section::Shortcuts,
    Section::Appearance,
    Section::About,
];
const SECTIONS: [Section; 6] = [
    Section::Appearance,
    Section::Files,
    Section::Agents,
    Section::Voice,
    Section::Shortcuts,
    Section::About,
];
const ABOUT: [Section; 3] = [Section::About, Section::Updates, Section::News];

fn category(section: Section) -> Section {
    match section {
        Section::Canvas if ink().wet.is_none() => Section::Appearance,
        Section::Updates | Section::News => Section::About,
        other => other,
    }
}

pub(super) fn narrow(s: &Ink) -> bool {
    s.view.size[0] < 968.
}

fn icons_only(s: &Ink) -> bool {
    narrow(s) || s.ext.settings.sidebar_collapsed
}

fn dimensions(s: &Ink) -> (f32, f32) {
    if icons_only(s) {
        (56., 24.)
    } else if ink().wet.is_some() && s.view.size[0] > 1264. {
        (264., 52.)
    } else {
        (264., 36.)
    }
}

pub(super) fn content_width(s: &Ink) -> f32 {
    let (sidebar, inset) = dimensions(s);
    let width = (s.view.size[0] - sidebar - inset * 2.).max(0.);
    if ink().wet.is_some() {
        width.min(1072.)
    } else {
        width
    }
}

fn back(s: &mut Ink, tx: &mut Tx) {
    let state = &mut s.ext.settings;
    if !state.search.text.is_empty() || state.finding {
        state.search = TextEdit::new("");
        state.finding = false;
        tx.blur();
    } else if state.colors_open {
        state.colors_open = false;
    } else if state.section == Section::Canvas && ink().wet.is_none() {
        open(s, Panel::Settings(Section::Appearance), tx);
    } else if state.section == Section::Shortcuts && !state.query.text.is_empty() {
        state.query = TextEdit::new("");
    } else if !(state.section == Section::Agents && providers::back(s)
        || s.ext.settings.section == Section::Voice && voice::back(s))
    {
        close(s);
    }
}

fn clear_search(s: &mut Ink, tx: &mut Tx) {
    s.ext.settings.search = TextEdit::new("");
    tx.focus(SEARCH, false);
}

fn search(s: &Ink) -> El {
    let state = &s.ext.settings;
    let input = search_input(&state.search, SEARCH, t("Find a setting"))
        .on_edit(|s: &mut Ink| &mut s.ext.settings.search)
        .on_input_change(|_: &mut Ink, tx| tx.scroll_to_instant("settings/rows/search", 0., 0.))
        .on_input_key(|s: &mut Ink, e, tx| match e.key {
            Key::Escape => {
                back(s, tx);
                true
            }
            Key::Enter => {
                let query = s.ext.settings.search.text.trim();
                if !query.is_empty() {
                    let results = preferences::search(s, query, &mut Vec::new());
                    if let Some(first) = results.first {
                        open(s, Panel::Settings(first), tx);
                        s.ext.settings.colors_open = results.colors;
                    }
                }
                true
            }
            _ => false,
        });
    let clear = (!state.search.text.is_empty()).then(|| {
        mini(
            "settings/search/clear".into(),
            &icons::CLOSE,
            "Clear search",
            clear_search,
        )
    });
    search_shell(input)
        .key("settings/search-field")
        .h(28.)
        .children(clear)
}

fn section_row(section: Section, on: bool, narrow: bool) -> El {
    let k = &*kit();
    let tokens = ink();
    let title = t(if section == Section::Appearance {
        if tokens.wet.is_some() {
            "Look"
        } else {
            "Look and canvas"
        }
    } else {
        section.title()
    });
    let key = format!("settings/section/{}", section.id());
    let wet = tokens.wet.is_some();
    let mut choice = row()
        .key(key.clone())
        .h(if narrow {
            40.
        } else if wet {
            32.
        } else {
            29.
        })
        .w_full()
        .shrink_by(0.)
        .items_center()
        .gap(if wet { 9. } else { 10. })
        .role("tab")
        .label(title)
        .focusable(true)
        .press_on_return()
        .a11y_selected(on);
    if on {
        choice = choice.fill(tokens.row);
    }
    let color = if on { tokens.on_row } else { k.c.text_weak };
    let choice = k
        .interactive(choice)
        .focus_ring(1., 0., k.c.border_focus)
        .on_press(move |s: &mut Ink, tx: &mut Tx| open(s, Panel::Settings(section), tx))
        .child(icon(section.glyph(), if wet { 16. } else { 14. }).color(color));
    let choice = if narrow {
        choice.center().help(title)
    } else {
        choice.px(if wet { 10. } else { space::ROW }).child(
            text(title)
                .font(if on && !wet { k.ty.ui_medium } else { k.ty.ui })
                .color(color)
                .truncate(),
        )
    };
    if wet {
        let base = if on { tokens.row } else { k.c.bg_base };
        crate::wet::quiet(key, crate::wet::From::Left, base, choice)
    } else {
        choice
    }
}

fn corner(s: &Ink) -> El {
    let panel = tool_button(
        "settings/toggle-sidebar",
        &icons::PANEL_LEFT,
        "Show or hide section names",
        &[],
        false,
        |s, _| {
            let state = &mut s.ext.settings;
            state.sidebar_collapsed = !state.sidebar_collapsed;
            state.finding = false;
        },
    )
    .size(34., 32.);
    let menu = kit()
        .interactive(row().key("settings/menu").size(34., 32.).center())
        .role("button")
        .label(t("Menu"))
        .help(t("Menu"))
        .focusable(true)
        .press_on_return()
        .focus_ring(1., 0., kit().c.border_focus)
        .on_press(|s: &mut Ink, _: &mut Tx| {
            close(s);
            s.open = Some(crate::state::Open::Main);
        })
        .child(crate::brand::document_mark(s, 20.));
    bar("settings/corner")
        .absolute(s.window_controls.get()[0] + 8., 8.)
        .size(68., 32.)
        .child(panel)
        .child(menu)
}

fn sections(s: &Ink, shown: Option<Section>, popups: &mut Vec<El>) -> El {
    let k = &*kit();
    let small = icons_only(s);
    let wet = ink().wet.is_some();
    let composer = super::with_composer(s);
    let mut sidebar = col()
        .key("settings/sidebar")
        .w(dimensions(s).0)
        .h_full()
        .shrink_by(0.)
        .px(space::ROW)
        .pt(if narrow(s) {
            12. + if s.window_controls.get()[0] > 0. {
                40.
            } else {
                0.
            }
        } else if wet {
            50.
        } else {
            52.
        })
        .pb(if composer { 0. } else { 26. })
        .fill(k.c.bg_base)
        .border_sides([0., 1., 0., 0.], k.c.border_muted);
    let leave = mini("settings/close".into(), &icons::CHEVRON_LEFT, "Back", back).size(28., 28.);
    if small {
        sidebar = sidebar.items_center().child(leave).child(
            mini(
                "settings/find".into(),
                &icons::SEARCH,
                "Find a setting",
                |s, tx| {
                    s.ext.settings.finding = true;
                    tx.focus(SEARCH, false);
                },
            )
            .size(28., 28.)
            .mt(14.)
            .mb(18.),
        );
    } else {
        sidebar = sidebar
            .child(
                row()
                    .items_center()
                    .gap(if wet { 5. } else { 2. })
                    .child(leave)
                    .child(text(t("Settings")).font(k.ty.ui_medium)),
            )
            .child(el().px(8.).mt(12.).mb(12.).child(search(s)));
    }
    let sections: &[Section] = if wet { &WET_SECTIONS } else { &SECTIONS };
    let list = col()
        .key("settings/sections")
        .w_full()
        .role("tablist")
        .label(t("Settings"))
        .children(
            sections
                .iter()
                .copied()
                .map(|section| section_row(section, shown == Some(section), small)),
        );
    sidebar = sidebar.child(list);
    if !small {
        let failed = prefs::failure().is_some();
        let saving = prefs::saving();
        let status = if failed {
            "Couldn’t save settings"
        } else if saving {
            "Saving…"
        } else {
            "Saved"
        };
        let mut line = row().role("status").items_center().gap(8.).h(16.);
        if failed || !saving {
            line = line.child(
                icon(if failed { &icons::ALERT } else { &icons::CHECK }, 14.).color(k.c.icon_base),
            );
        }
        let version = Button::new(format!("Ink {}", env!("CARGO_PKG_VERSION")))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut Ink, tx: &mut Tx| open(s, Panel::Settings(Section::About), tx))
            .build(k)
            .key("settings/version")
            .px(8.)
            .h(22.);
        sidebar = sidebar.child(el().grow(1.));
        if !composer || failed || saving {
            sidebar = sidebar.child(
                line.ml(8.)
                    .child(text(t(status)).font(k.ty.ui).color(k.c.text_muted)),
            );
        }
        if composer {
            sidebar = sidebar.child(col().mx(-space::ROW).child(crate::chat::message_box(
                s,
                popups,
                dimensions(s).0,
                s.view.size[1],
            )));
        } else {
            sidebar = sidebar.child(row().mt(10.).child(version));
        }
    }
    sidebar
}

fn reset(section: Section) -> Option<El> {
    if section == Section::Shortcuts {
        return super::shortcuts::reset_button();
    }
    preferences::is_changed(section).then(|| {
        let label = if section == Section::Appearance {
            "Reset look"
        } else {
            "Reset section"
        };
        Button::new(t(label))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut Ink| preferences::reset(s, section))
            .build(&kit())
            .key("settings/reset")
    })
}

fn about_tabs(section: Section) -> El {
    let at = ABOUT.iter().position(|&s| s == section);
    let tabs = SegmentedControl::new(&[t("About Ink"), t("Updates"), t("What’s new")], at)
        .key("settings/about-tabs")
        .label(t("About"))
        .on_pick(|s: &mut Ink, i, tx| open(s, Panel::Settings(ABOUT[i]), tx))
        .build(&kit());
    row().w_full().h(28.).mb(34.).child(tabs.w(378.))
}

pub(super) fn build(s: &Ink, section: Section, layer: &mut Vec<El>) {
    let k = &*kit();
    let state = &s.ext.settings;
    let small = narrow(s);
    let wet = ink().wet.is_some();
    let query = state.search.text.trim();
    let mut popups = Vec::new();
    let mut trailing = vec![];
    let mut detail = None;
    let mut gap = 30.;
    let (id, title, rows) = if !query.is_empty() {
        let results = preferences::search(s, query, &mut popups);
        let mut rows = results.rows;
        if results.count == 0 {
            rows.push(
                text(tf("No settings match “{0}”", &[query]))
                    .font(ink().title)
                    .wrap()
                    .mt(26.),
            );
            rows.push(row().mt(16.).child(preferences::action(
                "settings/clear-results",
                "Clear search",
                None,
                clear_search,
            )));
        } else {
            detail = Some(tn(results.count, "{0} match", "{0} matches"));
        }
        ("search", "Search results", rows)
    } else if state.colors_open {
        trailing.push(themes::import_button(s));
        ("colors", "Other colors", themes::rows(s))
    } else {
        let mut rows = Vec::new();
        trailing.extend(reset(section));
        let title = if section == Section::Appearance {
            gap = if small { 24. } else { 16. };
            detail = Some(t("Your designs keep their own colors").to_owned());
            if !small {
                trailing.push(themes::other_colors());
            }
            rows.push(preferences::look(s, small, &mut popups));
            "Look"
        } else if wet && section == Section::Canvas {
            detail = Some(
                t("Every picture works. Drag things, then switch them off and feel the difference")
                    .to_owned(),
            );
            rows.push(preferences::interactive_canvas(s, &mut popups));
            "Canvas"
        } else {
            if wet {
                detail = match section {
                    Section::Files => Some(t("Where your work goes").to_owned()),
                    Section::Agents => Some(t("How far you let each one in").to_owned()),
                    Section::Voice => Some(t("Talk instead of typing").to_owned()),
                    Section::Shortcuts => Some(t("Press any key to see what it does").to_owned()),
                    _ => None,
                };
            }
            if ABOUT.contains(&section) {
                rows.push(about_tabs(section));
            }
            if section == Section::News {
                trailing.extend(about::all_releases());
            }
            rows.extend(
                preferences::rows(s, section, &mut popups)
                    .into_iter()
                    .map(|row| row.el),
            );
            if ABOUT.contains(&section) {
                "About"
            } else {
                section.title()
            }
        };
        (section.id(), title, rows)
    };
    let subtitle = if wet { detail.take() } else { None };
    let header = row()
        .w_full()
        .items_center()
        .gap(12.)
        .min_h(32.)
        .mb(if subtitle.is_some() { 4. } else { gap })
        .child(text(t(title)).font(ink().display).color(k.c.text_base))
        .children(detail.map(|d| {
            text(d)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .ml(10.)
                .mt(10.)
                .truncate()
                .min_w(0.)
        }))
        .child(el().grow(1.))
        .children(trailing);
    let mut content = col()
        .w_full()
        .px(dimensions(s).1)
        .pb(24.)
        .child(header)
        .children(subtitle.map(|line| {
            text(line)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .mb(20.)
        }))
        .children(rows)
        .children(preferences::failure());
    if wet {
        content = content.max_w(content_width(s) + 2. * dimensions(s).1);
    }
    let list = col()
        .key(format!("settings/rows/{id}"))
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .scroll_margin(space::EDGE)
        .child(content);
    let mut main = col().grow(1.).min_w(0.).h_full().pt(if small {
        48.
    } else if wet {
        75.
    } else {
        64.
    });
    if icons_only(s) && (state.finding || !query.is_empty()) {
        main = main.child(el().px(24.).mb(16.).child(search(s)));
    }
    let shown = query.is_empty().then_some(category(section));
    let frame = row()
        .key("settings")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .role("dialog")
        .label(t("Settings"))
        .fill(if wet { ink().canvas } else { k.c.layer_01 })
        .color(k.c.text_base)
        .font(k.ty.ui)
        .child(sections(s, shown, &mut popups))
        .child(main.child(k.scroll_bar(list)))
        .child(el().h(40.).hit().window_drag().pin(
            Some(if small {
                dimensions(s).0
            } else {
                s.window_controls.get()[0] + 76.
            }),
            Some(0.),
            Some(s.window_controls.get()[1]),
            None,
        ))
        .children((!small).then(|| corner(s)))
        .children(super::with_tabs(s).then(|| crate::tabs::settings_strip(s)));
    let mut dialogs = Vec::new();
    match section {
        Section::Agents => {
            providers::form_dialog(s, &mut dialogs);
        }
        Section::Voice => {
            voice::form_dialog(s, &mut dialogs);
        }
        Section::Shortcuts => super::shortcuts::dialog(s, &mut dialogs),
        _ => {}
    }
    activity::dialog(s, &mut dialogs);
    if dialogs.is_empty() {
        layer.push(frame.modal_tx(false, back));
        layer.extend(popups);
    } else {
        layer.push(frame.inert());
        layer.extend(dialogs);
    }
}
