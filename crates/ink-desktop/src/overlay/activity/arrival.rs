//! A commit is visible and editable immediately. Only its paint arrives in sequence.

use std::{
    collections::HashSet,
    f32::consts::{FRAC_PI_2, PI, TAU},
};

use ink_model::Kind;
use rune::{Color, El, Live, Shape, ShapeGradient, el};

use super::{EDIT_SHOWN, Edit, FADE_OUT, Ink, on_screen, outermost, progress, style, toward};

const DRY: f64 = 0.62;
const ROW: f64 = 0.9;
const MAX_PIECES: usize = 20;

type Quad = [[f32; 2]; 4];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    Sheet,
    Picture,
    Piece,
}

impl Surface {
    fn duration(self) -> f64 {
        match self {
            Self::Sheet => 0.5,
            Self::Picture => 0.42,
            Self::Piece => 0.26,
        }
    }
}

pub(super) struct Arrival {
    pub(super) id: String,
    pair: [Color; 2],
    from: f64,
    surface: Surface,
    opacity: Live<f32>,
}

impl Arrival {
    pub(super) fn end(&self) -> f64 {
        self.from + (self.surface.duration() * 0.8 + DRY).max(ROW)
    }

    pub(super) fn row(&self, width: f32, height: f32) -> El {
        let [a, b] = self.pair;
        el().absolute(0., 0.)
            .size(width, height)
            .linear_gradient(
                FRAC_PI_2,
                [(0., a.alpha(150. / 255.)), (1., b.alpha(60. / 255.))],
            )
            .live_opacity(&self.opacity)
    }
}

impl Drop for Arrival {
    fn drop(&mut self) {
        // A live row can outlast the event when another edit supersedes this one.
        self.opacity.set(0.);
    }
}

pub(super) fn sequence(s: &Ink, added: &[String], pair: [Color; 2], now: f64) -> Vec<Arrival> {
    let scene = s.shown();
    let mut ids = HashSet::new();
    let mut layers: Vec<_> = added
        .iter()
        .filter(|id| ids.insert(*id) && scene.item(id).is_some_and(|item| item.visible))
        .cloned()
        .collect();
    if layers.len() > MAX_PIECES {
        let roots: Vec<_> = layers
            .iter()
            .filter_map(|id| scene.ancestry(id).last().map(str::to_owned))
            .collect();
        layers = outermost(s, &roots);
        layers.truncate(MAX_PIECES);
    }
    let mut delay = 0.;
    let mut arrivals = Vec::with_capacity(layers.len());
    for id in layers {
        let Some(node) = scene.node(&id) else {
            continue;
        };
        let (surface, gap) = if scene.parent(&id).is_none() && crate::edit::is_open_frame(node) {
            (Surface::Sheet, 0.44)
        } else if node.images().next().is_some() {
            (Surface::Picture, 0.36)
        } else if node.design.prototype.contains_key("states") {
            (Surface::Piece, 0.40)
        } else if node.kind == Kind::Group {
            (Surface::Piece, 0.16)
        } else if node.width.min(node.height) <= 2. {
            (Surface::Piece, 0.05)
        } else {
            (Surface::Piece, 0.13)
        };
        arrivals.push(Arrival {
            id,
            pair,
            from: delay,
            surface,
            opacity: Live::new(0.),
        });
        delay += gap;
    }
    // Keep an entire batch inside the lifetime of the existing activity mark.
    let budget = EDIT_SHOWN - FADE_OUT - Surface::Sheet.duration() * 0.8 - DRY;
    let pace = budget / delay.max(budget);
    for arrival in &mut arrivals {
        arrival.from = now + arrival.from * pace;
    }
    arrivals
}

