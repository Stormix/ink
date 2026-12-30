use ink_model::{Direction, Point, Rect};
use ink_scene::{Item, polygon, tidy::Arrangement};
use rune::{Color, Cursor, Drag, El, Key, LineCap, Phase, Shape, Tx, el, row, text};

use super::layout::{self, Band, Target};
use crate::{
    canvas::Gesture,
    geometry::{Transform, center, intersect, point, union},
    icons::icon,
    inspector::{
        self,
        tidy::{self, Handle},
    },
    layers::glyph,
    overlay::{line, number},
    settings::t,
    state::Ink,
    theme::{ink, kit, opposite, space::EDGE},
};

fn frame(s: &Ink) -> Option<&Item> {
    let item = s.shown().item(s.single()?)?;
    (item.visible && item.node.layout.direction != Direction::Free && !item.node.is_boolean())
        .then_some(item)
}

fn handle(band: &Band, index: usize) -> Handle {
    Handle {
        target: Some(band.target),
        axis: band.axis,
        divider: index,
    }
}

pub fn refresh(s: &mut Ink) {
    s.spacing.measured = frame(s)
        .map(|item| layout::measure(&s.shown().scene, item))
        .unwrap_or_default();
}

pub(crate) fn hit(s: &Ink, at: [f32; 2]) -> Option<(Handle, Transform)> {
    if !tidy::enabled(s) {
        return None;
    }
    let item = frame(s).filter(|item| !item.locked)?;
    let world = s.shown().world(&item.node.id);
    let at = world.inverse().apply(s.view.to_world(at));
    if at.x < 0. || at.y < 0. || at.x >= item.local.width || at.y >= item.local.height {
        return None;
    }
    s.spacing
        .measured
        .iter()
        .enumerate()
        .find(|(_, band)| band.hit(at))
        .map(|(i, band)| (handle(band, i), world))
}

pub fn hover(s: &mut Ink, at: [f32; 2]) -> bool {
    if s.single().is_some() && crate::canvas::handles(s).is_some_and(|h| h.hit(at).is_some()) {
        return leave(s);
    }
    let next = tidy::hit(s, at).map(|(handle, _)| handle);
    if s.spacing.hovered == next {
        return false;
    }
    s.spacing.hovered = next;
    true
}

pub fn leave(s: &mut Ink) -> bool {
    s.spacing.hovered.take().is_some()
}

fn active(s: &Ink) -> Option<Handle> {
    match s.gesture {
        Gesture::Gap { handle, .. } => Some(handle),
        Gesture::Idle => s.spacing.hovered,
        _ => None,
    }
}

fn hatch(
    mut shape: Shape,
    area: Rect,
    zoom: f32,
    color: Color,
    canvas: bool,
    map: impl Fn(Point) -> [f32; 2],
) -> Shape {
    if area.width * zoom < 1. || area.height * zoom < 1. {
        return shape;
    }
    let pitch = if canvas { 6. } else { 5. } / zoom;
    let count = ((area.width + area.height) / pitch).ceil() as usize;
    for i in 1..count {
        let d = i as f32 * pitch;
        let a = map(point(
            area.x + (d - area.height).max(0.),
            area.y + d.min(area.height),
        ));
        let b = map(point(
            area.x + d.min(area.width),
            area.y + (d - area.width).max(0.),
        ));
        shape = if canvas {
            line(shape, a, b, 0.75, color)
        } else {
            shape.line(a, b, 0.75, LineCap::Butt, color)
        };
    }
    shape
}

