use std::f32::consts::{PI, TAU};

use ink_model::Rect;
use rune::{Color, El, LineCap, Shape, ShapeGradient, StrokeStyle, el, row, text};

use crate::{
    canvas::{
        Gesture,
        feedback::{Dial, Guide, Wash},
    },
    canvas_tools::PolygonTool,
    geometry::{center, distance},
    settings, shapes,
    state::{Ink, Tool},
    theme::{Wet, ink, kit},
};

pub(super) fn draw(s: &Ink) -> Vec<El> {
    let state = &s.canvas_ink;
    let Some(wet) = ink().wet else { return vec![] };
    if state.guides.is_empty() && state.wash.is_none() && state.dial.is_none() {
        return vec![];
    }
    let mut shape = Shape::new();
    let mut out = vec![];
    if let Some(wash) = &state.wash {
        shape = draft(shape, s, wash, wet);
    }
    let selected = match s.gesture {
        Gesture::Draw { area, .. } => Some(area),
        _ => s.bounds(&s.selection),
    };
    if let (Some(dial), Some(bounds)) = (&state.dial, selected) {
        shape = turn(shape, &mut out, s, dial, bounds, wet);
    }
    for guide in &state.guides {
        shape = line(shape, &mut out, s, guide, selected, wet);
    }
    let [w, h] = s.view.size;
    out.insert(
        0,
        el().key("canvas/ink")
            .absolute(0., 0.)
            .size(w, h)
            .shape(shape)
            .inert(),
    );
    out
}

fn gradient(wet: Wet, [x, y, w, h]: [f32; 4], alpha: f32) -> ShapeGradient {
    ShapeGradient::linear(
        [x, y],
        [x + w, y + h],
        [
            (0., wet.deep.alpha(alpha)),
            (0.62, wet.blue.alpha(alpha)),
            (1., wet.edge.alpha(alpha)),
        ],
    )
}