pub(super) fn paint(s: &Ink, mut shape: Shape, edit: &Edit, now: f64) -> Shape {
    let fade = progress(now, FADE_OUT, edit.until);
    let mut marker = None;
    for a in &edit.arrivals {
        if now < a.from {
            continue;
        }
        a.opacity.set((1. - progress(a.from, ROW, now)) * fade);
        if now >= a.end() {
            continue;
        }
        let Some(quad) = on_screen(s, &a.id) else {
            continue;
        };
        let duration = a.surface.duration();
        let shown = (1. - progress(a.from + duration * 0.8, DRY, now)).powf(1.5) * fade;
        let u = progress(a.from, duration, now);
        let sheet = a.surface == Surface::Sheet;
        if shown > 0. {
            let glow = a.pair[0].alpha(0.28 * shown);
            shape = shape.stroke_styled(quad, true, 6., style(), glow);
            shape = outline(shape, quad, a.pair, shown);
        }
        if shown > 0. && (u < 1. || a.surface == Surface::Piece) {
            let wash = Wash::new(quad, sheet, u, now - a.from);
            let mut mask = wash.front(u, 2.4, 0.);
            if u > 0. && u < 1. {
                marker = Some((mask[7], a.pair, shown, u));
            }
            if a.surface == Surface::Piece {
                mask.extend([wash.at(1., 0.), wash.at(0., 0.)]);
            } else {
                let tail = ((u - 0.16) / 0.84).max(0.);
                mask.extend(wash.front(tail, 2.2, 2.).into_iter().rev());
            }
            let alpha = if sheet { 0.8 } else { 0.92 };
            shape = shape.fill_gradient(mask, gradient(quad, a.pair, shown * alpha));
        }
    }
    if let Some(([x, y], [a, b], alpha, u)) = marker {
        let radius = 8. * (PI * u).sin().sqrt();
        let drop = (0..24)
            .map(|i| {
                let angle = TAU * i as f32 / 24.;
                let r = radius * (1. + 0.13 * (3. * angle + 6. * u).sin());
                [x + r * angle.cos(), y + r * angle.sin()]
            })
            .collect::<Vec<_>>();
        let ink = ShapeGradient::linear(
            [x - radius, y - radius],
            [x + radius, y + radius],
            [(0., a.alpha(alpha)), (1., b.alpha(alpha))],
        );
        shape = shape.fill_gradient(drop, ink);
    }
    shape
}

fn gradient([a, _, c, _]: Quad, [start, end]: [Color; 2], alpha: f32) -> ShapeGradient {
    ShapeGradient::linear(a, c, [(0., start.alpha(alpha)), (1., end.alpha(alpha))])
}

pub(super) fn outline(mut shape: Shape, quad: Quad, pair: [Color; 2], alpha: f32) -> Shape {
    let edge = super::brackets(quad, 2.).map(|arm| arm[1]);
    let ink = gradient(quad, pair, alpha);
    for i in 0..4 {
        let j = (i + 1) % 4;
        shape = shape.fill_gradient([quad[i], quad[j], edge[j], edge[i]], ink.clone());
    }
    shape
}

/// Layer-local coordinates keep the front attached when a sheet is turned or flipped.
struct Wash {
    origin: [f32; 2],
    across: [f32; 2],
    along: [f32; 2],
    depth: f32,
    amplitude: f32,
    phase: f32,
}

impl Wash {
    fn new([a, b, c, d]: Quad, sheet: bool, u: f32, age: f64) -> Self {
        let horizontal = !sheet && toward(a, b).1 > 1.2 * toward(a, d).1;
        let (origin, side, top) = if horizontal { (a, d, b) } else { (d, c, a) };
        let depth = toward(origin, top).1;
        let amplitude = (depth * 0.18).min(if sheet { 16. } else { 7. }) * (PI * u).sin();
        Self {
            origin,
            across: [side[0] - origin[0], side[1] - origin[1]],
            along: [top[0] - origin[0], top[1] - origin[1]],
            depth,
            amplitude,
            phase: age as f32 * 2.,
        }
    }

    fn at(&self, u: f32, v: f32) -> [f32; 2] {
        std::array::from_fn(|i| self.origin[i] + u * self.across[i] + v * self.along[i])
    }

    fn front(&self, u: f32, power: f32, offset: f32) -> Vec<[f32; 2]> {
        let e = 1. - (1. - u).powf(power);
        let t = self.phase + offset;
        (0..=14)
            .map(|i| {
                let x = i as f32 / 14.;
                let wave = 0.6 * (7. * x + 6. * t).sin() + 0.4 * (13. * x - 9. * t).sin();
                let depth = e * self.depth + self.amplitude * (2. * e - 1. + wave);
                self.at(x, (depth / self.depth).clamp(0., 1.))
            })
            .collect()
    }
}
