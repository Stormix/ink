//! Selective undo and redo for the document in the active tab.

use std::{borrow::Cow, rc::Rc};

use ink_engine::Entry;
use rune::{El, GrowthSpec, ScrollSpec, TextEdit, col, el, icon, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    chrome::name,
    icons,
    settings::{SEARCH, t, tf, tn},
    state::{HUMAN, Ink},
    theme::{ink, kit},
    widgets::{dot, mini},
};

const ROW: f32 = 50.;
const SEARCH_HEIGHT: f32 = 48.;

#[derive(Default)]
pub(super) struct State {
    query: TextEdit,
    blocked: Option<(u64, String)>,
}

pub fn explain(s: &mut Ink, target: u64, failure: &ink_model::Failure) -> bool {
    if !super::history_open(s) {
        return false;
    }
    let Some(revision) = failure.conflicts.first().and_then(|c| c.revision) else {
        return false;
    };
    let Some(later) = s
        .history
        .iter()
        .find(|e| e.revision == revision && !e.undone && revision > target)
    else {
        return false;
    };
    let message = tf(
        "Undo “{0}” (r{1}) first. It depends on r{2}.",
        &[label(later), &revision.to_string(), &target.to_string()],
    );
    s.ext.history.blocked = Some((s.revision(), message));
    true
}

pub(super) fn count(s: &Ink) -> El {
    let k = &*kit();
    text(tn(s.history.len(), "{0} edit", "{0} edits"))
        .font(k.ty.small)
        .color(k.c.text_muted)
}

fn label(entry: &Entry) -> &str {
    t(if entry.label.is_empty() {
        "Edit"
    } else {
        &entry.label
    })
}

fn search(s: &Ink) -> El {
    let k = &*kit();
    let query = &s.ext.history.query;
    let hint = t("Search edits, layers or people");
    let mut field = row()
        .w_full()
        .h(28.)
        .px(8.)
        .gap(6.)
        .items_center()
        .fill(ink().field)
        .radius(k.radius.sm)
        .focus_within_ring(1., 0., k.c.border_focus)
        .child(icon(&SEARCH, 14.).color(k.c.icon_muted))
        .child(
            text_input(query, k.ty.ui)
                .key("history-search")
                .single_line()
                .grow(1.)
                .min_w(0.)
                .color(k.c.text_base)
                .placeholder(hint, k.c.text_faint)
                .caret(k.c.text_base, ink().selection.alpha(0.4))
                .no_focus_ring()
                .label(hint)
                .on_edit(|s: &mut Ink| &mut s.ext.history.query)
                .on_input_change(|_: &mut Ink, tx| tx.scroll_to_instant("history-list", 0., 0.)),
        );
    if !query.text.is_empty() {
        field = field.child(mini(
            "history-clear".into(),
            &icons::CLOSE,
            "Clear search",
            |s, tx| {
                s.ext.history.query = TextEdit::new("");
                tx.scroll_to_instant("history-list", 0., 0.);
                tx.focus("history-search", false);
            },
        ));
    }
    row().h(SEARCH_HEIGHT).px(12.).items_center().child(field)
}

