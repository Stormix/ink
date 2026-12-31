//! A local half-hour of edits. Only the owner can reconstruct the event behind a mark.

mod marks;
pub(crate) mod ruler;
pub(crate) use ruler::canvas;

use std::{borrow::Cow, rc::Rc, sync::Arc};

use ink_owner::{
    Place,
    activity::{Action, Event},
};
use rune::{Align, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};

use super::{pair, preview, time};
use crate::{
    chat::place::Foot,
    extensions,
    settings::t,
    state::Ink,
    tabs,
    tabs_home::checkpoints,
    theme::{ink, kit},
    widgets::bar,
};
use marks::{Mark, Plot, SPAN, TRACK, WIDTH};

#[derive(Default)]
pub(crate) struct State {
    tab: u64,
    stamp: Option<(u64, u64)>,
    place: Option<Place>,
    shelf: (usize, Option<String>),
    check_at: f64,
    undated: bool,
    plot: Rc<Plot>,
    selected: Option<usize>,
}

pub(crate) fn poll(s: &mut Ink, now: f64) -> bool {
    let state = &s.ext.strip;
    let shelf = checkpoints::entries(s);
    if state.tab == s.tab_id
        && state.stamp.is_some_and(|(rev, _)| rev == s.revision())
        && state.shelf.0 == shelf.len()
        && now < state.check_at
    {
        return false;
    }
    let stamp = s.owner.activity_stamp();
    let place = tabs::status(s).and_then(|status| status.place.as_ref());
    let newest = shelf.first().map(|c| c.id.as_str());
    let end = crate::requests::now();
    if state.tab == s.tab_id
        && state.stamp == stamp
        && state.place.as_ref() == place
        && state.shelf.0 == shelf.len()
        && state.shelf.1.as_deref() == newest
        && state.plot.end / 60_000 == end / 60_000
        && state
            .plot
            .spots
            .first()
            .is_none_or(|spot| spot.mark.time() >= end.saturating_sub(SPAN))
    {
        s.ext.strip.check_at = now + 0.25;
        return false;
    }
    let log = s.owner.activity().ok();
    let events = log.iter().flat_map(|log| {
        log.events
            .iter()
            .filter(move |e| e.lineage == log.lineage && e.time_ms >= end.saturating_sub(SPAN))
            .cloned()
            .map(Mark::Edit)
    });
    let saved = shelf
        .iter()
        .take_while(|c| c.created >= end.saturating_sub(SPAN))
        .filter(|c| place.is_some_and(|p| c.belongs_to(&s.full().id, p)))
        .map(|c| Mark::Checkpoint {
            id: c.id.clone(),
            name: c.name.clone(),
            created: c.created,
            revision: c.revision,
        });
    let plot = Plot::new(end, events.chain(saved));
    let selected = state.selected.and_then(|i| {
        let old = &state.plot.spots.get(i)?.mark;
        plot.spots.iter().position(|spot| spot.mark.same(old))
    });
    s.ext.strip = State {
        tab: s.tab_id,
        stamp,
        place: place.cloned(),
        shelf: (shelf.len(), newest.map(str::to_owned)),
        check_at: now + 0.25,
        undated: !s.history.is_empty() && log.is_none_or(|log| log.events.is_empty()),
        plot: Rc::new(plot),
        selected,
    };
    true
}

fn activate(s: &mut Ink, tx: &mut Tx) {
    let state = &mut s.ext.strip;
    let selected = tx
        .press_point()
        .map_or(state.selected, |p| state.plot.nearest(p.x, p.y));
    state.selected = None;
    let mark = selected
        .and_then(|i| state.plot.spots.get(i))
        .map(|spot| spot.mark.clone());
    activate_mark(s, tx, mark);
}

fn activate_mark(s: &mut Ink, tx: &mut Tx, mark: Option<Mark>) {
    match mark {
        Some(Mark::Edit(event))
            if s.owner.activity_stamp() == Some((event.revision, event.lineage)) =>
        {
            if matches!(event.action, Action::Edit) {
                extensions::show_edit(s, tx, event.revision);
            } else {
                extensions::open_history(s, tx);
            }
        }
        Some(Mark::Edit(event)) => preview::open(s, tx, event),
        Some(Mark::Checkpoint { .. }) => super::open_checkpoints(s, tx),
        None => extensions::open_history(s, tx),
    }
}

pub(crate) fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if ink().wet.is_some() || e.mods.alt || e.mods.cmd || tx.focused() != Some("history-track") {
        return false;
    }
    let state = &mut s.ext.strip;
    let last = state.plot.spots.len().checked_sub(1);
    match e.key {
        Key::Home => state.selected = last.map(|_| 0),
        Key::End => state.selected = last,
        Key::Left => state.selected = state.selected.or(last).map(|i| i.saturating_sub(1)),
        Key::Right => {
            state.selected = last.map(|end| state.selected.map_or(0, |i| (i + 1).min(end)))
        }
        Key::Enter => activate(s, tx),
        Key::Escape => {
            state.selected = None;
            tx.blur();
        }
        _ => return false,
    }
    true
}

