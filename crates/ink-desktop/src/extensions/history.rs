//! Selective undo and redo for the document in the active tab.

mod checkpoints;
mod inspect;
mod panel;
pub(crate) mod preview;
pub(crate) mod strip;
pub(crate) mod time;

use std::{borrow::Cow, cell::RefCell, rc::Rc, sync::Weak};

use crate::widgets::Button;
use ink_engine::Entry;
use ink_owner::activity::{Action, Event};
use rune::{Align, Color, El, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::{ButtonVariant, ControlSize, SegmentedControl};

pub(super) use inspect::{PreviousView, back_button};
pub use inspect::{inspect, inspect_usage, return_to_view};
pub(crate) use panel::unavailable;
pub(super) use panel::{key, select_edit};

use crate::{
    icons,
    icons::icon,
    settings::{t, tf, tn},
    state::Ink,
    theme::space::{self, EDGE},
    theme::{ink, kit},
    widgets::{mini, right_panel, search_frame},
};

const ROW: f32 = 58.;
const TASK: f32 = space::LARGE + 2. * space::FIELD;

#[derive(Default)]
pub(super) struct State {
    checkpoints: checkpoints::Form,
    query: TextEdit,
    agents_only: bool,
    selected: Option<String>,
    rows: RefCell<Option<Rc<panel::Rows>>>,
    unavailable: Vec<Weak<Event>>,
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

pub(crate) fn open_checkpoints(s: &mut Ink, tx: &mut Tx) {
    if !super::history_open(s) {
        super::open_history(s, tx);
    }
    if super::history_open(s) {
        s.ext.history.checkpoints.open = true;
        crate::tabs_home::checkpoints::refresh(s);
        tx.focus_when_shown("checkpoint-name", false);
        tx.scroll_to_instant("checkpoint-scroll", 0., 0.);
    }
}

fn label(entry: &Entry) -> &str {
    t(if entry.label.is_empty() {
        "Edit"
    } else {
        &entry.label
    })
}

pub fn summary(event: &Event) -> String {
    match &event.action {
        Action::Undo(ids) => {
            return match ids.as_slice() {
                [id] => tf("Undid r{0}", &[&id.to_string()]),
                _ => tn(ids.len(), "Undid an edit", "Undid {0} edits"),
            };
        }
        Action::Redo(ids) => {
            return match ids.as_slice() {
                [id] => tf("Redid r{0}", &[&id.to_string()]),
                _ => tn(ids.len(), "Redid an edit", "Redid {0} edits"),
            };
        }
        Action::Edit => {}
    }
    let count = event
        .added
        .saturating_add(event.changed)
        .saturating_add(event.removed);
    if count > 0 {
        if count == event.added {
            tn(count, "Added a layer", "Added {0} layers")
        } else if count == event.removed {
            tn(count, "Removed a layer", "Removed {0} layers")
        } else {
            tn(count, "Changed a layer", "Changed {0} layers")
        }
    } else if event.pages_changed {
        t("Changed pages").into()
    } else if event.renamed {
        t("Renamed the design").into()
    } else if event.comments_changed {
        t("Changed comments").into()
    } else {
        t("Edited the design").into()
    }
}

pub fn pair(event: &Event) -> Option<[Color; 2]> {
    match event.slot {
        None => Some([kit().c.text_base; 2]),
        Some(slot) if event.palette == ink_owner::ACTIVITY_PALETTE => {
            let theme = ink();
            (slot < theme.presence.len()).then(|| theme.participant(&event.author, slot))
        }
        _ => None,
    }
}

fn search(s: &Ink) -> El {
    let k = &*kit();
    let query = &s.ext.history.query;
    let label = t("Search edits, layers or people");
    let hint = if super::right_width(s) < 248. {
        t("Search edits")
    } else {
        label
    };
    let mut field = search_frame().h(space::REGULAR).px(space::ROW).child(
        text_input(query, k.ty.ui)
            .key("history-search")
            .single_line()
            .grow(1.)
            .min_w(0.)
            .color(k.c.text_base)
            .placeholder(hint, k.c.text_muted)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .label(label)
            .on_edit(|s: &mut Ink| &mut s.ext.history.query)
            .on_input_change(|_: &mut Ink, tx| tx.scroll_to_instant("history-list", 0., 0.)),
    );
    if !query.text.is_empty() {
        field = field.pr(4.).child(mini(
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
    let agents = s.ext.history.agents_only;
    col().w_full().px(EDGE).gap(space::ROW).child(field).child(
        SegmentedControl::new(&[t("All"), t("Agents")], Some(usize::from(agents)))
            .key("history-filter")
            .segment_key(0, "history-all")
            .segment_key(1, "history-agents")
            .label(t("Filter edits by author"))
            .width(None)
            .on_pick(|s: &mut Ink, index, tx| {
                s.ext.history.agents_only = index == 1;
                tx.scroll_to_instant("history-list", 0., 0.);
            })
            .build(k),
    )
}

pub(super) fn panel(s: &Ink) -> El {
    let k = &*kit();
    let checkpoints = s.ext.history.checkpoints.open;
    let title = t(if checkpoints {
        "Checkpoints"
    } else {
        "History"
    });
    let header = row()
        .w_full()
        .h(40.)
        .items_center()
        .pl(EDGE)
        .pr(s.window_controls.get()[1] + 4.)
        .child(text(title).font(ink().panel_title).min_w(0.).truncate());
    let tools = row()
        .w_full()
        .h(44.)
        .pt(4.)
        .pl(space::ROW)
        .pr(12.)
        .child(checkpoints::toggle(checkpoints))
        .children(preview::frames::selected(s).map(|id| {
            Button::new(t("Frame history"))
                .variant(ButtonVariant::Neutral)
                .on_press(preview::frames::open)
                .build(k)
                .key("frame-history")
                .help(tf(
                    "See earlier versions of {0}",
                    &[&s.full().nodes[id].name],
                ))
                .press_on_return()
                .h(space::REGULAR)
                .shrink()
        }))
        .child(el().grow(1.))
        .child(
            mini(
                "history-close".into(),
                &icons::CLOSE,
                "Close History",
                |s, tx| {
                    super::close_drawer(s);
                    tx.blur();
                },
            )
            .size(28., 28.),
        );
    let body = if checkpoints {
        checkpoints::panel(s)
    } else {
        body(s)
    };
    right_panel(
        s,
        col()
            .key("history-panel")
            .h(s.view.size[1])
            .fill(k.c.bg_base)
            .border_sides([0., 0., 0., 1.], k.c.border_muted)
            .hit()
            .on_background_press(|_: &mut Ink| {})
            .child(header)
            .child(tools)
            .child(body),
    )
}

fn message(title: &str, body: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .px(EDGE)
        .pt(28.)
        .gap(12.)
        .role("status")
        .child(
            text(title)
                .font(ink().panel_title)
                .color(k.c.text_base)
                .wrap_anywhere(),
        )
        .child(
            text(body)
                .font(ink().reading)
                .color(k.c.text_weak)
                .wrap_anywhere(),
        )
}

fn body(s: &Ink) -> El {
    let k = &*kit();
    let rows = panel::rows(s);
    if rows.is_empty() && s.history.is_empty() && !rows.has_activity() {
        if rows.failed() {
            return message(
                t("History couldn’t load"),
                t("You can keep editing or open a saved checkpoint as a draft."),
            )
            .child(
                Button::new(t("Try again"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(super::open_history)
                    .build(k)
                    .key("history-retry")
                    .w(100.),
            );
        }
        return message(
            t("No edits yet"),
            t("Your edits and agent edits will appear here."),
        );
    }
    let mut body = col().w_full().min_h(0.).grow(1.).child(search(s));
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
    if rows.is_empty() {
        return body.child(
            if s.ext.history.agents_only && s.ext.history.query.text.trim().is_empty() {
                message(t("No agent edits yet"), t("Choose All to see your edits."))
            } else {
                message(t("No matching edits"), t("Try a layer, name or revision."))
            },
        );
    }
    body.child(panel::list(s, rows))
}

pub(crate) fn day_heading(day: &str) -> El {
    let k = &*kit();
    row()
        .w_full()
        .h(42.)
        .pt(2.)
        .px(space::ROW)
        .items_center()
        .color(k.c.text_muted)
        .child(
            text(day)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .grow(1.)
                .truncate()
                .help_when_truncated(day),
        )
        .child(text(t("Local time")).font(k.ty.mono))
}

pub(crate) fn event_row(event: &Event, entry: Option<&Entry>, selected: bool) -> El {
    let mark = match pair(event) {
        Some([a, b]) if event.slot.is_some() => {
            el().linear_gradient(std::f32::consts::FRAC_PI_2, [(0., a), (1., b)])
        }
        Some([a, _]) => el().fill(a),
        None => crate::theme::unassigned(),
    }
    .size(16., 6.)
    .shrink_by(0.);
    let title = entry.filter(|edit| !edit.label.is_empty()).map_or_else(
        || Cow::Owned(summary(event)),
        |edit| Cow::Borrowed(label(edit)),
    );
    headline(
        &event.author,
        Some(mark),
        Some(event.time_ms),
        event.revision,
        &title,
        selected,
    )
}

fn headline(
    who: &str,
    mark: Option<El>,
    time: Option<u64>,
    revision: u64,
    title: &str,
    selected: bool,
) -> El {
    let k = &*kit();
    let fg = if selected {
        ink().on_row
    } else {
        k.c.text_base
    };
    let detail = if selected {
        fg.alpha(0.82)
    } else {
        k.c.text_muted
    };
    let known = time.filter(|ms| time::local(*ms).is_some());
    let clock = known
        .map(time::clock)
        .unwrap_or_else(|| t("Time unknown").into());
    let by = row()
        .w_full()
        .h(16.)
        .items_center()
        .children(mark.map(|m| m.mr(space::ROW)))
        .child(
            text(who)
                .font(k.ty.ui_medium)
                .color(fg)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(who),
        )
        .child(
            text(clock.clone())
                .font(if known.is_some() { k.ty.mono } else { k.ty.ui })
                .color(detail),
        )
        .child(
            text(format!("r{revision}"))
                .w(54.)
                .ml(4.)
                .font(k.ty.mono)
                .color(detail)
                .align(Align::End)
                .truncate()
                .help_when_truncated(format!("r{revision}")),
        );
    let mut headline = col()
        .w_full()
        .h(ROW)
        .px(space::ROW)
        .pt(9.)
        .gap(7.)
        .label(format!("{who}, {clock}, r{revision}, {title}"))
        .child(by)
        .child(
            text(title)
                .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                .color(if selected { fg } else { k.c.text_weak })
                .truncate()
                .help_when_truncated(title),
        );
    if selected {
        headline = headline.fill(ink().row);
    }
    headline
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
    let (action, key) = if undone {
        (t("Redo"), "redo")
    } else {
        (t("Undo"), "undo")
    };
    let mut buttons = row()
        .w_full()
        .h(space::REGULAR)
        .gap(space::ROW)
        .items_center();
    if let Some(target) = entry
        .target
        .as_ref()
        .filter(|id| s.full().nodes.contains_key(*id))
    {
        let target = target.clone();
        buttons = buttons.child(
            Button::new(t("On canvas"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if inspect(s, &target) {
                        tx.blur();
                    }
                })
                .build(k)
                .press_on_return()
                .px(6.)
                .w(88.)
                .shrink()
                .key(format!("history-show/{revision}")),
        );
    }
    buttons = buttons.child(
        Button::new(action)
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut Ink| {
                if undone {
                    s.redo(Some(revision))
                } else {
                    s.undo(Some(revision))
                }
            })
            .build(k)
            .press_on_return()
            .px(6.)
            .w(66.)
            .key(format!("{key}/{revision}"))
            .label(format!("{action} {}, r{revision}", label(entry))),
    );
    if !undone && !entry.layers.is_empty() {
        buttons = buttons.child(changes(entry, false));
    }
    buttons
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
