use ink_model::{Point, Rect};
use rune::{Color, El, Shape, el, row, text};

use super::{line, number};
use crate::{
    canvas::{Gesture, beside, measure},
    settings,
    state::{Ink, Tool},
    theme::{ink, kit, opposite},
};

pub fn build(s: &Ink) -> Vec<El> {
    let mut out = vec![];
    let Some(area) = s.bounds(&s.selection) else {
        return out;
    };
    let mut shape = Shape::new();
    if settings::prefs().rulers {
        shape = rulers(s, area, shape, &mut out);
    }
    if s.hover.measuring
        && s.tool == Tool::Select
        && matches!(s.gesture, Gesture::Idle)
        && s.editing.is_none()
        && s.writing.is_none()
        && let Some(id) = s.hover.id.as_ref().filter(|id| !s.selection.contains(id))
        && let Some(item) = s.shown().item(id)
    {
        for (from, to) in measure::distances(area, item.bounds) {
            shape = distance(s, shape, &mut out, from, to);
        }
    }
    let [w, h] = s.view.size;
    out.insert(
        0,
        el().key("measurements")
            .absolute(0., 0.)
            .size(w, h)
            .shape(shape),
    );
    out
}

fn distance(s: &Ink, mut shape: Shape, out: &mut Vec<El>, a: Point, b: Point) -> Shape {
    let mark = ink().selection;
    let [from, to] = [a, b].map(|p| s.view.to_screen(p));
    let vertical = a.x == b.x;
    let (dx, dy) = if vertical { (4., 0.) } else { (0., 4.) };
    shape = line(shape, from, to, 1., mark);
    for [x, y] in [from, to] {
        shape = line(shape, [x - dx, y - dy], [x + dx, y + dy], 1., mark);
    }
    let label = number(crate::geometry::distance(a, b));
    let width = label.len() as f32 * 6.6 + 10.;
    let mut x = (from[0] + to[0] - width) / 2.;
    let mut y = (from[1] + to[1]) / 2. - 9.;
    if vertical && to[1] - from[1] < 28. {
        x += width / 2. + 6.;
    } else if !vertical && to[0] - from[0] < width + 10. {
        y -= 13.;
    }
    let k = &*kit();
    out.push(
        row()
            .absolute(x, y)
            .size(width, 18.)
            .center()
            .fill(k.c.layer_01)
            .outline(1., 0., opposite(k.c.layer_01))
            .child(text(label).font(k.ty.mono).color(k.c.text_base)),
    );
    shape
}

fn rulers(s: &Ink, area: Rect, mut shape: Shape, out: &mut Vec<El>) -> Shape {
    let place = s.place();
    let left = place.left_width;
    let [width, height] = s.view.size;
    let origin = s.view.to_screen(Point::default());
    let [x, y, w, h] = s.view.rect(area);
    let extent = [
        [left + 14., (width - place.right_width).min(place.caption.x)],
        [14., height],
    ];
    let ink = ink();
    let zoom = s.view.camera.zoom;
    for axis in 0..2 {
        let [lo, hi] = extent[axis];
        if hi <= lo {
            continue;
        }
        let screen = |along, depth| {
            if axis == 0 {
                [along, depth]
            } else {
                [left + depth, along]
            }
        };
        let label = |pos: f32, value: f32, color: Color| {
            let edge = opposite(color);
            let name = text(number(value))
                .font(kit().ty.mono)
                .color(color)
                .text_shadow(-1., 0., 0., edge)
                .text_shadow(1., 0., 0., edge)
                .text_shadow(0., -1., 0., edge)
                .text_shadow(0., 1., 0., edge);
            if axis == 0 {
                name.absolute(pos + 3., 3.)
            } else {
                row()
                    .absolute(left - 21., pos - 31.)
                    .size(56., 14.)
                    .justify_end()
                    .rotate(-std::f32::consts::FRAC_PI_2)
                    .child(name)
            }
        };
        let [start, end] = [[x, x + w], [y, y + h]][axis];
        for (pos, value, tick) in measure::ticks(origin[axis], zoom, lo, hi) {
            let len = match tick {
                0 => 10.,
                5 => 6.,
                _ => 3.,
            };
            shape = line(
                shape,
                screen(pos, 0.),
                screen(pos, len),
                1.,
                ink.context.tick,
            );
            if tick == 0
                && (pos - start).abs() >= 48.
                && (pos - end).abs() >= 48.
                && pos + 48. < hi
                && pos - 48. > lo
            {
                out.push(label(pos, value, ink.context.tick));
            }
        }
        let range = |shape, a: f32, b: f32, depth, color| {
            if a.max(lo) >= b.min(hi) {
                return shape;
            }
            line(
                shape,
                screen(a.max(lo), depth),
                screen(b.min(hi), depth),
                2.,
                color,
            )
        };
        for other in beside(s) {
            if let Some(bounds) = s.bounds(&other.selection) {
                let [x, y, w, h] = s.view.rect(bounds);
                let [a, b] = [[x, x + w], [y, y + h]][axis];
                let pair = s.colors.pair(&other.session);
                let middle = (a + b) / 2.;
                shape = range(shape, a, middle, 1., pair[0]);
                shape = range(shape, middle, b, 1., pair[1]);
            }
        }
        shape = range(shape, start, end, 1., ink.selection);
        let edges = [
            [area.x, area.x + area.width],
            [area.y, area.y + area.height],
        ][axis];
        for (i, pos) in [start, end].into_iter().enumerate() {
            if pos > lo + 45. && pos < hi - 45. && (i == 0 || end - start >= 48.) {
                out.push(label(pos, edges[i], ink.selection));
            }
        }
    }
    shape
}