fn draft(mut shape: Shape, s: &Ink, wash: &Wash, wet: Wet) -> Shape {
    let rect @ [x, y, w, h] = s.view.rect(wash.area);
    if wash.tool == Tool::Polygon && s.ext.canvas_tools.polygon == PolygonTool::Line {
        let length = w.hypot(h);
        if length == 0. {
            return shape;
        }
        let (a, b) = if s.ext.canvas_tools.line_descends {
            ([x, y], [x + w, y + h])
        } else {
            ([x, y + h], [x + w, y])
        };
        let width = 3. * s.view.camera.zoom;
        let along = width / (2. * length);
        let dx = (a[1] - b[1]) * along;
        let dy = (b[0] - a[0]) * along;
        let edge = |p: [f32; 2], side: f32| [p[0] + dx * side, p[1] + dy * side];
        shape = shape.fill_gradient(
            [edge(a, 1.), edge(a, -1.), edge(b, -1.), edge(b, 1.)],
            gradient(wet, rect, wash.alpha),
        );
        let dry = (2. * wash.level.at - 1.).clamp(0., 1.);
        if dry > 0. {
            shape = shape.line(
                a,
                b,
                width * dry,
                LineCap::Butt,
                kit().c.text_base.alpha(wash.alpha),
            );
        }
        return shape;
    }
    if w <= 1. || h <= 1. {
        return shape;
    }
    let sweep = wash.tool == Tool::Select;
    let held = matches!(s.gesture, Gesture::Draw { .. });
    let depth = if sweep {
        h - (h * 0.5).min(9.)
    } else {
        h * wash.level.at.clamp(0., 1.)
    };
    let wave = if settings::reduced_motion() {
        0.
    } else if sweep {
        (0.25 * wash.energy).clamp(1.2, 9.).min(h * 0.2)
    } else {
        (0.2 * wash.energy + 10. * wash.level.speed.abs())
            .clamp(1.5, 20.)
            .min(h * 0.2)
    };
    let phase = s.canvas_ink.phase;
    let hull: Vec<_> = match wash.tool {
        Tool::Ellipse => (0..64)
            .map(|i| {
                let (sin, cos) = (TAU * i as f32 / 64.).sin_cos();
                [x + w * (0.5 + cos / 2.), y + h * (0.5 + sin / 2.)]
            })
            .collect(),
        Tool::Polygon => shapes::polygon_outline(s, w, h)
            .into_iter()
            .map(|p| [x + p.x, y + p.y])
            .collect(),
        _ => vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
    };
    if held {
        shape = shape.fill(hull.clone(), wet.draft_ground());
    }
    let mut surface = (0..=16)
        .map(|i| {
            let u = i as f32 / 16.;
            let ripple = 0.6 * (7. * u + 6. * phase).sin() + 0.4 * (13. * u - 9. * phase).sin();
            [x + u * w, y + h - (depth + wave * ripple).clamp(0., h)]
        })
        .collect::<Vec<_>>();
    surface.extend([[x + w, y + h], [x, y + h]]);
    if wash.tool == Tool::Polygon && s.ext.canvas_tools.polygon == PolygonTool::Star {
        // The star is concave. Clip each triangle against the same wave and gradient.
        let center = [x + w / 2., y + h / 2.];
        for (&a, &b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
            let part = clipped(surface.clone(), &[center, a, b]);
            if part.len() >= 3 {
                shape = shape.fill_gradient(part, gradient(wet, rect, wash.alpha));
            }
        }
        surface.clear();
    } else if matches!(wash.tool, Tool::Ellipse | Tool::Polygon) {
        surface = clipped(surface, &hull);
    }
    if surface.len() >= 3 {
        shape = shape.fill_gradient(
            surface,
            gradient(wet, rect, if sweep { 0.34 } else { wash.alpha }),
        );
    }
    if sweep {
        return shape.stroke_styled(
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
            true,
            1.,
            StrokeStyle::new(),
            wet.line,
        );
    }
    if held {
        let arms = [
            [x, y, -1., -1.],
            [x + w, y, 1., -1.],
            [x + w, y + h, 1., 1.],
            [x, y + h, -1., 1.],
        ]
        .map(|[a, b, i, j]| {
            [
                [a - 5. * i, b + 5. * j],
                [a + 5. * i, b + 5. * j],
                [a + 5. * i, b - 5. * j],
            ]
        });
        shape = super::brackets(shape, arms, 1.5, Color::WHITE);
    }
    shape
}

/// Clip the wavy front to the convex boundary of the draft, in screen coordinates.
fn clipped(mut points: Vec<[f32; 2]>, hull: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut next = Vec::new();
    for (&a, &b) in hull.iter().zip(hull.iter().cycle().skip(1)) {
        let Some(mut prev) = points.last().copied() else {
            break;
        };
        let side = |p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let mut d = side(prev);
        for &p in &points {
            let e = side(p);
            if (d < 0.) != (e < 0.) {
                let t = d / (d - e);
                next.push([
                    prev[0] + t * (p[0] - prev[0]),
                    prev[1] + t * (p[1] - prev[1]),
                ]);
            }
            if e >= 0. {
                next.push(p);
            }
            prev = p;
            d = e;
        }
        std::mem::swap(&mut points, &mut next);
        next.clear();
    }
    points
}

pub(super) fn distance_tag(distance: f32, at: [f32; 2], wet: Wet) -> El {
    tag(
        super::number(distance.round()),
        at,
        wet.blue,
        Color::WHITE,
        16.,
    )
}

fn tag(label: String, [x, y]: [f32; 2], fill: Color, fg: Color, height: f32) -> El {
    let w = height - 6. + 6.7 * label.chars().count() as f32;
    row()
        .absolute(x - w / 2., y - height / 2.)
        .size(w, height)
        .center()
        .fill(fill)
        .child(text(label).font(kit().ty.mono).color(fg))
        .inert()
}

