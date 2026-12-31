//! Home shows summaries only. Opening a mark resolves it again against the tab's own log.

mod day;
mod strip;
mod week;

pub(super) use day::featured;
pub(super) use strip::{overlay, today, week};

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use ink_owner::{
    Place,
    activity::{ActivityStamp, Log},
};
use rune_kit::DateValue;

use crate::{extensions::history::time, state::Ink, tabs};
use week::Week;

#[derive(Default)]
pub(super) struct Cache {
    generation: u64,
    calendar: Option<(DateValue, i32)>,
    saved: HashMap<Place, (ActivityStamp, bool, Arc<Week>)>,
    visible: HashMap<Place, Arc<Week>>,
    live: HashMap<Place, (u64, u64)>,
    checking: Option<Arc<()>>,
    next_disk: f64,
    next_live: f64,
    tip: Option<strip::Tip>,
    day: Option<day::Day>,
    featured: Option<Place>,
}

impl Cache {
    pub(super) fn poll_day(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        self.day.as_mut().is_some_and(|day| day.poll(now, tx))
    }

    pub(super) fn invalidate(&mut self) {
        self.generation += 1;
        self.checking = None;
        self.next_disk = 0.;
        self.next_live = 0.;
        self.visible.clear();
        self.live.clear();
        self.tip = None;
        self.day = None;
        self.featured = None;
    }

    fn publish(&mut self, place: Place, week: Arc<Week>) {
        if let Some(tip) = &mut self.tip
            && let Some(previous) = self.visible.get(&place)
            && !tip.refresh(&place, previous, &week)
        {
            self.tip = None;
        }
        self.visible.insert(place, week);
    }
}

fn calendar() -> Option<(DateValue, i32)> {
    let now = time::local(crate::requests::now())?;
    Some((
        DateValue::new(now.year, now.month as u8, now.day as u8)?,
        now.offset,
    ))
}

fn summarize(log: Log, latest: bool, today: DateValue) -> Arc<Week> {
    Arc::new(Week::from_log(log, latest, |ms| {
        let local = time::local(ms)?;
        let date = DateValue::new(local.year, local.month as u8, local.day as u8)?;
        Some(date.days_until(today))
    }))
}

pub(crate) fn poll_activity(s: &mut Ink, now: f64) -> bool {
    refresh(s, now) | day::sync(s)
}

fn refresh(s: &mut Ink, now: f64) -> bool {
    if !s.home.loaded || s.home.reading_entries || now < s.home.activity.next_live {
        return false;
    }
    let Some(day) = calendar() else { return false };
    let changed = s.home.activity.calendar != Some(day);
    if changed {
        s.home.activity.invalidate();
        s.home.activity.saved.clear();
        s.home.activity.calendar = Some(day);
    }
    s.home.activity.next_live = now + 1.;
    let latest = s
        .home
        .entries
        .iter()
        .filter(|e| !e.missing && e.opened != 0)
        .max_by_key(|e| e.opened)
        .map(|e| e.place.clone());
    s.home.activity.featured.clone_from(&latest);
    let redraw = live(s, latest.clone(), day);
    if s.home.activity.checking.is_none() && now >= s.home.activity.next_disk {
        saved(s, latest, day, now);
    }
    changed || redraw
}

fn live(s: &mut Ink, latest: Option<Place>, day: (DateValue, i32)) -> bool {
    let generation = s.home.activity.generation;
    let mut stamps = HashMap::new();
    let mut work = Vec::new();
    for owner in tabs::owners(s) {
        let (Some(place), Some(stamp)) = (owner.status().place, owner.activity_stamp()) else {
            continue;
        };
        if s.home.activity.live.get(&place) != Some(&stamp)
            && let Ok(log) = owner.activity()
        {
            work.push((place.clone(), log, stamp));
        }
        stamps.insert(place, stamp);
    }
    let cache = &mut s.home.activity;
    let closed = cache.live.keys().any(|place| !stamps.contains_key(place));
    if closed {
        cache
            .visible
            .retain(|place, _| !cache.live.contains_key(place) || stamps.contains_key(place));
        cache.next_disk = 0.;
    }
    let mut redraw = closed;
    for (place, _, (_, lineage)) in &work {
        cache.saved.remove(place);
        if cache.live.get(place).map(|(_, old)| old) != Some(lineage) {
            redraw |= cache.visible.remove(place).is_some();
        }
    }
    cache.live = stamps;
    if !work.is_empty() {
        s.link.run(
            move || {
                work.into_iter()
                    .map(|(place, log, stamp)| {
                        let week = summarize(log, latest.as_ref() == Some(&place), day.0);
                        (place, stamp, week)
                    })
                    .collect::<Vec<_>>()
            },
            move |s, results, _| {
                if !s.at_home || s.home.activity.generation != generation || calendar() != Some(day)
                {
                    return;
                }
                for (place, stamp, week) in results {
                    let current = tabs::owners(s).any(|owner| {
                        owner.status().place.as_ref() == Some(&place)
                            && owner.activity_stamp() == Some(stamp)
                    });
                    if current && s.home.activity.live.get(&place) == Some(&stamp) {
                        s.home.activity.publish(place, week);
                    }
                }
            },
        );
    }
    redraw
}

fn saved(s: &mut Ink, latest: Option<Place>, day: (DateValue, i32), now: f64) {
    let Ok(library) = s.library.clone() else {
        return;
    };
    let cache = &mut s.home.activity;
    let generation = cache.generation;
    let current = Arc::downgrade(cache.checking.insert(Arc::new(())));
    cache.next_disk = now + 30.;
    let mut places: Vec<_> = s
        .home
        .entries
        .iter()
        .filter(|e| !e.missing && !cache.live.contains_key(&e.place))
        .map(|e| e.place.clone())
        .collect();
    if let Some(first) = latest.as_ref()
        && let Some(index) = places.iter().position(|place| place == first)
    {
        places.swap(index, 0);
    }
    let wanted: HashSet<_> = places.iter().cloned().collect();
    cache.saved.retain(|place, _| wanted.contains(place));
    let known = cache.saved.clone();
    let link = s.link.clone();
    s.link.run(
        move || {
            for place in places {
                if current.strong_count() == 0 {
                    break;
                }
                let stamp = library.activity_stamp(&place);
                let first = latest.as_ref() == Some(&place);
                let summary = stamp.and_then(|stamp| {
                    if let Some((old, detailed, week)) = known.get(&place)
                        && *old == stamp
                        && *detailed == first
                    {
                        return Some((stamp, week.clone()));
                    }
                    let log = library.saved_activity(&place)?;
                    let week = summarize(log, first, day.0);
                    (library.activity_stamp(&place) == Some(stamp)).then_some((stamp, week))
                });
                link.post(Box::new(move |s, _| {
                    if !s.at_home
                        || s.home.activity.generation != generation
                        || calendar() != Some(day)
                        || tabs::owners(s)
                            .any(|owner| owner.status().place.as_ref() == Some(&place))
                    {
                        return;
                    }
                    let cache = &mut s.home.activity;
                    if let Some((stamp, week)) = summary {
                        cache.publish(place.clone(), week.clone());
                        cache.saved.insert(place, (stamp, first, week));
                    } else {
                        cache.publish(place.clone(), Arc::default());
                        cache.saved.remove(&place);
                    }
                }));
            }
        },
        move |s, (), _| {
            if s.home.activity.generation == generation {
                s.home.activity.checking = None;
            }
        },
    );
}
