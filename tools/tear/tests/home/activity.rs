use std::sync::Arc;

use ink_owner::{
    ACTIVITY_PALETTE,
    activity::{Action, Event, Log},
};
use tear_pbt::prelude::*;

use super::week::Week;

fn edit(time_ms: u64, author: &str, slot: Option<usize>, lineage: u64) -> Arc<Event> {
    Arc::new(Event {
        time_ms,
        revision: 1,
        lineage,
        author: author.into(),
        slot,
        palette: ACTIVITY_PALETTE,
        action: Action::Edit,
        added: 0,
        changed: 1,
        removed: 0,
        pages_changed: false,
        renamed: false,
        comments_changed: false,
    })
}

#[test]
fn scrub_the_latest_recorded_day_in_this_lineage_even_after_a_week() {
    let mut log = Log::default();
    log.lineage = 2;
    let first = edit(21, "You", None, 2);
    let last = edit(29, "Ink", Some(0), 2);
    log.events.extend([
        edit(10, "You", None, 2),
        last.clone(),
        first.clone(),
        edit(30, "You", None, 1),
    ]);
    let age = |ms| Some(11 - (ms / 10) as i64);
    let week = Week::from_log(log.clone(), true, age);
    assert!(week.today.is_empty());
    assert!(week.lanes.iter().flatten().all(Option::is_none));
    assert_eq!(week.last_day.len(), 2);
    assert!(Arc::ptr_eq(&week.last_day[0], &first));
    assert!(Arc::ptr_eq(&week.last_day[1], &last));
    assert!(Week::from_log(log, false, age).last_day.is_empty());
}

#[test]
fn reconnecting_names_keep_a_lane_and_each_preview_keeps_its_own_event() {
    let mut log = Log::default();
    log.lineage = 2;
    let earlier = edit(10, "Blue", Some(0), 1);
    let later = edit(30, "Blue", Some(2), 2);
    log.events.extend([
        earlier.clone(),
        later.clone(),
        edit(20, "You", None, 2),
        edit(40, "You", Some(1), 2),
    ]);
    let week = Week::from_log(log, true, |_| Some(0));
    assert_eq!(week.rows, 3);
    assert_eq!(
        week.today.iter().map(|m| m.row).collect::<Vec<_>>(),
        [1, 0, 1, 2]
    );
    assert!(Arc::ptr_eq(&week.today[0].event, &earlier));
    assert!(Arc::ptr_eq(&week.today[2].event, &later));
    assert!(!week.today[0].current_lineage);
    assert!(week.today[2].current_lineage);
    let blue = week.lanes[1][6].as_ref().unwrap();
    assert_eq!(blue.edits, 2);
    assert_eq!(blue.last.slot, Some(2));
}

#[tear_pbt::test]
fn seven_local_dates_end_today_even_when_a_day_is_short(hour: u8, latest: bool) {
    let hour = u64::from(hour % 24);
    let mut log = Log::default();
    // Day 4 has only 23 hours. The first and last dates fall outside this week's seven cells.
    for day in 1..=9 {
        let start = 24 * day - u64::from(day > 4);
        log.events.push_back(edit(
            start + hour.min(if day == 4 { 22 } else { 23 }),
            "You",
            None,
            1,
        ));
    }
    log.events.push_back(edit(0, "Unknown", Some(1), 1));
    let week = Week::from_log(log, latest, |hour| {
        let date = (hour + u64::from(hour >= 119)) / 24;
        (hour != 0).then_some(8 - date as i64)
    });
    prop_assert_eq!(week.lanes.len(), 1);
    for (i, cell) in week.lanes[0].iter().enumerate() {
        let day = i as u64 + 2;
        let start = 24 * day - u64::from(day > 4);
        let count = cell.as_ref().unwrap();
        prop_assert_eq!(count.edits, 1);
        prop_assert_eq!(
            count.last.time_ms,
            start + hour.min(if day == 4 { 22 } else { 23 })
        );
    }
    prop_assert_eq!(week.today.len(), usize::from(latest));
}
