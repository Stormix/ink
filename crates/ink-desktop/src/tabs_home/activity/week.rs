use std::{collections::HashMap, sync::Arc};

use ink_owner::activity::{Event, Log};

#[derive(Default)]
pub struct Week {
    pub lanes: Vec<[Option<Count>; 7]>,
    pub today: Vec<Mark>,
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
        for event in log.events {
            let Some(age @ 0..=6) = days_ago(event.time_ms) else {
                continue;
            };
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
        week
    }
}
