//! Pulling the ruler changes only the preview. Opening a mark resolves it again in the tab.
use std::{collections::VecDeque, sync::Arc};

use ink_model::Rect;
use ink_owner::{Entry, Place, Snapshot, activity::Event};
use rune::{Drag, El, Image, Key, Live, Phase, SurfaceFit, Tx, col, el, row, text};
use rune_kit::ButtonVariant;

use super::{
    super::{chats, designs, open},
    strip,
    week::Week,
};
use crate::{
    chat,
    extensions::history::{pair, summary, time},
    link::guard,
    settings::{t, tf, tn},
    state::Ink,
    tabs,
    theme::{ink, kit},
    wet::{self, Spring},
    widgets::Button,
};

const HOUR: u64 = 3_600_000;
const INSET: f32 = 28.;
const HELD: [f32; 2] = [1500., 72.];
const LOOSE: [f32; 2] = [300., 13.];
const RETURN: [f32; 2] = [60., 11.];

struct Bar {
    from: u64,
    to: u64,
    row: usize,
    event: Arc<Event>,
}

pub(super) struct Day {
    place: Place,
    week: Arc<Week>,
    start: u64,
    span: u64,
    end: f32,
    bars: Vec<Bar>,
    hand: Spring,
    phase: f32,
    at: Option<f64>,
    live: Live<[f32; 4]>,
    area: Option<Rect>,
    pictures: VecDeque<(usize, Option<Image>)>,
    drawing: bool,
}

impl Day {
    fn new(place: Place, week: Arc<Week>) -> Option<Self> {
        let events = &week.last_day;
        let first = events.first()?.time_ms;
        let last = events.last()?.time_ms;
        let local = time::local(first)?;
        let start = first.saturating_sub(first % 60_000 + u64::from(local.minute) * 60_000);
        let now = crate::requests::now();
        let latest = if time::date(now) == time::date(last) {
            now.max(last)
        } else {
            last
        };
        let half_hour = HOUR / 2;
        let span = ((latest - start) / half_hour + 1).max(4) * half_hour;
        let end = (latest - start) as f32 / span as f32;
        let mut bars: Vec<Bar> = vec![];
        let mut first_agent = None;
        let mut previous = [None::<usize>; 3];
        for event in events {
            let row = if event.slot.is_some() {
                let first = first_agent.get_or_insert(&event.author);
                if *first == &event.author { 1 } else { 2 }
            } else {
                0
            };
            if let Some(i) = previous[row]
                && bars[i].event.author == event.author
                && event.time_ms - bars[i].to < 5 * 60_000
            {
                bars[i].to = event.time_ms;
            } else {
                previous[row] = Some(bars.len());
                bars.push(Bar {
                    from: event.time_ms,
                    to: event.time_ms,
                    row,
                    event: event.clone(),
                });
            }
        }
        Some(Self {
            place,
            week,
            start,
            span,
            end,
            bars,
            hand: Spring::new(end, LOOSE),
            phase: 0.,
            at: None,
            live: Live::new([0.; 4]),
            area: None,
            pictures: VecDeque::new(),
            drawing: false,
        })
    }

    fn share(&self, ms: u64) -> f32 {
        ms.saturating_sub(self.start) as f32 / self.span as f32
    }

    fn moment(&self) -> u64 {
        self.start + (self.span as f64 * f64::from(self.hand.goal)).round() as u64
    }

    fn index(&self) -> usize {
        let events = &self.week.last_day;
        if self.hand.goal >= self.end {
            return events.len() - 1;
        }
        let at = self.moment();
        events
            .partition_point(|event| event.time_ms <= at)
            .saturating_sub(1)
    }

    fn image(&self) -> Option<&Option<Image>> {
        let index = self.index();
        self.pictures
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, image)| image)
    }

    pub(super) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let dt = self.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
        let moved = self.hand.step(dt, 0.0004);
        self.at = moved.then_some(now);
        if moved {
            self.phase += dt;
            tx.wake_at(now);
        }
        moved
    }
}

pub(super) fn sync(s: &mut Ink) -> bool {
    let cache = &mut s.home.activity;
    let Some((place, week)) = cache
        .featured
        .as_ref()
        .filter(|_| ink().wet.is_some())
        .and_then(|place| cache.visible.get(place).map(|week| (place, week)))
        .filter(|(_, week)| !week.last_day.is_empty())
    else {
        return cache.day.take().is_some();
    };
    if cache
        .day
        .as_ref()
        .is_some_and(|day| day.place == *place && Arc::ptr_eq(&day.week, week))
    {
        return false;
    }
    let previous = cache
        .day
        .as_ref()
        .filter(|day| day.place == *place && day.hand.goal < day.end)
        .map(Day::moment);
    cache.day = Day::new(place.clone(), week.clone());
    if let (Some(mark), Some(day)) = (previous, &mut cache.day)
        && mark >= day.start
    {
        day.hand = Spring::new(day.share(mark).min(day.end), LOOSE);
    }
    draw(s);
    true
}