pub fn bands(s: &Ink, mut shape: Shape) -> Shape {
    if !tidy::enabled(s) {
        return shape;
    }
    let mark = ink().selection;
    let zoom = s.view.camera.zoom;
    let edge = |p: Point| s.view.to_screen(p);
    if let Some(item) = frame(s) {
        let world = s.shown().world(&item.node.id);
        let local = world.inverse();
        let [w, h] = s.view.size;
        let visible =
            [[0., 0.], [w, 0.], [w, h], [0., h]].map(|at| local.apply(s.view.to_world(at)));
        let Some(clip) = polygon::cover(&visible).and_then(|area| {
            intersect(
                area,
                Rect {
                    x: 0.,
                    y: 0.,
                    ..item.local
                },
            )
        }) else {
            return shape;
        };
        for (i, band) in s.spacing.measured.iter().enumerate() {
            if let Some(area) = intersect(clip, band.area) {
                let alpha = if active(s) == Some(handle(band, i)) {
                    0.95
                } else if band.distributed {
                    0.13
                } else {
                    0.28
                };
                shape = hatch(shape, area, zoom, mark.alpha(alpha), true, |p| {
                    edge(world.apply(p))
                });
            }
        }
    } else if let Some(Ok(layout)) = &s.tidy {
        for (h, _, world) in tidy::handles(s) {
            let span = layout.gaps()[h.axis].min(48. / zoom);
            let across = 24. / zoom;
            let [w, hgt] = if h.axis == 0 {
                [span, across]
            } else {
                [across, span]
            };
            let area = Rect {
                x: h.at.x - w / 2.,
                y: h.at.y - hgt / 2.,
                width: w,
                height: hgt,
            };
            shape = hatch(shape, area, zoom, mark.alpha(0.4), true, |p| {
                edge(world.apply(p))
            });
        }
    }
    shape
}

pub fn labels(s: &Ink) -> Option<El> {
    if !tidy::enabled(s) {
        return None;
    }
    let selected = active(s)?;
    let ([x, y], amount) = if let Some(target) = selected.target {
        let item = frame(s)?;
        let bands = &s.spacing.measured;
        let band = bands
            .get(selected.divider)
            .filter(|band| band.target == target)
            .or_else(|| bands.iter().find(|band| band.target == target))?;
        let p = s.shown().world(&item.node.id).apply(center(band.area));
        (s.view.to_screen(p), target.value(&item.node.layout))
    } else {
        let (_, at, _) = tidy::handles(s)
            .find(|(h, _, _)| h.axis == selected.axis && h.divider == selected.divider)?;
        (at, s.tidy.as_ref()?.as_ref().ok()?.gaps()[selected.axis])
    };
    let label = number(amount);
    let width = label.len() as f32 * 6.6 + 10.;
    let color = ink().selection;
    Some(
        row()
            .key("spacing/measurement")
            .absolute(x - width / 2., y - 8.)
            .size(width, 16.)
            .fill(color)
            .outline(1., 0., opposite(color))
            .center()
            .child(text(label).font(kit().ty.mono).color(opposite(color))),
    )
}

fn diagram_box(s: &Ink, key: &'static str, height: f32) -> (El, f32) {
    let width = (crate::extensions::right_width(s) - 2. * EDGE).max(1.);
    (
        el().key(key)
            .w_full()
            .h(height)
            .clip_soft(0.)
            .fill(ink().context.cell)
            .instant_changes(),
        width,
    )
}

fn caption(target: Option<Target>, axis: usize) -> &'static str {
    match target {
        Some(Target::Padding(side)) => [
            "Top padding",
            "Right padding",
            "Bottom padding",
            "Left padding",
        ][side],
        Some(Target::Gap) => "Space between layers",
        Some(Target::Lines) => "Space between lines",
        None if axis == 0 => "Horizontal gap",
        None => "Vertical gap",
    }
}

fn adjust(s: &mut Ink, h: Handle, by: f32, done: bool) {
    let Some(grab) = s.grab.clone().filter(|g| g.spacing) else {
        return;
    };
    if by == 0. {
        if done {
            s.cancel_preview();
        } else {
            s.preview(Vec::new());
        }
        return;
    }
    if let Some(target) = h.target {
        super::scrub(s, &grab, target, by, done);
    } else {
        tidy::scrub(s, if h.axis == 0 { "tidy-x" } else { "tidy-y" }, by, done);
    }
}

fn begin(s: &mut Ink) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    s.cancel_preview();
    let mut grab = inspector::grab(s);
    grab.spacing = true;
    s.grab = Some(grab);
    true
}

