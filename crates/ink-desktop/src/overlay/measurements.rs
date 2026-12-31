use ink_model::{Point, Rect};
use rune::{Color, El, LineCap, Shape, el, row, text};

use super::{line, number};
use crate::{
    canvas::{Gesture, beside, measure},
    settings,
    state::{Ink, Tool},
    theme::{ink, kit, opposite},
};

pub fn build(s: &Ink) -> Vec<El> {
    let mut out = vec![];
    let area = s.bounds(&s.selection);
    let mut shape = Shape::new();
    if settings::prefs().show_rulers() {
        shape = rulers(s, area, shape, &mut out);
    }
    if s.hover.measuring
        && let Some(area) = area
        && s.tool == Tool::Select
        && matches!(s.gesture, Gesture::Idle)
        && s.editing.is_none()
        && s.writing.is_none()
        && let Some(id) = s.hover.id.as_ref().filter(|id| !s.selection.contains(id))
        && let Some(item) = s.shown().item(id)
    {
        let distances = if ink().wet.is_some() {
            measure::gaps(area, item.bounds)
        } else {
            measure::distances(area, item.bounds)
        };
        for (from, to) in distances {
            shape = distance(s, shape, &mut out, area, item.bounds, from, to);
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

fn distance(
    s: &Ink,
    mut shape: Shape,
    out: &mut Vec<El>,
    area: Rect,
    other: Rect,
    a: Point,
    b: Point,
) -> Shape {
    let ink = ink();
    let mark = ink.wet.map_or(ink.selection, |wet| wet.line);
    let [mut from, mut to] = [a, b].map(|p| s.view.to_screen(p));
    if let Some(wet) = ink.wet {
        out.push(super::feedback::distance_tag(
            crate::geometry::distance(a, b),
            [(from[0] + to[0]) / 2., (from[1] + to[1]) / 2.],
            wet,
        ));
        return shape.line(from, to, 2., LineCap::Butt, wet.line);
    }
    let vertical = a.x == b.x;
    let (dx, dy) = if vertical { (4., 0.) } else { (0., 4.) };
    let label = number(crate::geometry::distance(a, b));
    let width = label.len() as f32 * 6.6 + 10.;
    let mut x = (from[0] + to[0] - width) / 2.;
    let mut y = (from[1] + to[1]) / 2. - 9.;
    if vertical && to[1] - from[1] < 28. {
        x += width / 2. + 6.;
    } else if !vertical && to[0] - from[0] < width + 10. {
        y -= 13.;
    }
    let [sx, sy, sw, sh] = s.view.rect(area);
    let center = sx + sw / 2.;
    let below = sy + sh + 12.;
    let half = super::SIZE_TAG_WIDTH / 2.;
    if x < center + half && x + width > center - half && y < below + 20. && y + 20. > below {
        let [ox, _, ow, _] = s.view.rect(other);
        let right = center + half + 4.;
        let left = center - half - 4.;
        let use_right = right + width <= s.view.size[0] - s.place().right_width;
        x = if use_right { right } else { left - width };
        // Keep the dimension line next to the number when both edges reach it.
        let axis = if use_right { right - 6. } else { left + 6. };
        if vertical && axis >= sx.max(ox) && axis <= (sx + sw).min(ox + ow) {
            from[0] = axis;
            to[0] = axis;
        }
    }
    shape = line(shape, from, to, 1., mark);
    for [x, y] in [from, to] {
        shape = line(shape, [x - dx, y - dy], [x + dx, y + dy], 1., mark);
    }
    let k = &*kit();
    let (fill, fg) = (k.c.layer_01, k.c.text_base);
    out.push(
        row()
            .absolute(x, y)
            .size(width, 18.)
            .center()
            .fill(fill)
            .outline(1., 0., opposite(fill))
            .child(text(label).font(k.ty.mono).color(fg)),
    );
    shape
}

fn rulers(s: &Ink, area: Option<Rect>, mut shape: Shape, out: &mut Vec<El>) -> Shape {
    let place = s.place();
    let left = place.left_width;
    let [width, height] = s.view.size;
    let origin = s.view.to_screen(Point::default());
    let bounds = area.map(|area| s.view.rect(area));
    let ink = ink();
    let inset = if ink.wet.is_some() { 0. } else { 14. };
    let extent = [
        [
            left + inset,
            (width - place.right_width).min(place.caption.x),
        ],
        [inset, height],
    ];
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
        let selected = bounds.map(|[x, y, w, h]| [[x, x + w], [y, y + h]][axis]);
        if let Some(wet) = ink.wet {
            for (pos, value, tick) in measure::ruler_ticks(origin[axis], zoom, lo, hi) {
                let pos = pos.round() + 0.5;
                let len = if tick == 0 { 9. } else { 4. };
                shape = shape.line(
                    screen(pos, 0.),
                    screen(pos, len),
                    1.,
                    LineCap::Butt,
                    wet.ruler_tick(),
                );
                if axis == 0 && tick == 0 {
                    out.push(
                        text(number(value))
                            .absolute(pos + 4., 1.)
                            .font(kit().ty.mono)
                            .color(wet.ruler_number())
                            .inert(),
                    );
                }
            }
        } else {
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
                    && selected.is_none_or(|[start, end]| {
                        (pos - start).abs() >= 48. && (pos - end).abs() >= 48.
                    })
                    && pos + 48. < hi
                    && pos - 48. > lo
                {
                    out.push(label(pos, value, ink.context.tick));
                }
            }
        }
        let range = |shape: Shape, a: f32, b: f32, depth, color| {
            if a.max(lo) >= b.min(hi) {
                return shape;
            }
            if ink.wet.is_some() {
                return shape.line(
                    screen(a.max(lo), depth),
                    screen(b.min(hi), depth),
                    2.,
                    LineCap::Butt,
                    color,
                );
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
        let (Some(area), Some([start, end])) = (area, selected) else {
            continue;
        };
        let selection = if ink.wet.is_some() {
            Color::WHITE
        } else {
            ink.selection
        };
        shape = range(shape, start, end, 1., selection);
        if ink.wet.is_some() {
            continue;
        }
        let edges = [
            [area.x, area.x + area.width],
            [area.y, area.y + area.height],
        ][axis];
        for (i, pos) in [start, end].into_iter().enumerate() {
            if pos > lo + 45. && pos < hi - 45. && (i == 0 || end - start >= 48.) {
                out.push(label(pos, edges[i], selection));
            }
        }
    }
    shape
}
