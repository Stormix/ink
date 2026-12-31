//! Join the undo window to the local activity log. Revisions alone aren't identities.
use std::{rc::Rc, sync::Arc};

use crate::widgets::Button;
use ink_engine::Entry;
use ink_owner::activity::{Action, Event, Log};
use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, text};
use rune_kit::ButtonVariant;

use super::{
    ROW, TASK, actions, day_heading, event_row, fill_change, headline, label, open_checkpoints,
    preview, strip, summary, task_actions, time,
};
use crate::{
    chrome::name,
    settings::{t, tf},
    state::{HUMAN, Ink},
    theme::{ink, kit, space},
    widgets::keyboard_button,
};

const DAY: f32 = 42.;

#[derive(Clone, Copy, PartialEq)]
enum Availability {
    Current,
    Past,
    Unavailable,
    Undated,
}

struct Item {
    key: String,
    edit: Option<usize>,
    event: Option<Arc<Event>>,
    availability: Availability,
    heading: bool,
}

impl Item {
    fn day(&self) -> String {
        self.event
            .as_ref()
            .map_or_else(|| t("Earlier").to_owned(), |event| time::day(event.time_ms))
    }

    fn id(&self) -> &str {
        self.key.trim_start_matches("line/")
    }
}

pub(super) struct Rows {
    history: Arc<[Entry]>,
    head: u64,
    log: Option<Log>,
    agents_only: bool,
    query: String,
    items: Vec<Item>,
}

impl Rows {
    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub(super) fn has_activity(&self) -> bool {
        self.log.as_ref().is_some_and(|l| !l.events.is_empty())
    }
    pub(super) fn failed(&self) -> bool {
        self.log.is_none()
    }

    fn current(&self, s: &Ink, log: Option<&Log>) -> bool {
        let state = &s.ext.history;
        self.head == s.revision()
            && Arc::ptr_eq(&self.history, &s.history)
            && self.agents_only == state.agents_only
            && self.query == state.query.text
            && match (&self.log, log) {
                (Some(a), Some(b)) => {
                    a.lineage == b.lineage
                        && a.events.len() == b.events.len()
                        && a.events
                            .iter()
                            .zip(&b.events)
                            .all(|(a, b)| Arc::ptr_eq(a, b))
                }
                (None, None) => true,
                _ => false,
            }
    }

    fn new(s: &Ink, log: Option<Log>) -> Self {
        let state = &s.ext.history;
        let query = state.query.text.trim().to_lowercase();
        let revision = query
            .strip_prefix('r')
            .unwrap_or(&query)
            .parse::<u64>()
            .ok();
        let matches = |value: &str| value.to_lowercase().contains(&query);
        let mut items = Vec::new();
        let mut previous_day = None;
        let mut add = |edit: Option<usize>, event: Option<&Arc<Event>>, availability, index| {
            let entry = edit.map(|i| &s.history[i]);
            let (who, agent, rev) = if let Some(e) = event {
                (e.author.as_str(), e.slot.is_some(), e.revision)
            } else if let Some(entry) = entry {
                (
                    name(s, &entry.author),
                    entry.author != HUMAN,
                    entry.revision,
                )
            } else {
                return;
            };
            if state.agents_only && !agent {
                return;
            }
            if !query.is_empty()
                && revision != Some(rev)
                && !matches(who)
                && !entry.is_some_and(|e| matches(label(e)) || e.layers.iter().any(|l| matches(l)))
                && !event.is_some_and(|e| matches(&summary(e)))
            {
                return;
            }
            let day = event.map(|e| {
                (
                    e.lineage,
                    time::local(e.time_ms).map(|d| (d.year, d.month, d.day)),
                )
            });
            let heading = !items.is_empty() && day != previous_day;
            previous_day = day;
            let key = match (edit, event) {
                (None, Some(e)) => format!("line/history-event/{}/{index}/{rev}", e.lineage),
                _ => format!("line/edit/{rev}"),
            };
            items.push(Item {
                key,
                edit,
                event: event.cloned(),
                availability,
                heading,
            });
        };
        let mut dated = vec![false; s.history.len()];
        if let Some(log) = &log {
            let mut next = s.revision();
            let lookup = |rev| s.history.binary_search_by_key(&rev, |e| e.revision).ok();
            // A gap blocks replay through that point. It doesn't erase the times
            // recorded for other edits. Never attach a reused revision to either event.
            let mut ambiguous = vec![false; s.history.len()];
            for event in &log.events {
                if event.lineage == log.lineage
                    && let Some(i) = lookup(event.revision)
                {
                    ambiguous[i] |= dated[i];
                    dated[i] = true;
                }
            }
            dated.fill(false);
            let mut complete = true;
            for (index, event) in log.events.iter().enumerate().rev() {
                let active = event.lineage == log.lineage && event.revision <= s.revision();
                let edit = if active && matches!(event.action, Action::Edit) {
                    lookup(event.revision).filter(|i| !ambiguous[*i])
                } else {
                    None
                };
                if let Some(i) = edit {
                    dated[i] = true;
                }
                complete &= active
                    && event.revision == next
                    && match &event.action {
                        Action::Edit => edit.is_some(),
                        Action::Undo(ids) | Action::Redo(ids) => {
                            !ids.is_empty() && ids.iter().all(|id| lookup(*id).is_some())
                        }
                    };
                let availability = if !complete
                    || state
                        .unavailable
                        .iter()
                        .any(|e| e.as_ptr() == Arc::as_ptr(event))
                {
                    Availability::Unavailable
                } else if event.revision == s.revision() {
                    Availability::Current
                } else {
                    Availability::Past
                };
                add(edit, Some(event), availability, index);
                next = event.revision.saturating_sub(1);
            }
        }
        for (i, _) in dated.iter().enumerate().rev().filter(|(_, seen)| !**seen) {
            add(Some(i), None, Availability::Undated, i);
        }
        Self {
            history: s.history.clone(),
            head: s.revision(),
            log,
            agents_only: state.agents_only,
            query: state.query.text.clone(),
            items,
        }
    }

