use std::f32::consts::TAU;

use rune::{El, Shape, StrokeStyle, Tx, el};

use super::{Ink, Open, picker};
use crate::{
    theme::{ink, kit},
    wet::Spring,
};

const RAYS: usize = 60;

pub(crate) struct Morph {
    radii: [Spring; RAYS],
    target: usize,
    at: f64,
    moving: bool,
}

impl Morph {
    pub(super) fn new(target: usize, at: f64) -> Self {
        Self {
            radii: outline(target).map(|r| Spring::new(r, [260., 19.])),
            target,
            at,
            moving: false,
        }
    }
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    if s.open != Some(Open::Select("tool-rectangle")) {
        s.ext.canvas_tools.shape_morph = None;
        return false;
    }
    let target = s
        .ext
        .canvas_tools
        .shape_preview
        .unwrap_or_else(|| picker::current(s));
    let Some(morph) = s.ext.canvas_tools.shape_morph.as_mut() else {
        return false;
    };
    if target != morph.target {
        morph.target = target;
        for (r, goal) in morph.radii.iter_mut().zip(outline(target)) {
            r.goal = goal;
        }
        morph.at = now;
        morph.moving = true;
    }
    if !morph.moving {
        return false;
    }
    let dt = (now - morph.at).clamp(0., 0.05) as f32;
    morph.at = now;
    morph.moving = false;
    for r in &mut morph.radii {
        morph.moving |= r.step(dt, 0.01);
    }
    if morph.moving {
        tx.wake_at(now);
    }
    true
}

fn ray(i: usize, count: usize) -> [f32; 2] {
    let (sin, cos) = (TAU * i as f32 / count as f32).sin_cos();
    [sin, -cos]
}

// Each ray intersects one side. Interpolating radii retains the outline's order during a reversal.
fn outline(shape: usize) -> [f32; RAYS] {
    std::array::from_fn(|i| {
        let [x, y] = ray(i, RAYS);
        match shape {
            0 => 24. / x.abs().max(y.abs()),
            1 => 24.,
            4 => (1.8 / (x + y).abs()).min(24.),
            _ => {
                let n = if shape == 2 { 3 } else { 10 };
                let j = i * n / RAYS;
                let vertex = |k| {
                    let r = if n == 10 && k % 2 == 1 { 0.42 } else { 1. };
                    ray(k, n).map(|p| p * r)
                };
                let [a, b] = vertex(j);
                let [c, d] = vertex(j + 1);
                24. * (a * d - b * c) / (x * (d - b) - y * (c - a))
            }
        }
    })
}

pub(super) fn preview(s: &Ink, target: usize) -> El {
    let radii = s
        .ext
        .canvas_tools
        .shape_morph
        .as_ref()
        .map_or_else(|| outline(target), |m| m.radii.map(|r| r.at));
    let points: Vec<_> = radii
        .into_iter()
        .enumerate()
        .map(|(i, r)| ray(i, RAYS).map(|v| 37. + r * v))
        .collect();
    let fill = ink()
        .wet
        .map_or(kit().c.bg_accent, |colors| colors.blue)
        .alpha(0.2);
    let shape = Shape::new().fill(points.clone(), fill).stroke_styled(
        points,
        true,
        1.5,
        StrokeStyle::new(),
        kit().c.text_base,
    );
    el().size(74., 74.).inert().shape(shape)
}
