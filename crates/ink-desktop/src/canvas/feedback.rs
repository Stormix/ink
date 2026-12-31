//! Short-lived canvas paint. Geometry and commits never wait for the springs.

use std::{ops::Range, time::Duration};

use ink_model::{Point, Rect};
use ink_scene::text::Fonts;
use rune::Tx;

use super::Gesture;
use crate::{
    geometry::{distance, from_corners},
    settings,
    state::{Ink, Tool},
    theme::ink,
    wet::Spring,
};

#[derive(Default)]
pub struct Feedback {
    page: String,
    now: f64,
    pub phase: f32,
    pub guides: Vec<Guide>,
    pub(super) gaps: Vec<(Point, Point)>,
    pub(super) distances: Vec<Option<(Point, f32)>>,
    pub dial: Option<Dial>,
    pub wash: Option<Wash>,
    pub letters: Vec<Letters>,
    writing: String,
    pub caret: Option<[Spring; 4]>,
    caret_key: Option<(usize, f32, u64)>,
}

pub struct Guide {
    pub a: Point,
    pub b: Point,
    pub gap: bool,
    pub extent: Spring,
    pub label: Option<(Point, f32)>,
}

pub struct Dial {
    pub middle: Point,
    pub start: f32,
    pub delta: f32,
    pub radius: Spring,
    pub energy: f32,
}

pub struct Wash {
    pub area: Rect,
    pub tool: Tool,
    pub level: Spring,
    pub energy: f32,
    pub alpha: f32,
    landed: Option<(String, f64)>,
}

pub struct Letters {
    pub range: Range<usize>,
    pub step: usize,
    since: Option<f64>,
}

impl Feedback {
    pub(super) fn clear_gesture(&mut self) {
        self.dial = None;
        self.guides.clear();
        self.gaps.clear();
        self.distances.clear();
        self.wash = None;
    }

    pub(super) fn turn(&mut self, middle: Point, start: f32, delta: f32) {
        let dial = self.dial.get_or_insert_with(|| Dial {
            middle,
            start,
            delta: 0.,
            radius: Spring::new(0., [260., 22.]),
            energy: 0.,
        });
        let change = crate::shapes::turned(delta - dial.delta);
        dial.energy += change.abs();
        dial.delta += change;
    }

    fn line(&mut self, a: Point, b: Point, gap: bool, label: Option<(Point, f32)>) {
        let vertical = a.x == b.x;
        let index = |p: Point| if vertical { p.x } else { p.y };
        let current = self.guides.iter_mut().find(|line| {
            line.gap == gap
                && (line.a.x == line.b.x) == vertical
                && (index(line.a) - index(a)).abs() < 0.05
                && (!gap || distance(line.a, a) < 0.05)
        });
        if let Some(line) = current {
            (line.a, line.b) = (a, b);
            line.extent.goal = 1.;
            line.label = label;
        } else {
            let mut extent = Spring::new(0., [240., 24.]);
            extent.goal = 1.;
            self.guides.push(Guide {
                a,
                b,
                gap,
                extent,
                label,
            });
        }
    }
}

impl Wash {
    fn new(area: Rect, tool: Tool) -> Self {
        Self {
            area,
            tool,
            level: Spring::new(0.1, [60., 9.]),
            energy: 0.,
            alpha: 1.,
            landed: None,
        }
    }
}

pub(super) fn land(s: &mut Ink, tool: Tool) {
    if ink().wet.is_none() || settings::reduced_motion() || matches!(tool, Tool::Note | Tool::Text)
    {
        return;
    }
    let Some(id) = s.single() else { return };
    let Some(area) = s.bounds(&s.selection) else {
        return;
    };
    let id = id.to_owned();
    let state = &mut s.canvas_ink;
    let wash = state.wash.get_or_insert_with(|| Wash::new(area, tool));
    wash.area = area;
    wash.landed = Some((id, state.now));
    wash.level.pull = [130., 16.];
}

pub(super) fn typed(s: &mut Ink) {
    if ink().wet.is_none() || settings::reduced_motion() {
        return;
    }
    let Some(writing) = &s.writing else { return };
    let Some(old) = s.shown().node(&writing.id) else {
        return;
    };
    let new = &writing.edit.text;
    let at = writing.edit.focus;
    let Some(tail) = new.get(at..) else { return };
    let Some(prefix) = old.text.strip_suffix(tail) else {
        return;
    };
    let start = prefix
        .chars()
        .zip(new[..at].chars())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    let state = &mut s.canvas_ink;
    if state.writing != writing.id {
        state.letters.clear();
        state.writing.clone_from(&writing.id);
    }
    state.letters.retain(|run| run.range.end <= start);
    state.caret_key = None;
    if start < at {
        state.letters.push(Letters {
            range: start..at,
            step: 0,
            since: None,
        });
    }
}

