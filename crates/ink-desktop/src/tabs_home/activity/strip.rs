use std::{collections::HashSet, sync::Arc};

use ink_owner::{Entry, Place, activity::Event};
use rune::{El, Key, Tx, col, el, row, text};
use rune_kit::{DateValue, HoverCard, Placement};

use super::{
    super::{Home, designs, open},
    week::Week,
};
use crate::{
    extensions::{
        self,
        history::{pair, preview, summary, time},
    },
    files,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
};

pub(super) struct Tip {
    place: Place,
    day: bool,
    index: usize,
}

impl Tip {
    pub(super) fn refresh(&mut self, place: &Place, previous: &Week, next: &Week) -> bool {
        if !self.day || &self.place != place {
            return true;
        }
        let Some(old) = previous.today.get(self.index) else {
            return false;
        };
        let Some(index) = next.today.iter().position(|mark| mark.event == old.event) else {
            return false;
        };
        self.index = index;
        true
    }
}

fn index(home: &Home, place: &Place, day: bool) -> Option<usize> {
    home.activity
        .tip
        .as_ref()
        .filter(|tip| &tip.place == place && tip.day == day)
        .map(|tip| tip.index)
}

fn track(element: El, place: &Place, day: bool, last: usize) -> El {
    let k = &*kit();
    let hover = place.clone();
    let focus = place.clone();
    let keys = place.clone();
    let select = move |s: &mut Ink, place: &Place, active: bool| {
        if active {
            if index(&s.home, place, day).is_none() {
                s.home.activity.tip = Some(Tip {
                    place: place.clone(),
                    day,
                    index: last,
                });
            }
        } else if index(&s.home, place, day).is_some() {
            s.home.activity.tip = None;
        }
    };
    element
        .focusable(true)
        .press_on_return()
        .focus_ring(2., -2., k.c.border_focus)
        .cursor(rune::Cursor::Pointer)
        .on_hover_change(move |s: &mut Ink, on, _| select(s, &hover, on))
        .on_focus_change(move |s: &mut Ink, on, tx| {
            if !on || tx.by_keys() {
                select(s, &focus, on);
            }
        })
        .on_key(move |s: &mut Ink, e, _| {
            if e.mods.alt || e.mods.cmd {
                return false;
            }
            let at = index(&s.home, &keys, day).unwrap_or(last);
            let next = match e.key {
                Key::Home => 0,
                Key::End => last,
                Key::Left => at.saturating_sub(1),
                Key::Right => (at + 1).min(last),
                Key::Escape => return s.home.activity.tip.take().is_some(),
                _ => return false,
            };
            s.home.activity.tip = Some(Tip {
                place: keys.clone(),
                day,
                index: next,
            });
            true
        })
}

fn mark(event: &Event) -> El {
    match pair(event) {
        Some([a, b]) => el().linear_gradient(std::f32::consts::FRAC_PI_2, [(0., a), (1., b)]),
        None => el().fill(kit().c.text_faint),
    }
}

fn week_key(place: &Place) -> String {
    format!("week/{}", designs::key(place))
}

pub(in crate::tabs_home) fn week(home: &Home, entry: &Entry) -> El {
    let k = &*kit();
    let mut strip = el().key(week_key(&entry.place)).size(64., 28.);
    if entry.missing {
        return strip;
    }
    let Some(week) = home.activity.visible.get(&entry.place) else {
        return strip;
    };
    let pitch = (18. / week.lanes.len().max(1) as f32).min(6.);
    for day in 0..7 {
        let x = 1. + 9. * day as f32;
        strip = strip.child(
            el().absolute(x + 3., 22.)
                .size(1., 3.)
                .fill(ink().context.tick),
        );
        let mut previous = None;
        for (i, lane) in week.lanes.iter().enumerate() {
            let y = (pitch * i as f32).floor();
            if let Some(count) = &lane[day]
                && previous != Some(y)
            {
                previous = Some(y);
                strip = strip.child(
                    mark(&count.last)
                        .absolute(x, 3. + y)
                        .size(7., (pitch - 2.).clamp(1., 4.)),
                );
            }
        }
    }
    if week.lanes.iter().flatten().all(Option::is_none) {
        return strip;
    }
    let place = entry.place.clone();
    let target = entry.clone();
    if index(home, &place, false).is_some() {
        strip = strip.border(1., k.c.text_base);
    }
    track(strip, &entry.place, false, 6)
        .label(tf("Last seven days in {0}", &[&entry.name]))
        .on_pointer_move_local(move |s: &mut Ink, e, _| {
            s.home.activity.tip = Some(Tip {
                place: place.clone(),
                day: false,
                index: ((e.x / 9.) as usize).min(6),
            });
        })
        .on_press(move |s: &mut Ink| open(s, &target))
}