pub(super) fn panel(s: &Ink) -> El {
    let k = &*kit();
    let mut body = col().w_full().max_h(s.panel_height()).pb(6.);
    if s.history.is_empty() {
        return body.child(
            col()
                .w_full()
                .py(24.)
                .gap(8.)
                .items_center()
                .child(icon(&icons::HISTORY, 26.).color(k.c.icon_muted))
                .child(
                    text(t("No edits yet"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    text(t("Your edits and agent edits will appear here."))
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                ),
        );
    }
    body = body.child(search(s));
    if let Some((revision, message)) = &s.ext.history.blocked
        && *revision == s.revision()
    {
        body = body.child(
            row()
                .role("alert")
                .mx(12.)
                .mb(6.)
                .padding(8.)
                .gap(6.)
                .items_center()
                .fill(k.c.danger.icon.alpha(0.1))
                .radius(k.radius.sm)
                .child(
                    text(message.as_str())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .grow(1.)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(mini(
                    "history-dismiss".into(),
                    &icons::CLOSE,
                    "Dismiss",
                    |s, _| s.ext.history.blocked = None,
                )),
        );
    }
    let query = s.ext.history.query.text.trim().to_lowercase();
    let revision = query.strip_prefix('r').and_then(|r| r.parse::<u64>().ok());
    let matches = |value: &str| value.to_lowercase().contains(&query);
    let indices: Vec<_> = (0..s.history.len())
        .rev()
        .filter(|&i| {
            let entry = &s.history[i];
            query.is_empty()
                || matches(label(entry))
                || matches(name(s, &entry.author))
                || entry.layers.iter().any(|layer| matches(layer))
                || revision == Some(entry.revision)
        })
        .collect();
    if indices.is_empty() {
        return body.child(
            row().h(64.).center().child(
                text(t("No matching edits"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
        );
    }
    let count = indices.len();
    let indices = Rc::new(indices);
    let keys = indices.clone();
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        count,
        ROW,
        move |s: &Ink, i| Cow::Owned(format!("edit/{}", s.history[keys[i]].revision)),
        move |s: &Ink, i| edit(s, &s.history[indices[i]], i, count),
    );
    body.child(
        k.scroll_bar(
            col()
                .key("history-list")
                .w_full()
                .min_h(0.)
                .shrink()
                .max_h((s.panel_height() - SEARCH_HEIGHT - 6.).max(ROW))
                .scroll(ScrollSpec::default())
                .role("list")
                .label(t("History"))
                .child(list),
        ),
    )
}

fn marker(s: &Ink, entry: &Entry, i: usize, count: usize) -> El {
    let k = &*kit();
    let color = if entry.author != HUMAN {
        s.colors.color(&entry.author)
    } else if i == 0 {
        k.c.border_focus
    } else {
        k.c.icon_muted
    };
    let point = if entry.undone {
        el().size(8., 8.).radius(4.).border(1., k.c.icon_muted)
    } else {
        dot(color, 8.)
    };
    let line = |visible| {
        let space = el().w(1.).grow(1.);
        if visible {
            space.fill(k.c.border_strong)
        } else {
            space
        }
    };
    col()
        .w(12.)
        .h(ROW)
        .items_center()
        .gap(4.)
        .child(line(i > 0))
        .child(point)
        .child(line(i + 1 < count))
}

fn edit(s: &Ink, entry: &Entry, i: usize, count: usize) -> El {
    let k = &*kit();
    let revision = entry.revision;
    let who = name(s, &entry.author);
    let layers = match &*entry.layers {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => tf("{0} and {1}", &[one, two]),
        [one, two, rest @ ..] => tf(
            "{0}, {1} and {2} more",
            &[one, two, &rest.len().to_string()],
        ),
    };
    let mut detail = format!("r{revision} · {who}");
    if !layers.is_empty() {
        detail.push_str(" · ");
        detail.push_str(&layers);
    }
    let undone = entry.undone;
    let (action, glyph, key) = if undone {
        (t("Redo"), &icons::REDO, "redo")
    } else {
        (t("Undo"), &icons::UNDO, "undo")
    };
    let title = label(entry);
    let mut heading = row().w_full().items_center().gap(6.).child(
        text(title)
            .font(k.ty.ui_medium)
            .color(if undone {
                k.c.text_muted
            } else {
                k.c.text_base
            })
            .shrink()
            .min_w(0.)
            .truncate()
            .help_when_truncated(title),
    );
    if undone {
        heading = heading.child(text(t("Undone")).font(k.ty.small).color(k.c.text_muted));
    }
    row()
        .key(format!("edit/{revision}"))
        .w_full()
        .h(ROW)
        .pl(14.)
        .pr(10.)
        .gap(10.)
        .items_center()
        .role("listitem")
        .child(marker(s, entry, i, count))
        .child(
            col().grow(1.).min_w(0.).gap(2.).child(heading).child(
                text(detail.clone())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate()
                    .help_when_truncated(detail),
            ),
        )
        .child(
            Button::new(action)
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .leading_with(move |color| icon(glyph, 14.).color(color))
                .on_press(move |s: &mut Ink| {
                    if undone {
                        s.redo(Some(revision))
                    } else {
                        s.undo(Some(revision))
                    }
                })
                .build(k)
                .key(format!("{key}/{revision}"))
                .label(format!("{action} {title} · r{revision}")),
        )
}