fn slider(control: El, h: Handle, value: f32) -> El {
    let label = t(caption(h.target, h.axis));
    control
        .role("slider")
        .label(label)
        .help(label)
        .a11y_value(number(value))
        .range_value(f64::from(value), 0., f64::from(ink_model::MAX_TRACK_VALUE))
        .range_step(1.)
        .orientation(if h.axis == 0 {
            rune::Orientation::Horizontal
        } else {
            rune::Orientation::Vertical
        })
        .focusable(true)
        .focus_ring(1., -1., kit().c.border_focus)
        .cursor(if h.axis == 0 {
            Cursor::ResizeEw
        } else {
            Cursor::ResizeNs
        })
        .on_hover_change(move |s: &mut Ink, inside, _| {
            if inside {
                s.spacing.hovered = Some(h);
            } else if s.spacing.hovered == Some(h) {
                leave(s);
            }
        })
        .on_drag(move |s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            tx.instant();
            if d.phase == Phase::Down {
                begin(s);
            } else if d.cancelled() {
                s.cancel_preview();
            } else {
                let by = point(d.dx, d.dy);
                let delta = match h.target {
                    Some(target) => target.delta(h.axis, by),
                    None => [by.x, by.y][h.axis],
                };
                adjust(s, h, delta.round(), d.phase == Phase::Up);
            }
        })
        .on_key(move |s: &mut Ink, e, tx: &mut Tx| {
            let by = match e.key {
                Key::Up | Key::Right => 1.,
                Key::Down | Key::Left => -1.,
                _ => return false,
            };
            tx.instant();
            if begin(s) {
                adjust(s, h, by * if e.mods.shift { 10. } else { 1. }, true);
            }
            true
        })
}

fn tag(area: Rect, label: &str, panel_width: f32, highlight: bool) -> El {
    let k = &*kit();
    let width = (label.chars().count() as f32 * 6.6 + 8.).min(panel_width);
    let at = center(area);
    let w = area.width.max(width).max(22.).min(panel_width);
    let h = area.height.max(20.);
    let x = (at.x - w / 2.).clamp(0., panel_width - w);
    let (fg, bg) = if highlight {
        (k.c.bg_base, k.c.text_base)
    } else {
        (k.c.text_base, k.c.bg_base)
    };
    row().absolute(x, at.y - h / 2.).size(w, h).center().child(
        row()
            .size(width, 16.)
            .center()
            .fill(bg)
            .child(text(label).font(k.ty.mono).color(fg).truncate()),
    )
}

