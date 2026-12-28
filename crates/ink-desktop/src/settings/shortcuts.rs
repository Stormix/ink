//! The shortcut reference, made from the action list.

use rune::{El, row, text};
use rune_kit::{Keybind, search::Fold};

use super::{
    actions::{self, GESTURES, Group, caps},
    preferences::heading,
    t,
};
use crate::{
    state::Ink,
    theme::kit,
    widgets::{search_input, search_shell},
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
    let mut rows = vec![search_shell(input)];
    let groups = groups(&state.query.text);
    if groups.is_empty() {
        rows.push(
            text(t("Nothing matches"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .mt(12.),
        );
    }
    for (group, commands) in groups {
        rows.push(heading(group.title()));
        for (title, shortcuts) in commands {
            let keys = shortcuts
                .iter()
                .map(|keys| Keybind::new(&caps(keys)).build(k));
            rows.push(
                row()
                    .key(format!("{group:?}/{title}"))
                    .h(28.)
                    .gap(8.)
                    .items_center()
                    .child(
                        text(title)
                            .font(k.ty.ui)
                            .color(k.c.text_muted)
                            .truncate()
                            .grow(1.),
                    )
                    .children(keys),
            );
        }
    }
    rows
}
