use ink_model::{Command, Node, PathData, PathEdit, Point, Rect};
use ink_paths::PointRef;
use rune::{Cursor, Drag, El, Key, LineCap, Path, Phase, Shape, el, text};

use crate::{
    extensions::right_width,
    geometry::union,
    inspector,
    overlay::number,
    path::{self, every_point},
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit, space::EDGE},
};

const HEIGHT: f32 = 128.;
const MOST: usize = 512;

fn fit(s: &Ink, node: &Node, held: Option<&Node>, width: f32) -> Option<(PathData, [f32; 2])> {
    let source = held.unwrap_or(node);
    let bounds = union(every_point(source).flat_map(|(_, _, a)| {
        [Some(a.position), a.incoming, a.outgoing]
            .into_iter()
            .flatten()
            .map(|p| Rect {
                x: p.x,
                y: p.y,
                ..Rect::default()
            })
    }))?;
    let size = s.shown().local(&node.id).unwrap_or_default();
    let ratio = |length: f32, units: f32| {
        if length > 0. && units > 0. {
            length / units
        } else {
            1.
        }
    };
    let [x, y] = node.view_box.map_or([1., 1.], |view| {
        [
            ratio(size.width, view.width),
            ratio(size.height, view.height),
        ]
    });
    let zoom = ((width - 32.) / (bounds.width * x).max(1.))
        .min((HEIGHT - 40.) / (bounds.height * y).max(1.));
    let (sx, sy) = (zoom * x, zoom * y);
    // Refitting a path can move its origin. Keep the original framing until release.
    let origin = if held.is_some() && source.view_box.is_none() {
        let world = path::to_world(s.shown(), node, Point::default());
        path::to_path(s.committed(), source, world)
    } else {
        Point::default()
    };
    let mut mapped = node.path.clone();
    ink_paths::scale(&mut mapped, sx, sy);
    ink_paths::translate(
        &mut mapped,
        width / 2. + (origin.x - bounds.x - bounds.width / 2.) * sx,
        HEIGHT / 2. + 4. + (origin.y - bounds.y - bounds.height / 2.) * sy,
    );
    Some((mapped, [sx, sy]))
}