fn turn(
    mut shape: Shape,
    out: &mut Vec<El>,
    s: &Ink,
    dial: &Dial,
    bounds: Rect,
    wet: Wet,
) -> Shape {
    let [x, y] = s.view.to_screen(dial.middle);
    let [_, _, w, h] = s.view.rect(
        s.single()
            .and_then(|id| s.shown().local(id))
            .unwrap_or(bounds),
    );
    let radius = (0.36 * w.min(h)).clamp(30., 74.) * dial.radius.at.clamp(0., 1.1);
    let sweep = dial.delta.clamp(-359.9, 359.9);
    let at = |u: f32, r: f32| {
        let (sin, cos) = (dial.start + sweep * u).to_radians().sin_cos();
        [x + sin * r, y - cos * r]
    };
    let steps = ((sweep.abs() / 6.).ceil() as usize).max(2);
    let mut sector = vec![[x, y]];
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let ripple = (0.35 * dial.energy).min(7.)
            * (9. * u + 13. * s.canvas_ink.phase).sin()
            * (PI * u).sin();
        sector.push(at(u, radius + ripple));
    }
    let r = radius + 3.;
    let rect = [x - r, y - r, 2. * r, 2. * r];
    shape = shape
        .rounded_rect(rect, r, wet.turn_ground())
        .fill_gradient(sector, gradient(wet, rect, 1.))
        .line(
            [x, y],
            at(0., radius),
            1.,
            LineCap::Butt,
            Color::WHITE.alpha(0.55),
        )
        .line([x, y], at(1., radius + 8.), 2., LineCap::Butt, Color::WHITE);
    if matches!(s.gesture, Gesture::Rotate { .. }) {
        let degrees = shapes::turned(dial.start + dial.delta);
        out.push(tag(
            format!("{}°", super::number(degrees.round())),
            at(1., radius + 24.),
            Color::WHITE,
            Color::BLACK,
            18.,
        ));
    }
    shape
}

fn line(
    mut shape: Shape,
    out: &mut Vec<El>,
    s: &Ink,
    guide: &Guide,
    selected: Option<Rect>,
    wet: Wet,
) -> Shape {
    let (a, b) = (guide.a, guide.b);
    let vertical = a.x == b.x;
    let axis = usize::from(vertical);
    let [from, to] = [a, b].map(|p| s.view.to_screen(p));
    let at = |along: f32, across: f32| {
        if vertical {
            [from[0] + across, along]
        } else {
            [along, from[1] + across]
        }
    };
    let (lo, hi) = (from[axis], to[axis]);
    let middle = (lo + hi) / 2.;
    let anchor = if guide.gap {
        middle
    } else {
        selected.map_or(middle, |r| {
            s.view.to_screen(center(r))[axis].clamp(lo.min(hi), lo.max(hi))
        })
    };
    let v = guide.extent.at.clamp(0., 1.04);
    let [start, end] = [lo, hi].map(|n| anchor + (n - anchor) * v);
    let wave = (guide.extent.speed.abs() * 0.5).min(5.);
    let points: Vec<_> = (0..=16)
        .map(|i| {
            let u = i as f32 / 16.;
            at(
                start + (end - start) * u,
                wave * (9. * u + 16. * s.canvas_ink.phase).sin() * (PI * u).sin(),
            )
        })
        .collect();
    shape = shape.stroke(points, 2., wet.line);
    if guide.gap {
        for v in [start, end] {
            shape = shape.line(at(v, -5.), at(v, 5.), 2., LineCap::Butt, wet.line);
        }
        if v > 0.6 {
            out.push(distance_tag(distance(a, b), at(middle, 0.), wet));
        }
    } else if v > 0.6
        && guide.extent.goal > 0.
        && let Some((at, amount)) = guide.label
    {
        out.push(distance_tag(amount, s.view.to_screen(at), wet));
    }
    shape
}
