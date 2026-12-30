//! Selective undo and redo for the document in the active tab.

mod checkpoints;
mod inspect;

use std::{borrow::Cow, rc::Rc};

use ink_engine::Entry;
use rune::{Align, El, GrowthSpec, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize, SegmentedControl};

pub(super) use inspect::{PreviousView, back_button};
pub use inspect::{inspect, inspect_usage, return_to_view};

use crate::{
    chrome::{name, panel_tabs},
    icons,
    icons::icon,
    settings::{t, tf, tn},
    state::{HUMAN, Ink},
    theme::space::{self, EDGE},
    theme::{ink, kit},
    widgets::{
        PANEL_HEADER, avatar, mini, panel_heading, right_panel, row_chevron, search_shell, surface,
    },
};

const ROW: f32 = 104.;
const TASK: f32 = space::LARGE + 2. * space::FIELD;

#[derive(Default)]
pub(super) struct State {
    checkpoints: checkpoints::Form,
    query: TextEdit,
    agents_only: bool,
    selected: Option<u64>,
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

pub(super) fn select_edit(s: &mut Ink, tx: &mut Tx, revision: u64) {
    s.ext.history.selected = Some(revision);
    if let Some(position) = s.history.iter().rev().position(|e| e.revision == revision) {
        tx.scroll_to_instant("history-list", 0., ROW * position as f32);
    }
}

fn row_height(entry: &Entry, expanded: bool) -> f32 {
    if !expanded {
        return ROW;
    }
    let layers = if entry.layers.is_empty() { 0. } else { 23. };
    let fill = if entry.fill_change.is_some() { 24. } else { 0. };
    110. + layers + fill + task_height(entry)
}

fn task_height(entry: &Entry) -> f32 {
    if entry.task.is_some() {
        TASK + space::TIGHT
    } else {
        0.
    }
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
    let label = t("Search edits, layers or people");
    let hint = if crate::widgets::is_tight() {
        t("Search edits")
    } else {
        label
    };
    let mut field = search_shell(
        text_input(query, k.ty.ui)
            .key("history-search")
            .single_line()
            .grow(1.)
            .min_w(0.)
            .color(k.c.text_base)
            .placeholder(hint, k.c.text_faint)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .label(label)
            .on_edit(|s: &mut Ink| &mut s.ext.history.query)
            .on_input_change(|_: &mut Ink, tx| tx.scroll_to_instant("history-list", 0., 0.)),
    );
    if !query.text.is_empty() {
        field = field.pr(6.).child(mini(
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
    row().h(42.).px(EDGE).items_center().child(field)
}

pub(super) fn panel(s: &Ink) -> El {
    right_panel(
        s,
        surface(
            col()
                .key("history-panel")
                .h(s.right_panel_height() + PANEL_HEADER + crate::chrome::right_header_space(s))
                .child(panel_tabs(s))
                .child(body(s)),
        ),
    )
}

fn body(s: &Ink) -> El {
    if s.ext.history.checkpoints.open {
        return checkpoints::panel(s);
    }
    let k = &*kit();
    let agents_only = s.ext.history.agents_only;
    let mut body = col()
        .w_full()
        .h(s.right_panel_height())
        .pb(6.)
        .child(panel_heading("History", vec![checkpoints::toggle(false)]));
    if s.history.is_empty() {
        return body.child(
            col()
                .w_full()
                .px(EDGE)
                .py(24.)
                .gap(8.)
                .items_center()
                .child(icon(&icons::HISTORY, 20.).color(k.c.icon_muted))
                .child(
                    text(t("No edits yet"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    text(t("Your edits and agent edits will appear here."))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .max_w(256.)
                        .align(Align::Center)
                        .wrap(),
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
                .mx(EDGE)
                .mt(8.)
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
            (!agents_only || entry.author != HUMAN)
                && (query.is_empty()
                    || matches(label(entry))
                    || matches(name(s, &entry.author))
                    || entry.layers.iter().any(|layer| matches(layer))
                    || revision == Some(entry.revision))
        })
        .collect();
    let count = indices.len();
    body = body.child(
        row()
            .h(54.)
            .px(EDGE)
            .items_center()
            .child(
                SegmentedControl::new(&[t("All"), t("Agents")], Some(usize::from(agents_only)))
                    .key("history-filter")
                    .segment_key(0, "history-all")
                    .segment_key(1, "history-agents")
                    .label(t("Filter edits by author"))
                    .fit()
                    .on_pick(|s: &mut Ink, index, tx| {
                        s.ext.history.agents_only = index == 1;
                        tx.scroll_to_instant("history-list", 0., 0.);
                    })
                    .build(k),
            )
            .child(el().grow(1.))
            .child(
                text(tn(count, "{0} edit", "{0} edits"))
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            ),
    );
    if indices.is_empty() {
        return body.child(
            row().h(64.).center().child(
                text(t(if agents_only && query.is_empty() {
                    "No agent edits yet"
                } else {
                    "No matching edits"
                }))
                .font(k.ty.ui)
                .color(k.c.text_muted),
            ),
        );
    }
    let selected = s
        .ext
        .history
        .selected
        .and_then(|revision| {
            indices
                .iter()
                .position(|&i| s.history[i].revision == revision)
        })
        .unwrap_or(0);
    let indices = Rc::new(indices);
    let keys = indices.clone();
    let heights = indices.clone();
    let list = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW,
            move |s: &Ink, i| Cow::Owned(format!("edit/{}", s.history[keys[i]].revision)),
            move |s: &Ink, i| edit(s, &s.history[indices[i]], i == selected),
        )
        .virtual_row_heights(move |s: &Ink, i| row_height(&s.history[heights[i]], i == selected));
    body.child(
        k.scroll_bar(
            col()
                .key("history-list")
                .w_full()
                .min_h(0.)
                .grow(1.)
                .scroll(ScrollSpec::default())
                .role("list")
                .label(t("History"))
                .child(list),
        ),
    )
}

fn author(s: &Ink, entry: &Entry, expanded: bool) -> El {
    let k = &*kit();
    let who = name(s, &entry.author);
    let mark = if entry.author == HUMAN {
        row()
            .size(22., 22.)
            .center()
            .fill(ink().field)
            .child(icon(&icons::SELECT, 16.).color(k.c.icon_muted))
    } else {
        avatar(s, &entry.author, who).size(22., 22.)
    };
    let muted = if expanded {
        ink().on_row.alpha(0.82)
    } else {
        k.c.text_muted
    };
    row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(mark)
        .child(
            text(who)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .grow(1.)
                .truncate()
                .help_when_truncated(who),
        )
        .children(
            entry
                .undone
                .then(|| text(t("Undone")).font(k.ty.small).color(muted)),
        )
        .child(
            text(format!("r{}", entry.revision))
                .font(k.ty.small)
                .color(muted),
        )
}

pub fn fill_change(before: &str, after: &str) -> El {
    let k = &*kit();
    let swatch = |value: &str| {
        row()
            .grow(1.)
            .min_w(0.)
            .gap(8.)
            .items_center()
            .child(
                el().size(16., 16.)
                    .border(1., k.c.border_base)
                    .fill(rune::color::hex(value).unwrap_or(ink().field)),
            )
            .child(
                text(value)
                    .font(k.ty.small_medium)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .help_when_truncated(value),
            )
    };
    row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(swatch(before))
        .child(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.icon_muted))
        .child(swatch(after))
}

fn changes(entry: &Entry, task: bool) -> El {
    let entry = entry.clone();
    let key = if task { "task" } else { "edit" };
    mini(
        format!("history/changes/{key}/{}", entry.revision),
        &icons::CHECK,
        if task {
            "See task changes"
        } else {
            "See changes"
        },
        move |s, tx| crate::requests::changes::applied(s, tx, &entry, task),
    )
}

fn actions(s: &Ink, entry: &Entry) -> El {
    let k = &*kit();
    let revision = entry.revision;
    let undone = entry.undone;
    let (action, glyph, key) = if undone {
        (t("Redo"), &icons::REDO, "redo")
    } else {
        (t("Undo"), &icons::UNDO, "undo")
    };
    let mut buttons = row().w_full().items_center();
    if let Some(target) = entry
        .target
        .as_ref()
        .filter(|id| s.full().nodes.contains_key(*id))
    {
        let target = target.clone();
        buttons = buttons.child(
            Button::new(t("On canvas"))
                .variant(ButtonVariant::Ghost)
                .leading_with(|color| icon(&icons::EYE, 16.).color(color))
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if inspect(s, &target) {
                        s.ext.history.selected = Some(revision);
                        tx.blur();
                    }
                })
                .build(k)
                .h(space::SMALL)
                .px(0.)
                .key(format!("history-show/{revision}")),
        );
    }
    if !undone && !entry.layers.is_empty() {
        buttons = buttons.child(changes(entry, false));
    }
    buttons.child(el().grow(1.)).child(
        Button::new(action)
            .variant(ButtonVariant::Ghost)
            .leading_with(move |color| icon(glyph, 16.).color(color))
            .on_press(move |s: &mut Ink| {
                s.ext.history.selected = Some(revision);
                if undone {
                    s.redo(Some(revision))
                } else {
                    s.undo(Some(revision))
                }
            })
            .build(k)
            .h(space::SMALL)
            .px(0.)
            .key(format!("{key}/{revision}"))
            .label(format!("{action} {}, r{revision}", label(entry))),
    )
}

fn task_actions(s: &Ink, entry: &Entry) -> Option<El> {
    let task = entry.task.clone()?;
    let k = &*kit();
    let mut count = 0;
    let mut seen = std::collections::HashSet::new();
    let mut layers = Vec::new();
    let mut mixed = false;
    for edit in s
        .history
        .iter()
        .filter(|edit| edit.task.as_ref() == Some(&task))
    {
        count += 1;
        mixed |= edit.undone != entry.undone;
        for layer in edit.layers.iter() {
            if seen.insert(layer) {
                layers.push(layer.as_str());
            }
        }
    }
    let incomplete = count != task.count;
    let layers = if incomplete {
        t("Some edits left History. Use individual edits.").to_owned()
    } else if mixed {
        t("Some edits are undone. Use individual edits.").to_owned()
    } else if layers.is_empty() {
        t("Document settings").to_owned()
    } else {
        layers.join(", ")
    };
    let revision = entry.revision;
    let base = s.revision();
    let (label, action) = if entry.undone {
        (t("Redo task"), ink_engine::TaskAction::Redo)
    } else {
        (t("Undo task"), ink_engine::TaskAction::Undo)
    };
    let summary = tn(task.count, "{0} edit in task", "{0} edits in task");
    let mut bar = row()
        .key(format!("history-task/{revision}"))
        .w_full()
        .h(TASK)
        .mt(space::TIGHT)
        .px(space::ROW)
        .gap(space::ROW)
        .items_center()
        .fill(ink().row)
        .radius(k.radius.sm)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(3.)
                .child(
                    text(summary.clone())
                        .font(k.ty.ui_medium)
                        .color(ink().on_row)
                        .truncate()
                        .help_when_truncated(summary),
                )
                .child(
                    text(layers.clone())
                        .font(k.ty.small)
                        .color(ink().on_row.alpha(0.82))
                        .truncate()
                        .help_when_truncated(layers),
                ),
        );
    if !mixed && !incomplete {
        if !entry.undone {
            bar = bar.child(changes(entry, true));
        }
        bar = bar.child(
            Button::new(label)
                .control_size(ControlSize::Large)
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink| {
                    s.ext.history.selected = Some(revision);
                    s.replay_task(&task.id, base, action);
                })
                .build(k)
                .press_on_return()
                .min_w(104.)
                .key(format!("history-task-action/{revision}")),
        );
    }
    Some(bar)
}

fn edit(s: &Ink, entry: &Entry, expanded: bool) -> El {
    let k = &*kit();
    let revision = entry.revision;
    let layers = match &*entry.layers {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => tf("{0} and {1}", &[one, two]),
        [one, two, rest @ ..] => tf(
            "{0}, {1} and {2} more",
            &[one, two, &rest.len().to_string()],
        ),
    };
    let title = label(entry);
    let row_height = row_height(entry, expanded);
    let fg = if expanded {
        ink().on_row
    } else {
        k.c.text_base
    };
    let mut detail = col()
        .w_full()
        .px(8.)
        .py(12.)
        .gap(8.)
        .radius(k.radius.sm)
        .color(fg)
        .child(author(s, entry, expanded))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(
                    text(title)
                        .font(k.ty.ui_medium)
                        .min_w(0.)
                        .grow(1.)
                        .truncate()
                        .help_when_truncated(title),
                )
                .children((!expanded).then(|| row_chevron().my(-3.))),
        );
    if !layers.is_empty() {
        detail = detail.child(
            text(layers.clone())
                .font(k.ty.small)
                .color(if expanded {
                    fg.alpha(0.82)
                } else {
                    k.c.text_muted
                })
                .truncate()
                .help_when_truncated(layers),
        );
    }
    let content = if expanded {
        detail
            .h(row_height - 8. - task_height(entry))
            .fill(ink().row)
            .justify_center()
            .children(
                entry
                    .fill_change
                    .as_ref()
                    .map(|(before, after)| fill_change(before, after)),
            )
            .child(actions(s, entry))
    } else {
        k.interactive(
            detail
                .h(row_height - 8.)
                .justify_center()
                .key(format!("inspect-edit/{revision}"))
                .role("button")
                .label(format!("{}, {title}, r{revision}", name(s, &entry.author)))
                .focusable(true)
                .focus_ring(2., 1., k.c.border_focus),
        )
        .keyboard_focus_only()
        .press_on_return()
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.ext.history.selected = Some(revision);
            tx.scroll_into_view(format!("edit/{revision}"));
        })
    };
    let mut item = col()
        .key(format!("edit/{revision}"))
        .w_full()
        .h(row_height)
        .px(8.)
        .pt(4.)
        .role("listitem")
        .child(content);
    if expanded {
        item = item.children(task_actions(s, entry));
    } else {
        item = item.child(el().h(1.).mx(8.).mt(4.).fill(k.c.border_base));
    }
    item
}