fn picture(snapshot: Snapshot, area: Option<Rect>) -> Option<(Vec<u8>, Rect)> {
    let page = snapshot.page(&snapshot.document.pages.first()?.id).ok()?;
    let area = area.or_else(|| page.scene.extent())?;
    let scale = (1000. / area.width.max(area.height).max(1.)).min(2.);
    let png = ink_scene::png_of(&page.scene, None, area, scale).ok()?;
    Some((png, area))
}

// One worker follows the latest requested mark, even when the pointer skips many others.
fn draw(s: &mut Ink) {
    let Some(day) = &mut s.home.activity.day else {
        return;
    };
    if day.drawing || day.image().is_some() {
        return;
    }
    let index = day.index();
    let event = day.week.last_day[index].clone();
    let place = day.place.clone();
    let week = Arc::downgrade(&day.week);
    let area = day.area;
    day.drawing = true;
    let live = tabs::owners(s)
        .find(|owner| owner.status().place.as_ref() == Some(&place))
        .cloned();
    let library = s.library.clone().ok();
    s.link.run(
        move || {
            guard(|| {
                let snapshot = match live {
                    Some(owner)
                        if owner.activity_stamp() == Some((event.revision, event.lineage)) =>
                    {
                        let head = owner.snapshot();
                        (head.document.revision == event.revision).then_some(head)
                    }
                    Some(owner) => owner
                        .preview_history(&event)
                        .map(|past| past.snapshot().clone()),
                    None => library.and_then(|library| library.saved_preview(&place, &event)),
                };
                Ok(snapshot.and_then(|snapshot| picture(snapshot, area)))
            })
            .ok()
            .flatten()
        },
        move |s, result, _| {
            let Some(day) = &mut s.home.activity.day else {
                return;
            };
            if !week
                .upgrade()
                .is_some_and(|source| Arc::ptr_eq(&source, &day.week))
            {
                return;
            }
            day.drawing = false;
            let image = result.map(|(bytes, bounds)| {
                day.area.get_or_insert(bounds);
                s.home.images.load(bytes)
            });
            day.pictures.push_front((index, image));
            day.pictures.truncate(4);
            if s.at_home {
                draw(s);
            }
        },
    );
}

fn pull(s: &mut Ink, share: f32, held: bool, keys: bool, tx: &mut Tx) {
    let Some(day) = &mut s.home.activity.day else {
        return;
    };
    let first = day.share(day.week.last_day[0].time_ms);
    let mut goal = share.clamp(first.min(day.end), day.end);
    if !keys
        && (day.end - goal) * (day.span as f32) < 240_000.
        && goal >= day.share(day.week.last_day.last().unwrap().time_ms)
    {
        goal = day.end;
    }
    day.hand.goal = goal;
    day.hand.pull = if held { HELD } else { LOOSE };
    if keys || crate::settings::reduced_motion() {
        day.hand = Spring::new(goal, LOOSE);
    }
    draw(s);
    tx.wake_at(tx.clock());
}

fn back(s: &mut Ink, tx: &mut Tx) {
    pull(s, 1., false, tx.by_keys(), tx);
    if let Some(day) = &mut s.home.activity.day {
        day.hand.pull = RETURN;
    }
}

fn open_then(s: &mut Ink) {
    if let Some(day) = &s.home.activity.day {
        let place = day.place.clone();
        let event = day.week.last_day[day.index()].clone();
        strip::show(s, place, event);
    }
}

fn bar_mark(event: &Event) -> El {
    let k = &*kit();
    let [a, b] = pair(event).unwrap_or([k.c.text_base; 2]);
    el().linear_gradient(std::f32::consts::FRAC_PI_2, [(0., a), (1., b)])
}

