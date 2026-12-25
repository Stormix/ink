//! The shortcut reference, made from the action list.

use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Dialog, Keybind, search::Fold};

use super::{
    actions::{self, GESTURES, Group, caps},
    close, palette, t,
};
use crate::{state::Ink, theme::kit};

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

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let groups = groups(&s.ext.settings.query.text);
    let mut list = col().w_full().px(16.).pt(4.).pb(16.);
    if groups.is_empty() {
        list = list.child(
            text(t("Nothing matches"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .mt(14.),
        );
    }
    for (group, rows) in groups {
        list = list.child(
            row().pt(14.).pb(4.).child(
                text(group.title())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            ),
        );
        for (title, shortcuts) in rows {
            let keys = shortcuts
                .iter()
                .map(|keys| Keybind::new(&caps(keys)).build(k));
            list = list.child(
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
    let body = col()
        .w_full()
        .h((s.view.size[1] - 82.).clamp(240., 500.))
        .child(palette::search(s, INPUT, t("Search shortcuts")))
        .child(
            k.scroll_bar(
                col()
                    .key("shortcuts/list")
                    .grow(1.)
                    .min_h(0.)
                    .scroll(ScrollSpec::default())
                    .child(list),
            ),
        );
    Dialog::new("shortcuts", t("Keyboard shortcuts"))
        .open(true)
        .width(520.)
        .fit()
        .body_padded(false)
        .child(body)
        .on_close(close)
        .build(k, layer);
}