pub(crate) fn fits(s: &Ink, foot: Foot) -> bool {
    if ink().wet.is_some() {
        return ruler::fits(s, foot);
    }
    let ask = s.place().ask.map(|r| (r.x, r.end()));
    marks::fits(foot.page.end(), foot.zoom.x, ask)
}

pub(crate) fn view(s: &Ink, foot: Foot, layer: &mut Vec<El>) -> Option<El> {
    if !fits(s, foot) {
        return None;
    }
    if ink().wet.is_some() {
        return Some(ruler::view(s, foot, layer));
    }
    let state = &s.ext.strip;
    let current = state.selected.and_then(|i| state.plot.spots.get(i));
    let tip = current.map(|spot| tooltip(s, &spot.mark));
    let track = drawing(&state.plot, state.selected, state.undated)
        .key("history-track")
        .role("button")
        .label(t("History, last 30 minutes"))
        .cursor(rune::Cursor::Pointer)
        .on_press(activate)
        .focusable(true)
        .keyboard_focus_only()
        .focus_ring(2., -2., kit().c.text_base)
        .on_focus_change(|s: &mut Ink, focused, _| {
            let state = &mut s.ext.strip;
            state.selected = if focused {
                state.plot.spots.iter().rposition(|spot| {
                    !matches!(&spot.mark, Mark::Edit(e) if state.stamp == Some((e.revision, e.lineage)))
                }).or_else(|| state.plot.spots.len().checked_sub(1))
            } else {
                None
            };
        })
        .on_key(key)
        .on_pointer_move_local(|s: &mut Ink, p, tx| {
            let state = &mut s.ext.strip;
            let next = state.plot.nearest(p.x, p.y);
            if next == state.selected {
                tx.live_only();
            } else {
                state.selected = next;
            }
        })
        .on_hover_change(|s: &mut Ink, inside, tx| {
            if !inside && tx.focused() != Some("history-track") {
                s.ext.strip.selected = None;
            }
        });
    let x = foot.page.end().round() + 8.;
    let (width, above) = if tip.is_some() {
        (254., 100.)
    } else {
        (WIDTH, 0.)
    };
    Some(
        el().key("history-strip")
            .size(width, above + 32.)
            .pin(Some(x), Some(foot.page.y - above), None, None)
            .children(tip)
            .child(track.pin(Some(0.), Some(above), None, None)),
    )
}

#[derive(Default)]
pub(crate) struct Frozen {
    plot: Plot,
    selected: Option<usize>,
}

impl Frozen {
    pub(crate) fn view(&self) -> El {
        drawing(&self.plot, self.selected, false)
    }
}

pub(crate) fn frozen(events: &[Arc<Event>], selected: &Arc<Event>) -> Frozen {
    let events = events.iter().filter(|e| e.lineage == selected.lineage);
    let end = events
        .clone()
        .map(|e| e.time_ms)
        .max()
        .unwrap_or(selected.time_ms)
        .min(selected.time_ms.saturating_add(SPAN));
    let plot = Plot::new(
        end,
        events
            .filter(|e| e.time_ms >= end.saturating_sub(SPAN))
            .cloned()
            .map(Mark::Edit),
    );
    let selected = plot
        .spots
        .iter()
        .position(|spot| matches!(&spot.mark, Mark::Edit(e) if Arc::ptr_eq(e, selected)));
    Frozen { plot, selected }
}

fn chip(mark: &Mark) -> El {
    if let Mark::Edit(event) = mark {
        return match pair(event) {
            Some([a, b]) if event.slot.is_some() => {
                el().linear_gradient(std::f32::consts::FRAC_PI_2, [(0., a), (1., b)])
            }
            Some([a, _]) => el().fill(a),
            None => el().fill(kit().c.text_muted),
        };
    }
    el().border(1., kit().c.text_base).fill(ink().context.glass)
}