fn line(day: &Day, width: f32) -> El {
    let k = &*kit();

    let room = width - 2. * INSET;
    let at = |share: f32| INSET + share * room;
    let hand = at(day.hand.at.clamp(0., 1.));
    let wave = (day.hand.speed.abs() * 16.).min(13.);
    let mut out = el()
        .key("home-activity-today")
        .size(width, 58.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .cursor(rune::Cursor::ResizeEw)
        .role("slider")
        .label(t("Go back through the day"))
        .focusable(true)
        .focus_ring(1.5, -2., k.c.border_focus)
        .child(wet::tank(wet::From::Left, &day.live, hand, wave, day.phase));
    for bar in &day.bars {
        let [from, to] = [bar.from, bar.to].map(|moment| at(day.share(moment)));
        let length = (to - from).max(5.);
        let past = if day.hand.goal == day.end && day.hand.speed == 0. {
            length
        } else {
            (hand - from).clamp(0., length)
        };
        let y = 10. + 8. * bar.row as f32;
        if past > 0. {
            out = out.child(
                bar_mark(&bar.event)
                    .absolute(from, y)
                    .size(past, 5.)
                    .inert(),
            );
        }
        if past < length {
            out = out.child(
                bar_mark(&bar.event)
                    .absolute(from + past, y)
                    .size(length - past, 5.)
                    .opacity(0.25)
                    .inert(),
            );
        }
    }
    let first = day.start;
    let hours = day.span.div_ceil(HOUR);
    let every = (hours as f32 * 34. / room).ceil().max(1.) as u64;
    for hour in (0..hours).step_by(every as usize) {
        let moment = first + hour * HOUR;
        let Some(time) = time::local(moment) else {
            continue;
        };
        out = out.child(
            text(format!("{:02}", time.hour))
                .font(k.ty.mono)
                .color(k.c.text_faint)
                .absolute(at(day.share(moment)), 39.)
                .inert(),
        );
    }
    let time = time::clock(day.moment());
    let event = &day.week.last_day[day.index()];
    let value = format!("{time}, {}, {}", event.author, summary(event));
    out = out.a11y_value(value).child(
        row()
            .absolute((hand - 21.).clamp(2., (width - 44.).max(2.)), 38.)
            .size(42., 17.)
            .center()
            .fill(k.c.text_base)
            .inert()
            .child(text(time).font(k.ty.mono).color(k.c.bg_base)),
    );

    out.on_drag(move |s: &mut Ink, drag: &mut Drag, tx: &mut Tx| {
        if drag.cancelled() {
            return back(s, tx);
        }
        if drag.phase == Phase::Down {
            tx.focus("home-activity-today", false);
        }
        let share = (drag.x - INSET) / (drag.w - 2. * INSET).max(1.);
        pull(s, share, drag.phase != Phase::Up, false, tx);
    })
    .on_key(|s: &mut Ink, event, tx| {
        let Some(day) = &s.home.activity.day else {
            return false;
        };
        let step = (HOUR / 4) as f32 / day.span as f32;
        let next = match event.key {
            Key::Left => day.hand.goal - step,
            Key::Right => day.hand.goal + step,
            Key::Home => 0.,
            Key::End | Key::Escape => {
                back(s, tx);
                return true;
            }
            _ => return false,
        };
        pull(s, next, false, true, tx);
        true
    })
}

pub(in crate::tabs_home) fn featured(
    s: &Ink,
    entry: &Entry,
    width: f32,
    height: f32,
    active: Option<&chats::Activity>,
) -> El {
    let home = &s.home;
    let stacked = s.view.size[0] < 1260.;
    let k = &*kit();
    let day = home
        .activity
        .day
        .as_ref()
        .filter(|day| day.place == entry.place);
    let earlier = day.filter(|day| day.hand.goal < day.end);
    let active = active.filter(|_| earlier.is_none());
    let waiting = active.and_then(|a| a.waiting.as_ref());
    let working = active.and_then(|a| a.working.as_ref());
    let latest = entry
        .thumbnail
        .as_ref()
        .and_then(|path| home.pictures.get(path));
    let image = match day.and_then(Day::image) {
        Some(Some(image)) => Some(image),
        Some(None) if earlier.is_some() => None,
        _ if earlier.is_some() => day
            .and_then(|day| day.pictures.front()?.1.as_ref())
            .or(latest),
        _ => latest,
    };
    let mut scene = el().min_w(0.).h(height).padding(26.).center();
    scene = if stacked {
        scene.w_full()
    } else {
        scene.grow(1.)
    };
    if let Some(image) = image {
        scene = scene.child(
            el().w_full()
                .h_full()
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        );
    } else if earlier.is_some() {
        scene = scene.child(
            text(t("Preview unavailable"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    let picture = if earlier.is_some() {
        crate::widgets::keyboard_button(scene)
            .key("home-past-picture")
            .role("button")
            .label(t("Preview in History"))
            .on_press(open_then)
    } else {
        designs::open_target(scene, entry)
    };
    let mut detail = col()
        .w(if stacked { width - 2. } else { 300. })
        .h(if stacked { 254. } else { height })
        .shrink_by(0.)
        .padding(22.)
        .gap(4.)
        .child(
            text(entry.name.as_str())
                .font(ink().display)
                .w_full()
                .truncate()
                .help_when_truncated(&entry.name),
        );
    let label = if earlier.is_some() {
        t("Going back changes nothing until you open it").to_owned()
    } else {
        let pages = tn(entry.pages.max(1), "{0} page", "{0} pages");
        let ago = super::super::ago(entry.edited.max(entry.opened)).to_lowercase();
        format!("{pages}, {ago}")
    };
    detail = detail.child(text(label).font(k.ty.ui).color(k.c.text_muted).truncate());
    if let Some((_, request)) = waiting {
        detail = detail.child(agent_line(request)).child(
            text(&request.title)
                .font(k.ty.ui)
                .color(k.c.text_weak)
                .w_full()
                .truncate(),
        );
    } else if let Some(day) = day {
        let event = &day.week.last_day[day.index()];
        let clock = time::clock(event.time_ms);
        let date = if time::date(event.time_ms) == time::date(crate::requests::now()) {
            clock
        } else {
            format!("{} {clock}", time::day(event.time_ms))
        };
        detail = detail
            .child(
                row()
                    .mt(16.)
                    .gap(9.)
                    .w_full()
                    .items_center()
                    .children(event.slot.map(|_| {
                        crate::chat::agent_drop(pair(event).unwrap_or([k.c.text_base; 2]), 16.)
                    }))
                    .child(
                        text(event.author.as_str())
                            .font(k.ty.ui_medium)
                            .truncate()
                            .min_w(0.)
                            .shrink(),
                    )
                    .child(
                        text(date)
                            .font(k.ty.mono)
                            .color(k.c.text_muted)
                            .shrink_by(0.),
                    ),
            )
            .child(text(summary(event)).font(k.ty.ui).truncate().w_full());
    }
    if let Some(day) = earlier {
        detail = detail.child(
            col()
                .mt(14.)
                .gap(6.)
                .items_start()
                .child(
                    Button::new(tf(
                        "Preview in History at {0}",
                        &[&time::clock(day.moment())],
                    ))
                    .variant(ButtonVariant::Contrast)
                    .on_press(open_then)
                    .build(k)
                    .h(32.)
                    .key("home-open-then"),
                )
                .child(
                    Button::new(t("Back to now"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(back)
                        .build(k)
                        .h(32.)
                        .key("home-now"),
                ),
        );
    } else if let Some((tab, request)) = waiting {
        let (tab, id) = (*tab, request.id);
        detail = detail.child(
            row()
                .mt(8.)
                .items_center()
                .gap(10.)
                .child(
                    Button::new(t("See the changes"))
                        .variant(ButtonVariant::Contrast)
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            if tabs::activate(s, tab) {
                                chat::home::review(s, id, tx);
                            }
                        })
                        .build(k)
                        .size(124., 32.)
                        .key("home-review"),
                )
                .child(designs::more(entry)),
        );
    } else {
        let chosen = entry.clone();
        detail = detail.child(
            row()
                .mt(14.)
                .items_center()
                .gap(10.)
                .child(
                    Button::new(t("Open"))
                        .variant(ButtonVariant::Contrast)
                        .on_press(move |s: &mut Ink| open(s, &chosen))
                        .build(k)
                        .h(32.)
                        .min_w(96.)
                        .key("home-open-latest"),
                )
                .child(designs::more(entry)),
        );
    }
    if let Some((tab, request)) = working {
        let (tab, id) = (*tab, request.id);
        detail = detail.child(
            crate::widgets::keyboard_button(agent_line(request))
                .key("home-working")
                .label(format!(
                    "{} {}",
                    request.name,
                    request.status.unwrap_or_default()
                ))
                .role("button")
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if tabs::activate(s, tab) {
                        chat::open_chat(s, id, tx);
                    }
                }),
        );
    }
    let strip = match day {
        Some(day) => line(day, width - 2.),
        None => strip::today(home, entry, width - 2.),
    };
    let preview = if stacked { col() } else { row() };
    col()
        .key("home-latest")
        .w(width)
        .padding(1.)
        .border(1., k.c.border_base)
        .child(preview.w_full().child(picture).child(detail))
        .child(strip)
}

fn agent_line(request: &chat::home::Conversation) -> El {
    let k = &*kit();
    let pair = request
        .pair
        .or_else(|| ink().wet.map(|wet| wet.agent(&request.name)));
    row()
        .mt(16.)
        .gap(9.)
        .w_full()
        .items_center()
        .children(pair.map(|pair| chat::agent_drop(pair, 16.)))
        .child(text(&request.name).font(k.ty.ui_medium).truncate().shrink())
        .children(request.status.map(|status| {
            text(status)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .shrink()
        }))
}
