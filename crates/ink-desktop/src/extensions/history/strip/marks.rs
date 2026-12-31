use std::{collections::HashMap, sync::Arc};

use ink_owner::activity::Event;

pub const SPAN: u64 = 30 * 60_000;
pub const WIDTH: f32 = 185.;
pub const TRACK: f32 = 117.;
pub const RULER: f32 = 316.;

pub fn ruler_x(index: usize, count: usize) -> f32 {
    if count <= 1 {
        RULER
    } else {
        RULER * index as f32 / (count - 1) as f32
    }
}

pub fn ruler_step(x: f32, count: usize) -> usize {
    ((x / RULER).clamp(0., 1.) * count.saturating_sub(1) as f32).round() as usize
}

pub fn fits(page_end: f32, zoom_start: f32, ask: Option<(f32, f32)>) -> bool {
    let start = page_end.round() + 8.;
    let end = start + WIDTH + 8.;
    end <= zoom_start && ask.is_none_or(|(left, right)| end <= left || start >= right + 8.)
}

#[derive(Clone)]
pub enum Mark {
    Edit(Arc<Event>),
    Checkpoint {
        id: String,
        name: String,
        created: u64,
        revision: u64,
    },
}

impl Mark {
    pub fn time(&self) -> u64 {
        match self {
            Self::Edit(e) => e.time_ms,
            Self::Checkpoint { created, .. } => *created,
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Edit(a), Self::Edit(b)) => Arc::ptr_eq(a, b),
            (Self::Checkpoint { id: a, .. }, Self::Checkpoint { id: b, .. }) => a == b,
            _ => false,
        }
    }
}

pub struct Spot {
    pub mark: Mark,
    pub x: f32,
    pub y: f32,
}

#[derive(Default)]
pub struct Lane {
    pub name: String,
    pub dots: Vec<usize>,
}

#[derive(Default)]
pub struct Plot {
    pub end: u64,
    pub lanes: Vec<Lane>,
    pub spots: Vec<Spot>,
    pub dots: Vec<usize>,
    pub reconnect: bool,
    pub height: f32,
}

impl Plot {
    pub fn new(end: u64, marks: impl Iterator<Item = Mark>) -> Self {
        let mut plot = Self {
            end,
            ..Self::default()
        };
        plot.lanes.push(Lane {
            name: "You".into(),
            ..Lane::default()
        });
        let mut names = HashMap::new();
        let mut recent: Vec<_> = marks
            .filter(|m| {
                let ms = m.time();
                ms > 0 && (end.saturating_sub(SPAN)..=end).contains(&ms)
            })
            .collect();
        recent.sort_by_key(Mark::time);
        for mark in recent {
            let row = if let Mark::Edit(e) = &mark
                && let Some(slot) = e.slot
            {
                let (row, first) = *names.entry(e.author.clone()).or_insert_with(|| {
                    plot.lanes.push(Lane {
                        name: e.author.clone(),
                        ..Lane::default()
                    });
                    (plot.lanes.len() - 1, slot)
                });
                plot.reconnect |= slot != first;
                row
            } else {
                0
            };
            let x = (TRACK * (1. - (end - mark.time()) as f32 / SPAN as f32)).round();
            let lane = &mut plot.lanes[row];
            if lane.dots.last().is_some_and(|&i| plot.spots[i].x == x) {
                lane.dots.pop();
            }
            lane.dots.push(plot.spots.len());
            plot.spots.push(Spot {
                mark,
                x,
                y: row as f32,
            });
        }
        let step = (20. / plot.lanes.len() as f32).min(6.);
        plot.height = (step - 2.).clamp(1., 4.);
        // Keep every mark reachable by keyboard, even when several share a pixel.
        let mut covered = [[false; TRACK as usize + 1]; 20];
        for (i, spot) in plot.spots.iter_mut().enumerate().rev() {
            spot.y = (spot.y * step).floor().min(19.);
            if matches!(spot.mark, Mark::Checkpoint { .. }) {
                spot.y = 18.;
            }
            let pixel = &mut covered[spot.y as usize][spot.x as usize];
            if !*pixel {
                *pixel = true;
                plot.dots.push(i);
            }
        }
        plot.dots.reverse();
        plot
    }

    pub fn nearest(&self, x: f32, y: f32) -> Option<usize> {
        self.spots
            .iter()
            .enumerate()
            .rev()
            .min_by_key(|(_, spot)| {
                let dx = x - (10. + spot.x + 1.5);
                let dy = y - (6. + spot.y + self.height * 0.5);
                ((dx * dx + dy * dy) * 100.) as u32
            })
            .map(|(i, _)| i)
    }
}