    fn entry(&self, item: &Item) -> Option<&Entry> {
        item.edit.map(|i| &self.history[i])
    }

    fn height(&self, item: &Item, selected: Option<&str>) -> f32 {
        let mut height = if item.heading { DAY } else { 0. };
        height += ROW;
        if selected != Some(item.key.as_str()) {
            return height
                + if item.availability == Availability::Unavailable {
                    22.
                } else {
                    0.
                };
        }
        if let Some(entry) = self.entry(item) {
            if !entry.layers.is_empty() {
                height += 24.;
            }
            if entry.fill_change.is_some() {
                height += 24.;
            }
            if entry.task.is_some() {
                height += TASK + space::TIGHT;
            }
            height += 36.;
        }
        height
            + match item.availability {
                Availability::Past => 60.,
                Availability::Current => 4.,
                Availability::Undated => 68.,
                Availability::Unavailable => 172.,
            }
    }
}

pub(super) fn rows(s: &Ink) -> Rc<Rows> {
    let log = s.owner.activity().ok();
    let mut cache = s.ext.history.rows.borrow_mut();
    if let Some(rows) = cache.as_ref()
        && rows.current(s, log.as_ref())
    {
        return rows.clone();
    }
    let rows = Rc::new(Rows::new(s, log));
    *cache = Some(rows.clone());
    rows
}

pub(in crate::extensions) fn select_edit(s: &mut Ink, tx: &mut Tx, revision: u64) {
    let key = format!("line/edit/{revision}");
    tx.scroll_center_in_instant("history-list", key.clone());
    s.ext.history.selected = Some(key);
}

// Some structural edits only turn out to be unavailable during reconstruction.
pub(crate) fn unavailable(s: &mut Ink, tx: &mut Tx, event: &Arc<Event>) -> bool {
    let history = &mut s.ext.history;
    history.unavailable.push(Arc::downgrade(event));
    *history.rows.get_mut() = None;
    let rows = rows(s);
    let Some(item) = rows
        .items
        .iter()
        .find(|item| item.event.as_ref().is_some_and(|e| Arc::ptr_eq(e, event)))
    else {
        return false;
    };
    s.ext.history.selected = Some(item.key.clone());
    tx.focus_when_shown("history-view-checkpoints", true);
    tx.scroll_center_in_instant("history-list", item.key.clone());
    true
}

pub(in crate::extensions) fn key(s: &mut Ink, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd
        || event.mods.alt
        || (tx.focused().is_some() && !tx.focus_within("history-panel"))
    {
        return false;
    }
    if event.key == Key::Tab {
        if event.mods.shift {
            tx.focus_previous_in("history-panel", true);
        } else {
            tx.focus_next_in("history-panel", true);
        }
        return true;
    }
    if !matches!(event.key, Key::Up | Key::Down | Key::PageUp | Key::PageDown)
        || s.ext.history.checkpoints.open
    {
        return false;
    }
    let Some(focus) = tx.focused() else {
        return false;
    };
    let rows = rows(s);
    if rows.items.is_empty() {
        return false;
    }
    let index = if focus == "history-search" && event.key == Key::Down {
        0
    } else if let Some(key) = focus.strip_prefix("inspect-")
        && let Some(i) = rows.items.iter().position(|item| item.id() == key)
    {
        let step = match event.key {
            Key::Up => -1,
            Key::Down => 1,
            Key::PageUp => -5,
            _ => 5,
        };
        i.saturating_add_signed(step).min(rows.items.len() - 1)
    } else {
        return false;
    };
    let item = &rows.items[index];
    tx.focus_when_shown(format!("inspect-{}", item.id()), true);
    tx.scroll_into_view(item.key.clone());
    true
}