fn caret(s: &mut Ink, dt: f32) -> bool {
    let Some(writing) = s.writing.as_ref().filter(|w| w.edit.focus == w.edit.anchor) else {
        s.canvas_ink.caret = None;
        s.canvas_ink.caret_key = None;
        return false;
    };
    let zoom = s.view.camera.zoom;
    let key = (writing.edit.focus, zoom, s.revision());
    if s.canvas_ink.caret_key != Some(key) || s.canvas_ink.writing != writing.id {
        let shown = s.shown();
        let Some(node) = shown.node(&writing.id) else {
            return false;
        };
        let Some(area) = shown.local(&writing.id) else {
            return false;
        };
        let Some(carets) = Fonts::of(&shown.document).carets(node, area) else {
            return false;
        };
        let at = carets.at(writing.edit.focus, node.font_size);
        let half = (at.height * zoom / 14.).max(1.);
        let (x, y) = (at.x * zoom, at.y * zoom);
        let bounds = [x - half, y, x + half, y + at.height * zoom];
        let state = &mut s.canvas_ink;
        if state.writing != writing.id || state.caret_key.is_some_and(|(_, z, _)| z != zoom) {
            state.caret = None;
            state.writing.clone_from(&writing.id);
        }
        state.caret_key = Some(key);
        let edges = state
            .caret
            .get_or_insert_with(|| bounds.map(|p| Spring::new(p, [1500., 64.])));
        for (i, edge) in edges.iter_mut().enumerate() {
            edge.goal = bounds[i];
            edge.pull = if (edge.goal < edge.at) == (i < 2) {
                [1500., 64.]
            } else {
                [420., 33.]
            };
        }
    }
    let mut moving = false;
    if let Some(edges) = &mut s.canvas_ink.caret {
        for edge in edges {
            moving |= edge.step(dt, 0.02);
        }
    }
    moving
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    if ink().wet.is_none() || s.at_home {
        if !s.canvas_ink.page.is_empty() {
            s.canvas_ink = Feedback::default();
        }
        return false;
    }
    let still = settings::reduced_motion();
    let state = &mut s.canvas_ink;
    if state.page != s.page_id {
        *state = Feedback {
            page: s.page_id.clone(),
            ..Feedback::default()
        };
    }
    let dt = (now - state.now).clamp(0., 0.034) as f32;
    state.now = now;
    state.phase = (state.phase + dt) % (2. * std::f32::consts::PI);
    let mut moving = false;
    let mut changed = false;
    for guide in &mut state.guides {
        guide.extent.goal = 0.;
    }
    for (i, &(a, b)) in s.guides.iter().enumerate() {
        let label = state.distances.get(i).copied().flatten();
        state.line(a, b, false, label);
    }
    for i in 0..state.gaps.len() {
        let (a, b) = state.gaps[i];
        state.line(a, b, true, None);
    }
    state.guides.retain_mut(|guide| {
        if guide.extent.goal == 0. {
            guide.extent.pull = [500., 42.];
        }
        moving |= guide.extent.step(dt, 0.001);
        guide.extent.goal != 0. || guide.extent.at > 0.03
    });

    if let Some(dial) = &mut state.dial {
        let held = matches!(s.gesture, Gesture::Rotate { .. });
        dial.radius.goal = if held { 1. } else { 0. };
        moving |= dial.radius.step(dt, 0.001);
        dial.energy = if still {
            0.
        } else {
            dial.energy * (-7. * dt).exp()
        };
        moving |= dial.energy > 0.1;
        if !held && dial.radius.at < 0.04 {
            state.dial = None;
            changed = true;
        }
    }

    let draft = match s.gesture {
        Gesture::Draw { area, .. } if !matches!(s.tool, Tool::Note | Tool::Text) => {
            Some((area, s.tool))
        }
        Gesture::Marquee { from, to, .. } => Some((from_corners(from, to), Tool::Select)),
        _ => None,
    };
    if let Some((area, tool)) = draft {
        if state
            .wash
            .as_ref()
            .is_some_and(|wash| wash.landed.is_some() || wash.tool != tool)
        {
            state.wash = None;
        }
        let wash = state.wash.get_or_insert_with(|| Wash::new(area, tool));
        let gain = if tool == Tool::Select { 0.4 } else { 0.5 };
        wash.energy += gain
            * (area.width - wash.area.width).hypot(area.height - wash.area.height)
            * s.view.camera.zoom;
        wash.area = area;
        wash.level.goal = if tool == Tool::Select { 1. } else { 0.55 };
    }
    if let Some(wash) = &mut state.wash {
        if let Some((id, time)) = &wash.landed {
            wash.level.goal = 1.02;
            let age = (now - time) as f32;
            wash.alpha = 1. - rune::Easing::EASE.eval(((age - 0.05) / 0.8).clamp(0., 1.));
            if still
                || age >= 0.85
                || s.selection.as_slice() != std::slice::from_ref(id)
                || !matches!(s.gesture, Gesture::Idle)
            {
                state.wash = None;
                changed = true;
            } else {
                moving = true;
            }
        } else if draft.is_none() {
            state.wash = None;
            changed = true;
        }
    }
    if let Some(wash) = &mut state.wash {
        moving |= wash.level.step(dt, 0.001);
        wash.energy = if still {
            0.
        } else {
            wash.energy * (-6. * dt).exp()
        };
        moving |= wash.energy > 0.1;
    }
    if still || !s.writing.as_ref().is_some_and(|w| w.id == state.writing) {
        state.letters.clear();
    }
    state.letters.retain_mut(|run| {
        let start = *run.since.get_or_insert(now);
        let step = ((now - start) / 0.225) as usize;
        changed |= std::mem::replace(&mut run.step, step) != step;
        if step < 4 {
            tx.wake_at(start + (step + 1) as f64 * 0.225);
        }
        step < 4
    });
    moving |= caret(s, dt);
    if moving && !still {
        tx.wake_after(Duration::ZERO);
    }
    moving || changed
}
