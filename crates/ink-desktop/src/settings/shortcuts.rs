//! The shortcut reference, made from the action list.

mod editor;
mod keyboard;
pub(super) use editor::{Editor, dialog, reset_button};
pub(super) use keyboard::initial_focus;
pub(crate) use keyboard::{capture, shortcut_modifiers};

use crate::wet::Pours;
use rune::{El, Tx, col, row, text};
use rune_kit::{ControlSize, search::Fold};

use super::{
    actions::{self, Action, GESTURES, Group, caps, shortcut_label},
    preferences::{dropdown, heading},
    prefs::{Keymap, Prefs, prefs},
    t, tf,
};
use crate::{
    icons,
    state::Ink,
    theme::{self, ink, kit},
    widgets::{keyboard_button, mini, search_input, search_shell},
};

pub const INPUT: &str = "shortcuts/query";

const PRESETS: &[(Keymap, &str)] = &[
    (Keymap::Ink, "Ink"),
    (Keymap::Figma, "Figma"),
    (Keymap::Illustrator, "Adobe Illustrator"),
    (Keymap::Photoshop, "Adobe Photoshop"),
    (Keymap::Pencil, "Pencil"),
];

pub(crate) fn preset_picker(s: &Ink, popups: &mut Vec<El>) -> El {
    let k = &*kit();
    let title = "Shortcut preset";
    let menu = dropdown(title, PRESETS, |p| p.keymap, |p, value| p.keymap = value)
        .control_size(ControlSize::Large)
        .open_state(&s.ext.settings.preset, |s: &mut Ink| {
            &mut s.ext.settings.preset
        })
        .pour(&theme::menu_kit(), popups);
    let key = |id| {
        Action::find(id)
            .and_then(Action::shortcut)
            .map(shortcut_label)
            .unwrap_or_else(|| "—".into())
    };
    let example = tf(
        "Frame {0}    Rectangle {1}    Ellipse {2}",
        &[
            &key("tool-frame"),
            &key("tool-rectangle"),
            &key("tool-ellipse"),
        ],
    );
    row()
        .key("shortcuts/preset")
        .w_full()
        .max_w(480.)
        .min_h(44.)
        .gap(12.)
        .items_center()
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .gap(4.)
                .child(text(t(title)).font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(example).font(k.ty.ui).color(k.c.text_muted).wrap()),
        )
        .child(menu.shrink_by(0.))
}

struct Entry<'a> {
    title: &'static str,
    keys: &'a str,
    action: Option<&'static Action>,
}

fn groups<'a>(query: &str, p: &'a Prefs) -> Vec<(Group, Vec<Entry<'a>>)> {
    let fold = Fold::default();
    let words: Vec<&str> = query.split_whitespace().collect();
    let wanted = |group: Group, title: &str, english: &str, keys: &str| {
        let named = keys
            .split_whitespace()
            .map(|key| actions::shortcut_label(key.trim_start_matches('~')))
            .collect::<Vec<_>>()
            .join(" ");
        let places = [title, english, keys, &named, group.title()];
        words
            .iter()
            .all(|word| places.iter().any(|place| fold.contains(place, word)))
    };
    Group::ALL
        .into_iter()
        .filter_map(|group| {
            let commands = actions::all().filter(|a| a.group == group).map(|a| Entry {
                title: a.title,
                keys: a.bindings(p),
                action: a.editable().then_some(a),
            });
            let gestures = GESTURES
                .iter()
                .filter(|(of, _, keys)| *of == group && !keys.is_empty())
                .map(|(_, title, keys)| Entry {
                    title,
                    keys,
                    action: None,
                });
            let rows: Vec<_> = commands
                .chain(gestures)
                .filter(|e| wanted(group, t(e.title), e.title, e.keys))
                .collect();
            (!rows.is_empty()).then_some((group, rows))
        })
        .collect()
}

/// The search field and every group that matches it.
pub(super) fn rows(s: &Ink, popups: &mut Vec<El>) -> Vec<El> {
    let k = &*kit();
    let state = &s.ext.settings;
    let input = search_input(&state.query, INPUT, t("Search shortcuts"))
        .on_edit(|s: &mut Ink| &mut s.ext.settings.query);
    let clear = (!state.query.text.is_empty()).then(|| {
        mini(
            "shortcuts/clear".into(),
            &icons::CLOSE,
            "Clear search",
            |s, tx| {
                s.ext.settings.query = Default::default();
                tx.focus(INPUT, false);
            },
        )
    });
    let mut rows = vec![
        preset_picker(s, popups),
        search_shell(input).max_w(480.).mt(16.).children(clear),
    ];
    if ink().wet.is_some() && state.query.text.is_empty() {
        rows.insert(0, keyboard::diagram(s).mb(24.));
    }
    let p = prefs();
    let groups = groups(&state.query.text, &p);
    if groups.is_empty() {
        rows.push(
            text(tf("No shortcuts match “{0}”", &[state.query.text.trim()]))
                .font(ink().panel_title)
                .color(k.c.text_base)
                .wrap()
                .mt(48.),
        );
    }
    for (at, (group, commands)) in groups.into_iter().enumerate() {
        rows.push(heading(group.title()).pt(if at == 0 { 48. } else { 32. }));
        for Entry {
            title,
            keys,
            action,
        } in commands
        {
            let title = t(title);
            let custom = action.is_some_and(|a| a.custom(&p).is_some());
            let label = if keys.is_empty() {
                t("Add shortcut").to_owned()
            } else {
                keys.split_whitespace()
                    .map(|key| caps(key.trim_start_matches('~')).join(" + "))
                    .collect::<Vec<_>>()
                    .join("    ")
            };
            let field = text(&label)
                .font(if keys.is_empty() { k.ty.ui } else { k.ty.mono })
                .color(k.c.text_base)
                .wrap();
            let control = if let Some(action) = action {
                let button = row()
                    .key(editor::trigger(action))
                    .role("button")
                    .label(tf("Change shortcut for {0}", &[title]))
                    .description(label)
                    .min_h(30.)
                    .min_w(48.)
                    .px(8.)
                    .items_center()
                    .child(rune::el().grow(1.))
                    .child(field)
                    .on_press(move |s: &mut Ink, tx: &mut Tx| editor::open(s, action, tx));
                k.interactive(keyboard_button(button))
            } else {
                field.mr(8.)
            };
            rows.push(
                row()
                    .key(format!("{group:?}/{title}"))
                    .w_full()
                    .min_h(36.)
                    .gap(12.)
                    .items_center()
                    .child(
                        text(title)
                            .font(k.ty.ui)
                            .color(k.c.text_weak)
                            .wrap()
                            .min_w(0.)
                            .grow(1.),
                    )
                    .children(custom.then(|| text(t("Custom")).font(k.ty.ui).color(k.c.text_muted)))
                    .child(control),
            );
        }
    }
    rows
}