pub(super) fn show(s: &mut Ink, place: Place, event: Arc<Event>) {
    files::open_place(s, place.clone(), move |s, tab| {
        s.link.post(Box::new(move |s, tx| {
            if s.at_home || s.tab_id != tab || s.owner.status().place != Some(place) {
                return;
            }
            // A saved summary and the reopened tab have separate allocations.
            let mark = s
                .owner
                .activity()
                .ok()
                .filter(|log| log.lineage == event.lineage)
                .and_then(|log| log.events.into_iter().find(|candidate| *candidate == event));
            if let Some(mark) = mark {
                preview::open(s, tx, mark);
            } else {
                extensions::open_history(s, tx);
                s.say(
                    t("This edit is no longer available"),
                    t("Choose another edit in History."),
                );
            }
        }));
    });
}

const DAY: &str = "home-activity-today";

#[derive(Clone, Copy)]
struct Scale {
    start: u64,
    span: u64,
    width: f32,
    pitch: f32,
}

impl Scale {
    fn x(self, ms: u64) -> f32 {
        28. + (ms.saturating_sub(self.start) as f32 / self.span as f32 * (self.width - 56.)).round()
    }

    fn y(self, lane: usize) -> f32 {
        7. + (lane as f32 * self.pitch).floor()
    }

    fn point(self, s: &mut Ink, place: &Place, x: f32, y: f32) {
        let Some(week) = s.home.activity.visible.get(place) else {
            return;
        };
        if let Some((index, _)) = week.today.iter().enumerate().min_by_key(|(_, mark)| {
            let dx = self.x(mark.event.time_ms) - x;
            let dy = if y < 30. {
                self.y(mark.row) + 2. - y
            } else {
                0.
            };
            (dx * dx + dy * dy) as u64
        }) {
            s.home.activity.tip = Some(Tip {
                place: place.clone(),
                day: true,
                index,
            });
        }
    }
}

pub(in crate::tabs_home) fn today(home: &Home, entry: &Entry, width: f32) -> El {
    let k = &*kit();
    let mut band = el()
        .key(DAY)
        .size(width, 52.)
        .fill(k.c.bg_base)
        .border(1., k.c.border_base);
    let Some(week) = home.activity.visible.get(&entry.place) else {
        return band.busy(true).role("status").label(t("Loading activity…"));
    };
    let Some(first) = week.today.first() else {
        return band.child(
            text(t("No edits recorded today"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .absolute(16., 17.),
        );
    };
    let last = week.today.len() - 1;
    let start = first.event.time_ms;
    let span = (week.today[last].event.time_ms - start).max(1);
    let scale = Scale {
        start,
        span,
        width,
        pitch: (21. / week.rows as f32).min(7.),
    };
    let selected = index(home, &entry.place, true).unwrap_or(last).min(last);
    let active = &week.today[selected];
    let event = &active.event;
    let x = scale.x(event.time_ms);
    let clock = time::clock(event.time_ms);
    if let Some(origin) = time::local(start) {
        let inside =
            (u64::from(origin.minute) * 60 + u64::from(origin.second)) * 1000 + start % 1000;
        let mut tick = inside.div_ceil(300_000) * 300_000;
        while tick - inside <= span {
            let ms = start + tick - inside;
            let at = scale.x(ms);
            let major = tick % 3_600_000 == 0;
            band = band.child(
                el().absolute(at, 32.)
                    .size(1., if tick % 1_800_000 == 0 { 5. } else { 2. })
                    .fill(ink().context.tick),
            );
            if major
                && (at - x).abs() > 44.
                && let Some(local) = time::local(ms)
            {
                band = band.child(
                    text(format!("{:02}", local.hour))
                        .absolute(at + 3., 36.)
                        .font(k.ty.mono)
                        .color(k.c.text_muted),
                );
            }
            tick += 300_000;
        }
    }
    let mut occupied = HashSet::new();
    for item in week.today.iter().rev() {
        let at = scale.x(item.event.time_ms);
        let y = scale.y(item.row);
        if occupied.insert(((at / 3.) as u32, y as u32)) {
            band = band.child(
                mark(&item.event)
                    .absolute(at - 3., y)
                    .size(6., (scale.pitch - 2.).max(1.)),
            );
        }
    }
    let target = entry.place.clone();
    let hover = target.clone();
    track(band, &entry.place, true, last)
        .label(tf(
            if active.current_lineage {
                "Preview {0} at {1} in History"
            } else {
                "{0} at {1} is no longer available"
            },
            &[&entry.name, &clock],
        ))
        .description(tf("{0}, {1}", &[&event.author, &summary(event)]))
        .on_pointer_move_local(move |s: &mut Ink, e, _| scale.point(s, &hover, e.x, e.y))
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            if let Some(p) = tx.press_point() {
                scale.point(s, &target, p.x, p.y);
            }
            let selected = index(&s.home, &target, true).unwrap_or(last);
            if let Some(week) = s.home.activity.visible.get(&target)
                && let Some(mark) = week.today.get(selected)
            {
                let event = mark.event.clone();
                show(s, target.clone(), event);
            }
        })
        .child(el().absolute(x, 2.).size(1., 48.).fill(k.c.text_base))
        .child(
            row()
                .absolute(x - 23., 34.)
                .size(46., 16.)
                .center()
                .fill(k.c.text_base)
                .child(text(clock).font(k.ty.mono).color(k.c.bg_base)),
        )
}