fn drawing(plot: &Plot, selected: Option<usize>, undated: bool) -> El {
    let k = &*kit();
    let current = selected.and_then(|i| plot.spots.get(i));
    let mut track = bar("history-plot").w(WIDTH).fill(ink().context.glass);
    if plot.spots.is_empty() {
        let message = if undated {
            "No edit times"
        } else {
            "No recent edits"
        };
        track = track.child(
            text(t(message))
                .w(117.)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .pin(Some(10.), Some(8.), None, None),
        );
    } else {
        let tick = ink().context.tick;
        track = track
            .children((0..=30).map(|i| {
                let x = 10. + (i as f32 * TRACK / 30.).round();
                el().size(1., if i % 5 == 0 { 4. } else { 2. })
                    .fill(tick)
                    .pin(Some(x), Some(25.), None, None)
            }))
            .children(plot.dots.iter().map(|&i| {
                let spot = &plot.spots[i];
                let x = 10. + spot.x;
                if matches!(spot.mark, Mark::Checkpoint { .. }) {
                    chip(&spot.mark)
                        .size(5., 5.)
                        .pin(Some(x - 2.), Some(22.), None, None)
                } else {
                    chip(&spot.mark).size(3., plot.height).pin(
                        Some(x),
                        Some(6. + spot.y),
                        None,
                        None,
                    )
                }
            }))
            .child(el().size(1., 25.).fill(k.c.text_base).pin(
                Some(10. + current.map_or(TRACK, |spot| spot.x)),
                Some(3.),
                None,
                None,
            ));
    }
    let clock = time::clock(current.map_or(plot.end, |spot| spot.mark.time()));
    track.child(
        text(clock)
            .w(46.)
            .font(k.ty.mono)
            .color(k.c.text_base)
            .truncate()
            .align(Align::Center)
            .pin(Some(134.), Some(9.), None, None),
    )
}

fn details<'a>(s: &Ink, mark: &'a Mark) -> (&'a str, u64, String) {
    match mark {
        Mark::Edit(event) => {
            let entry = s
                .history
                .binary_search_by_key(&event.revision, |e| e.revision)
                .ok()
                .map(|i| &s.history[i])
                .filter(|_| matches!(event.action, Action::Edit));
            let label = entry.map_or_else(|| super::summary(event), |e| super::label(e).into());
            (event.author.as_str(), event.revision, label)
        }
        Mark::Checkpoint { name, revision, .. } => (t("Checkpoint"), *revision, name.clone()),
    }
}

fn tooltip(s: &Ink, mark: &Mark) -> El {
    let k = &*kit();
    let (name, revision, description) = details(s, mark);
    let title = row()
        .w_full()
        .h(16.)
        .items_center()
        .child(
            text(time::day(mark.time()))
                .min_w(0.)
                .grow(1.)
                .truncate()
                .color(k.c.text_muted),
        )
        .child(
            text(time::precise(mark.time()))
                .font(k.ty.mono)
                .color(k.c.text_weak),
        );
    let by = row()
        .w_full()
        .h(16.)
        .items_center()
        .child(chip(mark).size(20., 7.).mr(8.))
        .child(
            text(name)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
        .child(
            text(format!("r{revision}"))
                .font(k.ty.mono)
                .color(k.c.text_muted),
        );
    k.elevate(
        col()
            .key("history-tip")
            .role("tooltip")
            .size(254., 92.)
            .px(12.)
            .pt(10.)
            .gap(8.)
            .pin(Some(0.), Some(0.), None, None)
            .fill(ink().context.glass)
            .color(k.c.text_base)
            .child(title)
            .child(by)
            .child(text(description).truncate().color(k.c.text_weak)),
        &k.elevation.floating,
    )
}

pub(crate) fn lanes(s: &Ink, width: f32) -> Option<El> {
    let plot = &s.ext.strip.plot;
    if plot.lanes.len() < 4 && !plot.reconnect {
        return None;
    }
    let k = &*kit();
    let track = (width - 90.).max(1.);
    let rows = plot.clone();
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        plot.lanes.len(),
        26.,
        |_: &Ink, i| Cow::Owned(format!("history-lane/{i}")),
        move |_: &Ink, i| {
            let lane = &rows.lanes[i];
            let k = &*kit();
            row()
                .w_full()
                .h(26.)
                .pl(8.)
                .items_center()
                .child(
                    text(&lane.name)
                        .w(68.)
                        .truncate()
                        .help_when_truncated(&lane.name)
                        .color(k.c.text_weak),
                )
                .child(el().size(track, 1.).fill(k.c.border_base).pin(
                    Some(80.),
                    Some(13.),
                    None,
                    None,
                ))
                .children(lane.dots.iter().map(|&index| {
                    let spot = &rows.spots[index];
                    let x = (spot.x * track / TRACK).round().min(track - 5.);
                    chip(&spot.mark)
                        .size(5., 8.)
                        .pin(Some(80. + x), Some(9.), None, None)
                }))
        },
    );
    let times = row()
        .w_full()
        .h(20.)
        .pl(80.)
        .pr(8.)
        .font(k.ty.mono)
        .color(k.c.text_muted)
        .child(text(time::clock(plot.end.saturating_sub(SPAN))).grow(1.))
        .child(text(time::clock(plot.end)));
    Some(
        col()
            .key("history-lanes")
            .w(width)
            .h(144.)
            .pt(7.)
            .gap(4.)
            .shrink_by(0.)
            .fill(ink().context.cell)
            .label(t("Edits by name, last 30 minutes"))
            .child(
                k.scroll_bar(
                    col()
                        .key("history-lane-list")
                        .w_full()
                        .h(104.)
                        .scroll(ScrollSpec::default())
                        .child(list),
                ),
            )
            .child(times),
    )
}
