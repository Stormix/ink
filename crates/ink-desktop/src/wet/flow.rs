use std::{cell::RefCell, collections::HashMap, sync::OnceLock};

use rune::{BoolHandler, El, ElementShader, Live, ShaderSpec, Tx, el};

use super::{Spring, name};
use crate::{settings, theme};

const LEAD: [f32; 2] = [950., 46.];
const TRAIL: [f32; 2] = [300., 25.];
const WET: [f32; 2] = [500., 44.];

struct Highlight {
    left: Spring,
    right: Spring,
    blue: Spring,
    active: bool,
    used: bool,
    live: Live<[f32; 4]>,
    speeds: Live<[f32; 4]>,
    at: f64,
}

impl Highlight {
    fn new(index: usize, now: f64) -> Self {
        Self {
            left: Spring::new(index as f32, TRAIL),
            right: Spring::new(index as f32 + 1., TRAIL),
            blue: Spring::new(0.4, WET),
            active: true,
            used: true,
            live: Live::new([index as f32, index as f32 + 1., 0.4, 0.]),
            speeds: Live::new([0.; 4]),
            at: now,
        }
    }

    fn target(&mut self, to: Option<usize>, active: bool, now: f64) {
        self.active = active;
        if let Some(to) = to {
            let forward = (to as f32) > self.left.goal;
            self.left.pull = if forward { TRAIL } else { LEAD };
            self.right.pull = if forward { LEAD } else { TRAIL };
            self.left.goal = to as f32;
            self.right.goal = to as f32 + 1.;
        }
        self.blue.pull = if active { WET } else { super::DRY };
        self.blue.goal = if active { 1. } else { 0. };
        self.at = now;
        if settings::reduced_motion() {
            self.step(now);
        }
    }

    fn step(&mut self, now: f64) -> bool {
        let dt = (now - self.at).clamp(0., 0.034) as f32;
        self.at = now;
        let moving =
            self.left.step(dt, 0.001) | self.right.step(dt, 0.001) | self.blue.step(dt, 0.005);
        self.live
            .snap([self.left.at, self.right.at, self.blue.at.clamp(0., 1.), 0.]);
        self.speeds
            .snap([self.left.speed, self.right.speed, 0., 0.]);
        moving
    }
}

thread_local! {
    static HIGHLIGHTS: RefCell<HashMap<String, Highlight>> = RefCell::default();
}

pub(super) fn frame() {
    HIGHLIGHTS.with_borrow_mut(|all| all.retain(|_, entry| std::mem::take(&mut entry.used)));
}

pub(super) fn poll(now: f64, tx: &mut Tx) -> bool {
    HIGHLIGHTS.with_borrow_mut(|all| {
        let before = all.len();
        all.retain(|_, entry| {
            if entry.step(now) {
                tx.wake_at(now);
                true
            } else {
                entry.active
            }
        });
        before != all.len()
    })
}

/// One shared highlight across the equal cells of a segment or the drawing toolbar.
pub fn segments(key: &str, vertical: bool, selected: Option<usize>, mut group: El) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let Some(ink) = theme::ink().wet else {
        return group;
    };
    let count = group.children.len();
    if count == 0 {
        return group;
    }
    let key = name(key);
    for (index, child) in group.children.iter_mut().enumerate() {
        let key = key.clone();
        *child = std::mem::replace(child, el()).chain_on_hover_change_handler(BoolHandler::any(
            move |on, tx| {
                if on {
                    let now = tx.clock();
                    HIGHLIGHTS.with_borrow_mut(|all| {
                        let mark = all
                            .entry(key.clone())
                            .or_insert_with(|| Highlight::new(selected.unwrap_or(index), now));
                        mark.target(Some(index), true, now);
                    });
                    tx.wake_at(now);
                }
            },
        ));
    }
    let live = HIGHLIGHTS.with_borrow_mut(|all| {
        all.get_mut(&key).map(|mark| {
            mark.used = true;
            (mark.live.clone(), mark.speeds.clone())
        })
    });
    let group = group.chain_on_hover_change_handler(BoolHandler::any(move |on, tx| {
        if !on {
            HIGHLIGHTS.with_borrow_mut(|all| {
                if let Some(mark) = all.get_mut(&key) {
                    mark.target(selected, false, tx.clock());
                    tx.wake_at(tx.clock());
                }
            });
        }
    }));
    let Some((live, speeds)) = live else {
        return group;
    };
    let base = if vertical {
        theme::kit().c.layer_01
    } else {
        theme::ink().field
    };
    group.shader(
        ElementShader::new(SPEC.get_or_init(|| ShaderSpec::new(include_str!("flow.wgsl"))))
            .live_vec4(&live)
            .uniform_vec4([
                count as f32,
                if vertical { 1. } else { 0. },
                if selected.is_some() { 1. } else { 0. },
                0.,
            ])
            .uniform_color(base)
            .uniform_color(ink.chosen)
            .uniform_color(ink.deep)
            .uniform_color(ink.blue)
            .uniform_color(ink.edge)
            .live_vec4(&speeds),
    )
}