fn by(event: &Event) -> El {
    row()
        .items_center()
        .gap(8.)
        .grow(1.)
        .min_w(0.)
        .child(mark(event).size(16., 6.))
        .child(
            text(&event.author)
                .font(kit().ty.ui_medium)
                .truncate()
                .shrink(),
        )
}

fn week_tip(week: &Week, day: usize, date: DateValue) -> El {
    let k = &*kit();
    let mut body = col().padding(8.).gap(10.).child(
        text(tf(
            "{0}, {1} {2}",
            &[
                t(date.weekday().full_name()),
                &date.day().to_string(),
                t(DateValue::month_name(date.month())),
            ],
        ))
        .font(k.ty.ui_medium),
    );
    let mut authors = week
        .lanes
        .iter()
        .filter_map(|lane| lane[day].as_ref())
        .peekable();
    if authors.peek().is_none() {
        body = body.child(
            text(t("No edits recorded"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    for count in authors.by_ref().take(10) {
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(by(&count.last))
                .child(
                    text(tn(count.edits, "{0} edit", "{0} edits"))
                        .font(k.ty.mono)
                        .color(k.c.text_muted),
                ),
        );
    }
    let more = authors.count();
    if more > 0 {
        body = body.child(text(tn(more, "1 more person", "{0} more people")).font(k.ty.ui));
    }
    body
}

pub(in crate::tabs_home) fn overlay(s: &Ink, layer: &mut Vec<El>) {
    let Some(tip) = &s.home.activity.tip else {
        return;
    };
    let Some(week) = s.home.activity.visible.get(&tip.place) else {
        return;
    };
    let k = &*kit();
    let (key, width, body) = if tip.day {
        let Some(item) = week.today.get(tip.index) else {
            return;
        };
        let event = &item.event;
        let stamp = time::precise(event.time_ms);
        let body = col()
            .padding(8.)
            .gap(6.)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(6.)
                    .child(by(event))
                    .child(text(stamp).font(k.ty.mono).color(k.c.text_muted)),
            )
            .child(text(summary(event)).font(k.ty.ui_medium).truncate())
            .child(
                text(t(if item.current_lineage {
                    "Preview in History"
                } else {
                    "Earlier history, preview unavailable"
                }))
                .font(k.ty.ui)
                .color(k.c.text_muted),
            );
        (DAY.to_owned(), 248., body)
    } else {
        let Some((today, _)) = s.home.activity.calendar else {
            return;
        };
        let Some(date) = today.add_days(tip.index as i32 - 6) else {
            return;
        };
        (week_key(&tip.place), 244., week_tip(week, tip.index, date))
    };
    HoverCard::new("home-activity-detail")
        .anchor_key(key)
        .open(true)
        .placement(Placement::TopEnd)
        .gutter(if tip.day { 8. } else { 16. })
        .width(width)
        .on_escape(|s: &mut Ink, _| s.home.activity.tip = None)
        .child(body)
        .build_overlay(k, layer);
}