pub fn diagram(s: &Ink) -> El {
    let Some(item) = frame(s) else {
        return inspector::note("Select one frame to see its layout.");
    };
    let (mut panel, width) = diagram_box(s, "spacing/layout", 150.);
    let height = 150.;
    let mut shape = Shape::new();
    let k = &*kit();
    let [top, right, bottom, left] = item.layout_padding();
    // Reserve room for a number even when a side is zero.
    let [pt, pr, pb, pl] = [top, right, bottom, left].map(|n| 16. + (n * 0.3).min(18.));
    let sx = (width - pl - pr).max(1.) / (item.local.width - left - right).max(1.);
    let sy = (height - pt - pb) / (item.local.height - top - bottom).max(1.);
    let scaled = |area: Rect| Rect {
        x: pl + (area.x - left) * sx,
        y: pt + (area.y - top) * sy,
        width: area.width * sx,
        height: area.height * sy,
    };
    let outer = Rect {
        x: 0.,
        y: 0.,
        width,
        height,
    };
    let mut icons_left = 128;
    for child in item
        .node
        .children
        .iter()
        .filter_map(|id| s.shown().item(id))
        .filter(|c| c.visible && !c.node.flow.absolute)
    {
        let Some(area) = intersect(outer, scaled(child.local)) else {
            continue;
        };
        if area.width <= 0. || area.height <= 0. {
            continue;
        }
        let at = center(area);
        shape = shape.line(
            [area.x, at.y],
            [area.x + area.width, at.y],
            area.height,
            LineCap::Butt,
            k.c.layer_03,
        );
        if icons_left > 0 && area.width >= 14. && area.height >= 14. {
            icons_left -= 1;
            panel = panel.child(
                icon(glyph(s.shown(), &child.node), 12.)
                    .absolute(at.x - 6., at.y - 6.)
                    .color(k.c.icon_muted),
            );
        }
    }
    let mut labels = vec![];
    let mut used = [false; 2];
    let padding = [
        Rect {
            height: pt,
            ..outer
        },
        Rect {
            x: width - pr,
            y: pt,
            width: pr,
            height: height - pt - pb,
        },
        Rect {
            y: height - pb,
            height: pb,
            ..outer
        },
        Rect {
            x: 0.,
            y: pt,
            width: pl,
            height: height - pt - pb,
        },
    ];
    for (i, band) in s.spacing.measured.iter().enumerate() {
        let area = match band.target {
            Target::Padding(side) => padding[side],
            _ => scaled(band.area),
        };
        let Some(area) = intersect(outer, area) else {
            continue;
        };
        let h = handle(band, i);
        let hot = active(s) == Some(h);
        let color = if hot {
            k.c.text_base
        } else {
            ink().context.hatch
        };
        shape = hatch(shape, area, 1., color, false, |p| [p.x, p.y]);
        if !matches!(band.target, Target::Padding(_))
            && std::mem::replace(&mut used[band.axis], true)
        {
            continue;
        }
        let value = band.target.value(&item.node.layout);
        let label = if band.distributed {
            t("Auto").to_owned()
        } else {
            number(value)
        };
        let mut control = tag(area, &label, width, hot).key(format!("spacing/{:?}", band.target));
        if band.distributed {
            control = control.help(t("Alignment distributes the extra space."));
        } else if !item.locked {
            control = slider(control, h, value);
        }
        labels.push(control);
    }
    panel.shape(shape).children(labels)
}

pub(crate) fn loose(s: &Ink, layout: &Arrangement) -> El {
    let (mut panel, width) = diagram_box(s, "spacing/loose", 112.);
    let shown = s.shown();
    let parent = shown.parent_world(layout.first()).inverse();
    let boxes: Vec<_> = crate::edit::outermost(shown, &s.selection)
        .iter()
        .filter_map(|id| polygon::cover(&shown.item(id)?.corners().map(|p| parent.apply(p))))
        .collect();
    let Some(area) = union(boxes.iter().copied()) else {
        return panel;
    };
    let sx = (width - 32.).max(1.) / area.width.max(1.);
    let sy = 66. / area.height.max(1.);
    let k = &*kit();
    for b in boxes {
        panel = panel.child(
            el().absolute(16. + (b.x - area.x) * sx, 23. + (b.y - area.y) * sy)
                .size(b.width * sx, b.height * sy)
                .fill(k.c.layer_03)
                .border(1., k.c.text_base),
        );
    }
    let mut shape = Shape::new();
    let gaps = layout.gaps();
    let mut labels = vec![];
    let mut last = [-100.; 2];
    for h in layout.handles() {
        let at = point(16. + (h.at.x - area.x) * sx, 23. + (h.at.y - area.y) * sy);
        let gap = gaps[h.axis];
        let length = gap * [sx, sy][h.axis];
        let [w, height] = if h.axis == 0 {
            [length, 66.]
        } else {
            [width - 32., length]
        };
        let band = Rect {
            x: at.x - w / 2.,
            y: at.y - height / 2.,
            width: w,
            height,
        };
        shape = hatch(shape, band, 1., k.c.text_base, false, |p| [p.x, p.y]);
        let along = [at.x, at.y][h.axis];
        if along - last[h.axis] < 30. {
            continue;
        }
        last[h.axis] = along;
        let control = tag(band, &number(gap), width, true)
            .key(format!("spacing/tidy/{}/{}", h.axis, h.divider));
        labels.push(slider(
            control,
            Handle {
                axis: h.axis,
                divider: h.divider,
                target: None,
            },
            gap,
        ));
    }
    panel.shape(shape).children(labels)
}
