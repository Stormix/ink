use std::{collections::HashMap, sync::Arc};

use ink_owner::activity::{Event, Log};

#[derive(Default)]
pub struct Week {
    pub lanes: Vec<[Option<Count>; 7]>,
    pub today: Vec<Mark>,
    pub last_day: Vec<Arc<Event>>,
    pub rows: usize,
}

pub struct Count {
    pub edits: usize,
    pub last: Arc<Event>,
}

pub struct Mark {
    pub event: Arc<Event>,
    pub row: usize,
    pub current_lineage: bool,
}

impl Week {
    pub fn from_log(log: Log, latest: bool, days_ago: impl Fn(u64) -> Option<i64>) -> Self {
        let mut week = Week::default();
        let mut names = HashMap::new();
        // Keep the designer above the named agent lanes even when someone else edited first.
        week.lanes.push(Default::default());
        let mut last_day = i64::MAX;
        for event in log.events {
            let Some(age) = days_ago(event.time_ms) else {
                continue;
            };
            if latest && event.lineage == log.lineage && (0..=last_day).contains(&age) {
                if age < last_day {
                    week.last_day.clear();
                    last_day = age;
                }
                week.last_day.push(event.clone());
            }
            if !(0..=6).contains(&age) {
                continue;
            }
            let lane = if event.slot.is_none() {
                0
            } else {
                *names.entry(event.author.clone()).or_insert_with(|| {
                    week.lanes.push(Default::default());
                    week.lanes.len() - 1
                })
            };
            let slot = &mut week.lanes[lane][6 - age as usize];
            let edits = slot.as_ref().map_or(1, |count| count.edits + 1);
            *slot = Some(Count {
                edits,
                last: event.clone(),
            });
            if latest && age == 0 {
                week.today.push(Mark {
                    current_lineage: event.lineage == log.lineage,
                    event,
                    row: lane,
                });
            }
        }
        let mut rows = vec![0; week.lanes.len()];
        for (index, lane) in week.lanes.iter().enumerate() {
            if lane[6].is_some() {
                rows[index] = week.rows;
                week.rows += 1;
            }
        }
        for mark in &mut week.today {
            mark.row = rows[mark.row];
        }
        week.today.sort_by_key(|mark| mark.event.time_ms);
        week.last_day.sort_by_key(|event| event.time_ms);
        week
    }
}