pub(super) fn drawing(s: &Ink, node: &Node) -> El {
    let width = right_width(s) - 2. * EDGE;
    let held = if s.grab.is_some() && s.is_previewing() && path::anchor(s).is_some() {
        path::edited(s, s.committed())
    } else {
        None
    };
    // Keep imported illustrations out of the inspector's per-frame SVG conversion.
    let large =
        |node: &Node| node.path.contours.len() > MOST || every_point(node).nth(MOST).is_some();
    if large(node) || held.as_deref().is_some_and(large) {
        return inspector::note("Edit this detailed path on the canvas.");
    }
    let Some((mapped, [sx, sy])) = fit(s, node, held.as_deref(), width) else {
        return inspector::note("This path has no anchors.");
    };
    let k = &*kit();
    let theme = ink();
    let cell = theme.context.cell;
    let selected = path::chosen(s);
    let mut shape = Shape::new().stroke_path(
        &Path::from_svg(&ink_paths::to_svg(&mapped)),
        1.5,
        LineCap::Butt,
        k.c.text_base,
    );
    let mut targets = vec![];
    let mut current = 0;
    let mut info = None;
    for (at, _, anchor) in every_point(node) {
        let a = mapped.contours[at.contour].anchors[at.index];
        let Point { x, y } = a.position;
        targets.push([x, y]);
        let on = selected.contains(&at);
        if on {
            current = targets.len();
            if selected.len() == 1 {
                info = Some(format!(
                    "{}, {}",
                    number(anchor.position.x),
                    number(anchor.position.y)
                ));
            }
            for h in [a.incoming, a.outgoing].into_iter().flatten() {
                shape = shape
                    .line([x, y], [h.x, h.y], 1., LineCap::Butt, k.c.text_faint)
                    .rect([h.x - 2., h.y - 2., 4., 4.], k.c.text_muted);
            }
        }
        if let Some(wet) = theme.wet {
            let (fill, edge) = if on {
                (wet.blue, k.c.white)
            } else {
                (k.c.white, wet.blue)
            };
            shape = path::overlay::mark(
                shape,
                [x, y],
                if on { 8. } else { 6. },
                a.smooth,
                fill,
                edge,
            );
        } else {
            shape = shape.rect([x - 3., y - 3., 6., 6.], theme.selection);
            if !on {
                shape = shape.rect([x - 2., y - 2., 4., 4.], cell);
            }
        }
    }
    let count = targets.len();
    if count == 0 {
        return inspector::note("This path has no anchors.");
    }
    let value = match &info {
        Some(xy) => tf(
            "Anchor {0} of {1} at {2}",
            &[&current.to_string(), &count.to_string(), xy],
        ),
        None => tn(
            selected.len(),
            "{0} anchor selected",
            "{0} anchors selected",
        ),
    };
    el().key("path/preview")
        .w_full()
        .h(HEIGHT)
        .shrink_by(0.)
        .fill(cell)
        .hover(theme.context.field_hover)
        .clip_rounded(0.)
        .shape(shape)
        .children(info.map(|xy| {
            text(xy)
                .absolute(10., 8.)
                .w(width - 20.)
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .truncate()
        }))
        .cursor(Cursor::Pointer)
        .role("slider")
        .label(t("Select an anchor"))
        .range_value(current as f64, 0., count as f64)
        .range_step(1.)
        .a11y_value(value)
        .help(t(
            "Drag an anchor to move it. Use the arrow keys to select an anchor.",
        ))
        .focusable(true)
        .focus_ring(1., 1., k.c.border_focus)
        .on_set_value(move |s: &mut Ink, value, _| {
            choose(s, (value.round() as usize).clamp(1, count));
        })
        .on_key(move |s: &mut Ink, e, _| {
            let next = match e.key {
                Key::Home => 1,
                Key::End => count,
                Key::Left | Key::Down => current.saturating_sub(1).max(1),
                Key::Right | Key::Up => (current + 1).min(count),
                _ => return false,
            };
            choose(s, next);
            true
        })
        .on_drag(move |s: &mut Ink, d, _| {
            if d.phase == Phase::Down {
                let nearest = targets
                    .iter()
                    .enumerate()
                    .map(|(i, [x, y])| (i, (x - d.x).hypot(y - d.y)))
                    .min_by(|(_, a), (_, b)| a.total_cmp(b));
                if let Some((index, distance)) = nearest
                    && distance <= 12.
                    && let Some((at, p)) = choose(s, index + 1)
                {
                    inspector::grab(s);
                    d.data_rect = [p.x, p.y, sx, sy];
                    d.data_xy = [at.contour as f32, at.index as f32];
                }
            } else if d.data_rect[2] > 0. {
                drag(s, d);
            }
        })
}

fn choose(s: &mut Ink, index: usize) -> Option<(PointRef, Point)> {
    if s.grab.is_some() || !s.finish_drafts() {
        return None;
    }
    s.cancel_preview();
    let id = s.single()?.to_owned();
    let projected = path::edited(s, s.committed());
    let node = projected.as_deref().or_else(|| s.committed().node(&id))?;
    let (at, _, point) = every_point(node).nth(index.checked_sub(1)?)?;
    let position = point.position;
    path::begin(s, &id);
    s.editing.as_mut()?.choose([at]);
    inspector::refresh(s);
    Some((at, position))
}

fn drag(s: &mut Ink, d: &Drag) {
    let Some(grab) = &s.grab else { return };
    let [id] = grab.ids.as_slice() else { return };
    if d.cancelled() || (d.phase == Phase::Up && d.dx.hypot(d.dy) < path::SLOP) {
        s.cancel_preview();
        return;
    }
    if !s.is_previewing() && d.dx.hypot(d.dy) < path::SLOP {
        return;
    }
    let [x, y, sx, sy] = d.data_rect;
    let [contour, index] = d.data_xy.map(|n| n as usize);
    let commands = vec![Command::EditPath {
        id: id.clone(),
        edit: PathEdit::Move {
            contour,
            index,
            position: Point {
                x: x + d.dx / sx,
                y: y + d.dy / sy,
            },
        },
    }];
    let commands = path::editing_commands(s, id, commands);
    if d.phase == Phase::Up {
        s.apply_from(grab.base, "Move anchor", commands);
    } else {
        s.preview(commands);
    }
}