pub(super) fn list(s: &Ink, rows: Rc<Rows>) -> El {
    let header = day_heading(&rows.items[0].day()).px(space::EDGE);
    let lanes = if rows.agents_only || !rows.query.trim().is_empty() {
        None
    } else {
        let width = crate::extensions::right_width(s) - 2. * space::EDGE;
        strip::lanes(s, width).map(|lanes| lanes.mx(space::EDGE).mt(6.).mb(12.))
    };
    let keys = rows.clone();
    let heights = rows.clone();
    let selected = s.ext.history.selected.clone();
    let list = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows_key_with(
            rows.items.len(),
            ROW,
            move |_: &Ink, i, emit| emit(&keys.items[i].key),
            move |s: &Ink, i| render(s, &rows, &rows.items[i]),
        )
        .virtual_row_heights(move |_: &Ink, i| {
            heights.height(&heights.items[i], selected.as_deref())
        });
    kit().scroll_bar(
        col()
            .key("history-list")
            .w_full()
            .min_h(0.)
            .grow(1.)
            .scroll(ScrollSpec::default())
            .role("list")
            .label(t("History"))
            .pt(space::TIGHT)
            .child(header)
            .children(lanes)
            .child(list),
    )
}

fn render(s: &Ink, rows: &Rows, item: &Item) -> El {
    let k = &*kit();
    let selected = s.ext.history.selected.as_deref();
    let expanded = selected == Some(item.key.as_str());
    let entry = rows.entry(item);
    let mut group = col().w_full().h(rows.height(item, selected)).px(space::ROW);
    if item.heading {
        group = group.child(day_heading(&item.day()));
    }
    let head = if let Some(event) = &item.event {
        event_row(event, entry, expanded)
    } else if let Some(entry) = entry {
        let mark = (entry.author == HUMAN).then(|| rune::el().size(16., 6.).fill(k.c.text_base));
        headline(
            name(s, &entry.author),
            mark,
            None,
            entry.revision,
            label(entry),
            expanded,
        )
    } else {
        return group;
    };
    let key = item.key.clone();
    let head = keyboard_button(k.interactive(head))
        .key(format!("inspect-{}", item.id()))
        .role("button")
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            let history = &mut s.ext.history;
            if history.selected.as_ref() == Some(&key) {
                history.selected = None;
            } else {
                history.selected = Some(key.clone());
                tx.scroll_into_view(key.clone());
            }
        });
    let height = rows.height(item, selected) - if item.heading { DAY } else { 0. };
    let mut card = col()
        .key(item.id())
        .role("listitem")
        .w_full()
        .h(height)
        .child(head);
    if !expanded {
        if item.availability == Availability::Unavailable {
            card = card.child(
                text(t("Preview unavailable"))
                    .pl(40.)
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            );
        }
        return group.child(card);
    }
    let mut detail = col()
        .w_full()
        .px(space::ROW)
        .gap(space::ROW)
        .color(ink().on_row);
    if let Some(entry) = entry {
        if !entry.layers.is_empty() {
            let layers = match &*entry.layers {
                [one] => one.clone(),
                [one, two] => tf("{0} and {1}", &[one, two]),
                [one, two, rest @ ..] => tf(
                    "{0}, {1} and {2} more",
                    &[one, two, &rest.len().to_string()],
                ),
                [] => unreachable!(),
            };
            detail = detail.child(
                text(layers.clone())
                    .font(k.ty.ui)
                    .color(ink().on_row.alpha(0.82))
                    .truncate()
                    .help_when_truncated(layers),
            );
        }
        if let Some((before, after)) = &entry.fill_change {
            detail = detail.child(fill_change(before, after).h(16.));
        }
        let mut actions = actions(s, entry);
        if entry.undone {
            actions = actions.child(
                text(t("Undone"))
                    .font(k.ty.small)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .help_when_truncated(t("Undone")),
            );
        }
        detail = detail.child(actions);
    }
    match item.availability {
        Availability::Past => {
            if let Some(event) = item.event.clone() {
                let key = format!("history-preview/{}", event.revision);
                detail = detail.child(
                    Button::new(t("Preview"))
                        .variant(ButtonVariant::Contrast)
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            preview::open(s, tx, event.clone())
                        })
                        .build(k)
                        .press_on_return()
                        .key(key)
                        .w_full()
                        .h(space::BAR),
                );
            }
        }
        Availability::Current => {}
        Availability::Undated => {
            detail = detail.child(
                text(t(
                    "No time was recorded. You can still inspect this edit by revision.",
                ))
                .font(k.ty.ui)
                .wrap_anywhere(),
            );
        }
        Availability::Unavailable => {
            let reason = if item
                .event
                .as_ref()
                .zip(rows.log.as_ref())
                .is_some_and(|(event, log)| event.lineage != log.lineage)
            {
                t(
                    "This edit belongs to an earlier version of the file. Only its activity is available.",
                )
            } else {
                t(
                    "Ink kept the edit time and author, but the earlier design is no longer available.",
                )
            };
            detail = detail
                .child(
                    text(t("Preview unavailable"))
                        .font(ink().panel_title)
                        .wrap(),
                )
                .child(text(reason).font(ink().reading).wrap_anywhere())
                .child(
                    Button::new(t("View checkpoints"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(open_checkpoints)
                        .build(k)
                        .press_on_return()
                        .key("history-view-checkpoints")
                        .w_full()
                        .h(space::BAR),
                );
        }
    }
    card = card.fill(ink().row).child(detail);
    if let Some(entry) = entry {
        card = card.children(task_actions(s, entry));
    }
    group.child(card)
}
