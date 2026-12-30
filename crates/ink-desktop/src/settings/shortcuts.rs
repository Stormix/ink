//! The shortcut reference, made from the action list.

use rune::{El, row, text};
use rune_kit::search::Fold;

use super::{
    actions::{self, GESTURES, Group, caps},
    preferences::heading,
    t, tf,
};
use crate::{
    icons,
    state::Ink,
    theme::{ink, kit},
    widgets::{mini, search_input, search_shell},
};

pub const INPUT: &str = "shortcuts/query";

/// Each group’s titles with every way to do them. Searching covers titles and key names.
fn groups(query: &str) -> Vec<(Group, Vec<(&'static str, Vec<&'static str>)>)> {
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
            let commands = actions::all()
                .filter(|a| a.group == group && !a.keys.is_empty())
                .map(|a| (a.title, a.keys));
            let gestures = GESTURES
                .iter()
                .filter(|(of, _, keys)| *of == group && !keys.is_empty())
                .map(|(_, title, keys)| (*title, *keys));
            let rows: Vec<_> = commands
                .chain(gestures)
                .filter(|(title, keys)| wanted(group, t(title), title, keys))
                .map(|(title, keys)| {
                    let keys = keys.split_whitespace();
                    (t(title), keys.map(|k| k.trim_start_matches('~')).collect())
                })
                .collect();
            (!rows.is_empty()).then_some((group, rows))
        })
        .collect()
}

/// The search field and every group that matches it.
pub(super) fn rows(s: &Ink) -> Vec<El> {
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
    let mut rows = vec![search_shell(input).max_w(480.).children(clear)];
    let groups = groups(&state.query.text);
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
        for (title, shortcuts) in commands {
            let keys = shortcuts.iter().map(|keys| {
                text(caps(keys).join(" + "))
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .shrink_by(0.)
            });
            rows.push(
                row()
                    .key(format!("{group:?}/{title}"))
                    .w_full()
                    .min_h(36.)
                    .gap(32.)
                    .items_center()
                    .child(
                        text(title)
                            .font(k.ty.ui)
                            .color(k.c.text_weak)
                            .wrap()
                            .min_w(0.)
                            .grow(1.),
                    )
                    .children(keys),
            );
        }
    }
    rows
}
