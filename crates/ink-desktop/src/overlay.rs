//! The canvas and everything drawn over the artwork: outlines, handles, guides and participants.

#[cfg(not(ink_hot_view))]
pub mod activity;
pub mod conflict;
mod feedback;
mod marks;
mod measurements;
mod reservations;

pub use marks::{curve, field_marks, handle, line, outline, square, stroke};

use std::sync::Mutex;

use ink_model::{Camera, Point};
use rune::{
    Color, El, LineCap, LineJoin, PointerButton, Shape, StrokeStyle, el, icon, row, text,
    text_input,
};

use crate::{
    appearance, brand,
    canvas::{self, Gesture, LABEL_HEIGHT, NAMED, beside},
    geometry::{center, corners, point},
    icons, path, requests,
    settings::{self, navigate},
    state::{Ink, Tool, is_virtual},
    theme::{ink, kit, opposite, stripe},
    typography,
};

const HAIR: f32 = 1.;
/// How large a document pixel is on screen before the lines between them show.
const PIXEL_GRID_ZOOM: f32 = 8.;

/// Room for a name at the edge of the canvas.
const AWAY: [f32; 2] = [248., 22.];
/// Between pointers at the same place.
const STACKED: f32 = 28.;
const SIZE_TAG_WIDTH: f32 = 160.;

fn layer_corners(s: &Ink, id: &str) -> Option<[[f32; 2]; 4]> {
    let local = s.shown().local(id)?;
    let world = s.shown().world(id);
    let box_ = ink_model::Rect {
        x: 0.,
        y: 0.,
        ..local
    };
    Some(corners(box_).map(|p| s.view.to_screen(world.apply(p))))
}

fn reusable(s: &Ink, id: &str) -> bool {
    let shown = s.shown();
    is_virtual(id) || shown.is_instance(id) || shown.node(id).is_some_and(|n| n.component)
}

fn accent(s: &Ink, id: &str) -> Color {
    if reusable(s, id) {
        ink().component
    } else {
        ink().selection
    }
}

fn canvas_label(s: &Ink) -> String {
    let shown = s.shown();
    let count = shown
        .document
        .roots
        .iter()
        .filter(|id| shown.node(id).is_some_and(crate::edit::is_open_frame))
        .count();
    let sheets = settings::tn(count, "{0} sheet", "{0} sheets");
    let selection = match s.selection.as_slice() {
        [] => settings::t("Nothing selected").to_owned(),
        [id] => shown.node(id).map_or_else(
            || settings::t("1 layer selected").to_owned(),
            |node| settings::tf("{0} selected", &[&node.name]),
        ),
        ids => settings::tn(ids.len(), "{0} layer selected", "{0} layers selected"),
    };
    settings::tf(
        "Canvas, {0}, {1}, {2}",
        &[&shown.document.name, &sheets, &selection],
    )
}

pub fn build(s: &Ink) -> El {
    let ink = ink();
    let cursor = match &s.gesture {
        Gesture::Pan(_) | Gesture::Rotate { .. } => rune::Cursor::Grabbing,
        _ => s.hover.cursor,
    };
    let canvas = el()
        .key("canvas")
        .w_full()
        .h_full()
        .fill(ink.canvas)
        .clip_soft(0.)
        .instant_changes()
        .cursor(cursor)
        .role("application")
        .label(canvas_label(s))
        .pointer_buttons([PointerButton::Middle])
        .on_layout(|s: &mut Ink, [_, _, w, h]| s.resized([w, h]))
        .on_drag(canvas::drag)
        .on_pointer_move_local(canvas::hover)
        .on_hover_change(|s: &mut Ink, inside, tx: &mut rune::Tx| {
            if !inside && (crate::inspector::spacing::leave(s) || s.hover.id.is_some()) {
                s.hover = canvas::Hover::default();
                navigate::hovered(s, tx);
            } else {
                tx.live_only();
            }
        })
        .on_secondary_press_local(canvas::context_menu)
        .on_wheel(navigate::wheel)
        .on_magnify(navigate::magnify)
        .on_drop_files(|s: &mut Ink, paths, tx| {
            let at = tx
                .drop_point()
                .map_or(s.view.size.map(|side| side / 2.), |p| [p.x, p.y]);
            let rest = typography::take_fonts(s, paths);
            if !rest.is_empty() {
                crate::files::drop(s, &rest, s.view.to_world(at));
            }
        })
        .accepts_payload(|_: &Ink, payload| payload.is::<crate::layers::Component>())
        .on_payload_drop(|s: &mut Ink, payload, e, _| {
            if let Some(crate::layers::Component(id)) = payload.downcast_ref() {
                crate::edit::instantiate(s, id, s.view.to_world([e.x, e.y]));
            }
        })
        .child(grid(s));

    let wires = crate::prototype::wires(s);
    let [w, h] = s.view.size;
    canvas
        .child(artwork(&s.renderer, s.view))
        .children(pixel_grid(s))
        .children(crate::chat::previews::build(s))
        .children(crate::browser::surface(s))
        .child(
            el().key("activity")
                .absolute(0., 0.)
                .size(w, h)
                .live_shape(&s.ext.activity.marks),
        )
        .children(titles(s))
        .children(feedback::draw(s))
        .child(
            el().key("overlay")
                .absolute(0., 0.)
                .size(w, h)
                .shape(shape(s, &wires)),
        )
        .children(measurements::build(s))
        .children(crate::inspector::spacing::labels(s))
        .children(labels(s))
        .children(crate::prototype::labels(s, &wires))
        .children(reservations::tags(s))
        .children(crate::appearance::model_hint(s))
        .children(chosen_words(s))
        .children(writing(s))
        .children(pointers(s))
        .children(crate::browser::controls(s))
        .children(requests::overlay(s))
        .children(conflict::card(s))
}

pub(crate) fn artwork(renderer: &crate::render::Renderer, view: crate::geometry::View) -> El {
    let tiles = renderer.pieces(view).into_iter().map(|piece| {
        let [x, y, w, h] = piece.place;
        let tile = el()
            .key(piece.key)
            .absolute(x, y)
            .size(w, h)
            .pixel_snap(false)
            .pixels_wrap(&piece.pixels, piece.picture, rune::PixelsWrap::Extend);
        match &piece.gain {
            Some(gain) => crate::appearance::brighten(tile, gain, [w, h], piece.picture),
            None => tile,
        }
    });
    el().key("artwork")
        .absolute(0., 0.)
        .size(view.size[0], view.size[1])
        .children(tiles)
}

/// A repeated tile keeps the grid independent of the number of visible intersections.
fn grid(s: &Ink) -> El {
    let ink = ink();
    let [w, h] = s.view.size;
    let zoom = s.view.camera.zoom;
    if ink.wet.is_some() || (zoom >= PIXEL_GRID_ZOOM && settings::prefs().pixel_grid) {
        return el().key("grid");
    }
    let pitch = canvas::measure::interval(zoom) * zoom;
    let origin = s.view.to_screen(Point::default());
    let start = origin.map(|o| (o - pitch / 2.).rem_euclid(pitch) - pitch);
    el().key("grid")
        .absolute(start[0], start[1])
        .size(w + pitch * 2., h + pitch * 2.)
        .pixel_snap(false)
        .pixels_tile(&cross_tile(ink.dot), [pitch, pitch])
}

/// A miniature of the canvas for other views.
pub fn dots() -> El {
    let ink = ink();
    el().absolute(0., 0.)
        .w_full()
        .h_full()
        .pixels_tile(&cross_tile(ink.dot), [ink.dot_pitch, ink.dot_pitch])
}

fn cross_tile(color: [u8; 3]) -> rune::Pixels {
    static TILE: Mutex<Option<([u8; 3], rune::Pixels)>> = Mutex::new(None);
    const SIDE: u32 = 201;
    let mut kept = TILE.lock().unwrap();
    if let Some((_, tile)) = kept.as_ref().filter(|(of, _)| *of == color) {
        return tile.clone();
    }
    let rgba = (0..SIDE * SIDE)
        .flat_map(|i| {
            let x = (i % SIDE).abs_diff(SIDE / 2);
            let y = (i / SIDE).abs_diff(SIDE / 2);
            let alpha = if x.max(y) <= 6 && x.min(y) <= 1 {
                255
            } else {
                0
            };
            [color[0], color[1], color[2], alpha]
        })
        .collect();
    let tile = rune::Pixels::from_rgba(SIDE, SIDE, rgba);
    *kept = Some((color, tile.clone()));
    tile
}

/// Lines between the document's pixels, once they are large enough to tell apart.
fn pixel_grid(s: &Ink) -> Option<El> {
    let zoom = s.view.camera.zoom;
    if zoom < PIXEL_GRID_ZOOM || !settings::prefs().pixel_grid {
        return None;
    }
    let [w, h] = s.view.size;
    let color = ink().pixel_grid;
    let start = s.view.to_world([0., 0.]);
    let mut shape = Shape::new();
    for step in 0..=(w / zoom) as u32 + 1 {
        let [x, _] = s.view.to_screen(point(start.x.floor() + step as f32, 0.));
        shape = shape.line([x, 0.], [x, h], HAIR, LineCap::Butt, color);
    }
    for step in 0..=(h / zoom) as u32 + 1 {
        let [_, y] = s.view.to_screen(point(0., start.y.floor() + step as f32));
        shape = shape.line([0., y], [w, y], HAIR, LineCap::Butt, color);
    }
    let grid = el().key("pixel-grid").absolute(0., 0.).size(w, h);
    Some(grid.shape(shape))
}

/// Where the harnesses on this page are pointing. They ease between places, while the view under
/// them moves at once.
fn pointers(s: &Ink) -> Vec<El> {
    let zoom = s.view.camera.zoom;
    let origin = s.view.to_screen(Point::default());
    let [width, height] = s.view.size;
    let [left, top, right, bottom] = s.insets();
    let mut edge = vec![];
    let mut taken: Vec<[f32; 2]> = vec![];
    beside(s)
        .filter_map(|other| Some((other, other.cursor?)))
        .map(|(other, at)| {
            let pair = s.colors.pair(&other.session);
            let [x, y] = s.view.to_screen(at);
            if x < left || y < top || x > width - right || y > height - bottom {
                return away(s, other, at, &mut edge);
            }
            // Agents at the same layer point at the same place, and each name has to show.
            let mut below = 0.;
            while taken
                .iter()
                .any(|place| (place[0] - x).abs() < 120. && (place[1] - y - below).abs() < STACKED)
            {
                below += STACKED;
            }
            let dy = if y + 18. + below + AWAY[1] > height - bottom {
                -AWAY[1] - below - 2.
            } else {
                18. + below
            };
            taken.push([x, y + below]);
            let mut label = caption(s, cursor_label(pair), other)
                .key(format!("name/{}", other.session))
                .instant_changes();
            // Leave room for the radius control just inside a selected corner.
            let near_corner = canvas::outline(s).is_some_and(|points| {
                points.iter().any(|point| {
                    let [cx, cy] = s.view.to_screen(*point);
                    (cx - x).abs() < 20. && cy >= y + dy - 20. && cy <= y + dy + AWAY[1] + 20.
                })
            });
            let shift = if near_corner { 18. } else { 0. };
            if x + shift + AWAY[0] > width - right {
                label = label.pin(None, Some(dy), Some(shift - 16.), None);
            } else {
                label = label.absolute(shift, dy);
            }
            let mut mark = el()
                .key("mark")
                .offset(at.x * zoom, at.y * zoom)
                .child(brand::pointer(pair).absolute(0., 0.))
                .child(label);
            if !settings::reduced_motion() {
                mark = mark
                    .animated_changes()
                    .offset_motion(kit().motion.disclosure);
            }
            el().key(format!("pointer/{}", other.session))
                .absolute(origin[0], origin[1])
                .child(mark)
        })
        .collect()
}

/// Someone pointing outside the view, at the nearest free edge. Pressing it goes there.
///
/// `taken` has the places of those already at the edge.
fn away(s: &Ink, other: &ink_model::Presence, at: Point, taken: &mut Vec<[f32; 2]>) -> El {
    let [x, y] = s.view.to_screen(at);
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    // A small window can have less room than the panels leave.
    let left = x.min(width - right - AWAY[0]).max(left);
    let mut top = y.min(height - bottom - AWAY[1]).max(top);
    while taken
        .iter()
        .any(|place| (place[0] - left).abs() < AWAY[0] && (place[1] - top).abs() < AWAY[1])
    {
        top += AWAY[1];
    }
    taken.push([left, top]);
    // The pointer is drawn aiming up and to the left.
    let turn = (y - top).atan2(x - left) + std::f32::consts::PI * 0.75;
    let label = agent_label(s.colors.pair(&other.session))
        .key("label")
        .role("button")
        .label(settings::tf("Go to {0}", &[&other.name]))
        .on_press(move |s: &mut Ink| {
            let camera = Camera {
                x: at.x,
                y: at.y,
                ..s.view.camera
            };
            s.set_camera(camera);
        })
        .child(
            icon(&icons::MARK_SMALL, 12.)
                .color(kit().c.text_base)
                .rotate(turn),
        );
    let place = row()
        .key(format!("away/{}", other.session))
        .absolute(left, top)
        .w(AWAY[0]);
    let place = if x > left + AWAY[0] {
        place.justify_end()
    } else {
        place
    };
    place.child(caption(s, label, other))
}

/// The shapes in the boolean group being worked on, which its outline can leave out.
fn operands(s: &Ink, mut shape: Shape) -> Shape {
    let shown = s.shown();
    let open = crate::shapes::open_booleans(s);
    let Some(group) = open.first().and_then(|id| shown.node(id)) else {
        return shape;
    };
    let editing = s.editing.as_ref().map(|editing| &editing.id);
    let color = accent(s, &group.id);
    for id in group.children.iter().filter(|id| Some(*id) != editing) {
        let item = shown.item(id).filter(|item| item.visible);
        if let Some((item, path)) = item.and_then(|item| Some((item, item.operand()?))) {
            shape = path::trace(s, shape, item, &path, color);
        }
    }
    shape
}

/// The masks around the layer being worked on, which are not drawn themselves.
fn masks(s: &Ink, mut shape: Shape) -> Shape {
    let shown = s.shown();
    let open = crate::appearance::open_masks(s);
    let Some(holder) = open.first().and_then(|id| shown.node(id)) else {
        return shape;
    };
    let editing = s.editing.as_ref().map(|editing| &editing.id);
    let color = accent(s, &holder.id);
    for id in holder.children.iter().filter(|id| Some(*id) != editing) {
        let mask = shown.node(id).filter(|node| node.is_mask());
        let Some(item) = mask
            .and_then(|_| shown.item(id))
            .filter(|item| item.visible)
        else {
            continue;
        };
        if let Some(path) = item.operand() {
            shape = path::trace(s, shape, item, &path, color);
        } else if let Some(points) = layer_corners(s, id) {
            shape = outline(shape, points, HAIR, color);
        }
    }
    shape
}

fn brackets(mut shape: Shape, arms: [[[f32; 2]; 3]; 4], width: f32, color: Color) -> Shape {
    let style = StrokeStyle::new()
        .with_cap(LineCap::Butt)
        .with_join(LineJoin::Miter);
    for points in arms {
        if ink().wet.is_none() {
            shape = shape.stroke_styled(points, false, width + 2., style.clone(), opposite(color));
        }
        shape = shape.stroke_styled(points, false, width, style.clone(), color);
    }
    shape
}

fn shape(s: &Ink, wires: &[(ink_model::Rect, crate::prototype::End)]) -> Shape {
    let ink = ink();
    let mut shape = masks(s, operands(s, Shape::new()));

    let moving = !matches!(s.gesture, Gesture::Idle | Gesture::Press { .. });
    if let Some(id) = s.hover.id.as_ref().filter(|id| {
        !moving
            && !s.selection.contains(id)
            && (ink.wet.is_none()
                || (s.editing.is_none() && s.writing.is_none() && s.tool == Tool::Select))
    }) && let Some(points) = layer_corners(s, id)
    {
        shape = match ink.wet {
            Some(wet) => shape.stroke_styled(points, true, 1.5, StrokeStyle::new(), wet.line),
            None => outline(shape, points, HAIR, ink.context.hint),
        };
    }

    if s.editing.is_none() {
        let sweep = matches!(s.gesture, Gesture::Marquee { .. });
        let handles = if ink.wet.is_some() && !appearance::active(s) {
            canvas::bounds_handles(s)
        } else {
            canvas::handles(s)
        };
        if let Some(wet) = ink.wet
            && !moving
            && let Some(parent) = s.single().and_then(|id| s.shown().parent(id))
            && s.shown()
                .node(parent)
                .is_some_and(|node| node.kind == ink_model::Kind::Group)
            && let Some(points) = layer_corners(s, parent)
        {
            let mut expanded = points;
            for i in 0..4 {
                for adjacent in [(i + 1) % 4, (i + 3) % 4] {
                    let [dx, dy] = [
                        points[i][0] - points[adjacent][0],
                        points[i][1] - points[adjacent][1],
                    ];
                    let length = dx.hypot(dy);
                    if length > 0. {
                        expanded[i][0] += 6. * dx / length;
                        expanded[i][1] += 6. * dy / length;
                    }
                }
            }
            shape = shape.stroke_styled(
                expanded,
                true,
                1.5,
                StrokeStyle::new().with_dash_array([5., 4.]),
                wet.edge,
            );
        }
        if ink.wet.is_none() || sweep || s.selection.len() > 1 || handles.is_none() {
            for id in &s.selection {
                if let Some(points) = layer_corners(s, id) {
                    let (width, color) = match ink.wet {
                        Some(_) if sweep => (1.5, Color::WHITE),
                        Some(wet) => (HAIR, wet.line),
                        None => (HAIR, ink.context.hint),
                    };
                    shape = if ink.wet.is_some() {
                        shape.stroke_styled(points, true, width, StrokeStyle::new(), color)
                    } else {
                        outline(shape, points, width, color)
                    };
                }
            }
        }
        let moving_layer = matches!(s.gesture, Gesture::Move { .. });
        if !sweep
            && (!moving_layer || ink.wet.is_some())
            && let Some(handles) = handles
        {
            shape = brackets(
                shape,
                handles.brackets(),
                2.,
                if ink.wet.is_some() {
                    Color::WHITE
                } else {
                    ink.selection
                },
            );
        }
        if !moving_layer && !sweep {
            shape = crate::inspector::spacing::bands(s, shape);
            for (handle, [x, y], parent) in crate::inspector::tidy::handles(s) {
                let half = if handle.axis == 0 {
                    point(0., 6.)
                } else {
                    point(6., 0.)
                };
                let d = parent.turn(half);
                shape = line(
                    shape,
                    [x - d.x, y - d.y],
                    [x + d.x, y + d.y],
                    4.,
                    ink.selection,
                );
            }
        }
    }

    for (a, b) in s.guides.iter().filter(|_| ink.wet.is_none()) {
        let [from, to] = [*a, *b].map(|p| s.view.to_screen(p));
        let vertical = a.x == b.x;
        let [dx, dy] = if vertical { [0., 4.] } else { [4., 0.] };
        let ends = [from, to].map(|[x, y]| ([x - dy, y - dx], [x + dy, y + dx]));
        let start = [from[0].min(to[0]) - dx, from[1].min(to[1]) - dy];
        let end = [from[0].max(to[0]) + dx, from[1].max(to[1]) + dy];
        for (u, v) in [(start, end), ends[0], ends[1]] {
            shape = shape.line(u, v, 3., LineCap::Square, opposite(ink.guide));
        }
        for (u, v) in [(start, end), ends[0], ends[1]] {
            shape = shape.line(u, v, HAIR, LineCap::Butt, ink.guide);
        }
    }

    match &s.gesture {
        Gesture::Marquee { .. } | Gesture::Draw { .. }
            if ink.wet.is_some() && s.canvas_ink.wash.is_some() => {}
        Gesture::Marquee { from, to, .. } | Gesture::Zoom { from, to } => {
            let area = crate::geometry::from_corners(*from, *to);
            shape = shape.rect(s.view.rect(area), ink.selection_fill);
            shape = outline(
                shape,
                corners(area).map(|p| s.view.to_screen(p)),
                HAIR,
                ink.selection,
            );
        }
        Gesture::Draw { area, .. } => {
            let area = *area;
            let points = corners(area).map(|p| s.view.to_screen(p));
            if s.tool == Tool::Polygon {
                let [x, y, w, h] = s.view.rect(area);
                let hull: Vec<_> = crate::shapes::polygon_outline(s, w, h)
                    .into_iter()
                    .map(|p| [x + p.x, y + p.y])
                    .collect();
                if canvas::drawing_line(s) {
                    shape = stroke(shape, hull, 1.5, ink.selection);
                } else {
                    shape = shape.fill(hull.clone(), ink.selection_fill).stroke_styled(
                        hull,
                        true,
                        1.5,
                        StrokeStyle::new(),
                        ink.selection,
                    );
                }
            } else if s.tool == Tool::Ellipse {
                let [x, y, w, h] = s.view.rect(area);
                let ring = (0..=64)
                    .map(|i| {
                        let (sin, cos) = (i as f32 / 64. * std::f32::consts::TAU).sin_cos();
                        [x + w / 2. + cos * w / 2., y + h / 2. + sin * h / 2.]
                    })
                    .collect::<Vec<_>>();
                shape = stroke(shape, ring, 1.5, ink.selection);
            } else {
                shape = shape.rect(s.view.rect(area), ink.selection_fill);
                shape = outline(shape, points, 1.5, ink.selection);
            }
        }
        _ => {}
    }

    let shape = crate::motion::timeline::overlay(s, shape);
    let shape = crate::prototype::overlay(s, path::overlay(s, shape), wires);
    appearance::overlay(s, shape)
}

/// Names above the frames on the canvas.
fn titles(s: &Ink) -> Vec<El> {
    let shown = s.shown();
    let pins = requests::directions::room(s);
    shown
        .document
        .roots
        .iter()
        .filter_map(|id| {
            let node = shown
                .node(id)
                .filter(|n| crate::edit::is_open_frame(n) && n.visible)?;
            let bounds = shown.item(id)?.bounds;
            let [x, y, w, _] = s.view.rect(bounds);
            let [width, height] = s.view.size;
            if requests::changes::covers_name(s, bounds) {
                return None;
            }
            if w < NAMED || x > width || x + w < 0. || y < 0. || y > height + LABEL_HEIGHT {
                return None;
            }
            let wet = ink().wet.is_some();
            let selected = s.selection.contains(id);
            let color = if wet && selected {
                kit().c.text_base
            } else if selected {
                accent(s, id)
            } else {
                ink().frame_label
            };
            let edge = opposite(color);
            let face = if wet && selected {
                ink().layer_active
            } else {
                kit().ty.ui
            };
            let mut name = text(node.name.as_str()).font(face).color(color).truncate();
            if !wet {
                name = name
                    .text_shadow(-1., 0., 0., edge)
                    .text_shadow(1., 0., 0., edge)
                    .text_shadow(0., -1., 0., edge)
                    .text_shadow(0., 1., 0., edge);
            }
            let pin = pins.get(id).copied();
            let room = w - pin.unwrap_or_default();
            let author = s.ext.activity.authors.get(id);
            if let Some((_, who, _)) = author {
                name = name.help(settings::tf("Created by {0}", &[who]));
            }
            if let Some((session, who, slot)) = author.filter(|_| room >= 100.) {
                let pair = ink().participant(who, *slot);
                let active = room >= 150. && s.ext.activity.working_on(s, session, id);
                name = row()
                    .items_center()
                    .gap(6.)
                    .max_w(room)
                    .child(name.min_w(0.).shrink())
                    .child(
                        stripe(pair)
                            .size(22., 6.)
                            .outline(1., 0., opposite(pair[0])),
                    )
                    .child(
                        text(who.as_str())
                            .font(kit().ty.ui)
                            .color(color)
                            .text_shadow(0., 1., 0., edge)
                            .max_w(room * 0.35)
                            .truncate()
                            .help_when_truncated(who.clone()),
                    )
                    .children(active.then(|| {
                        row().gap(2.).children(
                            [pair[0], pair[0].mix(pair[1], 0.5), pair[1]]
                                .map(|c| el().size(4., 6.).fill(c).outline(1., 0., opposite(c))),
                        )
                    }));
            }
            if pin.is_some() {
                let id = id.clone();
                name = name.on_layout_tx(move |s: &mut Ink, [_, _, w, _], tx| {
                    // Panning moves every name, which changes nothing here.
                    if !requests::directions::named(s, &id, w) {
                        tx.live_only();
                    }
                });
            }
            Some(
                row()
                    .key(format!("title/{id}"))
                    .absolute(x, y - if wet { 22. } else { LABEL_HEIGHT })
                    .w(room)
                    .h(if wet { 16. } else { LABEL_HEIGHT - 4. })
                    .items_center()
                    .child(name),
            )
        })
        .collect()
}

fn cursor_label(pair: [Color; 2]) -> El {
    row()
        .max_w(AWAY[0])
        .px(6.)
        .h(AWAY[1])
        .gap(6.)
        .items_center()
        .fill(kit().c.bg_base)
        .child(stripe(pair).size(22., 6.).shrink_by(0.))
}

fn agent_label(pair: [Color; 2]) -> El {
    cursor_label(pair).outline(1., 0., opposite(kit().c.bg_base))
}

fn caption(s: &Ink, tag: El, other: &ink_model::Presence) -> El {
    let k = &*kit();
    tag.child(
        text(other.name.as_str())
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .min_w(0.)
            .shrink()
            .truncate()
            .help_when_truncated(other.name.clone()),
    )
    .children(s.ext.activity.action(&other.session).map(|action| {
        text(action)
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .max_w(112.)
            .truncate()
            .help_when_truncated(action.to_owned())
    }))
}

fn tag(key: String, at: [f32; 2], label: &str, pair: [Color; 2]) -> El {
    el().key(key).absolute(at[0], at[1]).child(
        agent_label(pair).child(
            text(label)
                .font(kit().ty.ui)
                .color(kit().c.text_base)
                .truncate(),
        ),
    )
}

/// The selection's size under it, and other participants' names on theirs.
fn labels(s: &Ink) -> Vec<El> {
    let ink = ink();
    let mut out = vec![];
    // Someone with a pointer on the canvas has their name beside it.
    for other in beside(s).filter(|other| other.cursor.is_none()) {
        let Some(area) = s.bounds(&other.selection) else {
            continue;
        };
        let [x, y, ..] = s.view.rect(area);
        let pair = s.colors.pair(&other.session);
        let titled = other
            .selection
            .iter()
            .any(|id| s.shown().document.roots.contains(id));
        let above = if titled { LABEL_HEIGHT } else { 0. };
        out.push(
            caption(s, agent_label(pair), other)
                .key(format!("who/{}", other.session))
                .absolute(x, y - AWAY[1] - above - 2.),
        );
    }
    let measured = s.writing.is_none()
        && s.editing.is_none()
        && !crate::appearance::turns_model(s)
        && !matches!(s.gesture, Gesture::Marquee { .. })
        && !(ink.wet.is_some() && matches!(s.gesture, Gesture::Rotate { .. }));
    let area = match &s.gesture {
        Gesture::Draw { .. } if canvas::drawing_line(s) => None,
        Gesture::Draw { area, .. } => Some(*area),
        _ => s.bounds(&s.selection).filter(|_| measured),
    };
    if let Some(area) = area {
        let size = match s.single() {
            Some(id) if !matches!(s.gesture, Gesture::Draw { .. }) => {
                s.shown().local(id).unwrap_or(area)
            }
            _ => area,
        };
        let dimension = |v: f32| number(if ink.wet.is_some() { v.round() } else { v });
        let label = format!("{} × {}", dimension(size.width), dimension(size.height));
        let [x, y, w, h] = s.view.rect(area);
        let (fill, text_color) = if ink.wet.is_some() {
            (Color::WHITE, Color::BLACK)
        } else if s.single().is_some_and(|id| reusable(s, id)) {
            (ink.component, opposite(ink.component))
        } else {
            (ink.measure, ink.on_measure)
        };
        if ink.wet.is_some() && s.single().is_some_and(|id| s.shown().is_locked(id)) {
            out.push(
                icons::icon(&icons::LOCK, 14.)
                    .absolute(x + w / 2. - 7., y + h / 2. - 7.)
                    .color(Color::WHITE)
                    .drop_shadow(0., 1., 1., Color::BLACK)
                    .inert(),
            );
        }
        let draft = matches!(s.gesture, Gesture::Draw { .. }) && ink.wet.is_some();
        let gap = match ink.wet {
            Some(_) if draft => 13.,
            Some(_) => 15.,
            None => 12.,
        };
        let tag = row().h(18.).items_center().gap(4.).fill(fill);
        let tag = if draft {
            tag.w(74.).justify_center()
        } else if ink.wet.is_some() {
            tag.px(9.)
        } else {
            tag.px(6.).outline(1., 0., opposite(fill))
        };
        out.push(
            row()
                .key("measure")
                .absolute(x + w / 2. - SIZE_TAG_WIDTH / 2., y + h + gap)
                .w(SIZE_TAG_WIDTH)
                .justify_center()
                .child(
                    tag.children(s.single().filter(|id| !draft && reusable(s, id)).map(|id| {
                        let glyph = if s.shown().node(id).is_some_and(|node| node.component) {
                            &icons::COMPONENT
                        } else {
                            &icons::INSTANCE
                        };
                        icons::icon(glyph, 12.).color(text_color)
                    }))
                    .child(text(label).font(kit().ty.mono).color(text_color)),
                ),
        );
    }
    out
}

/// A measurement without needless decimals.
pub fn number(value: f32) -> String {
    let rounded = (value * 100.).round() / 100.;
    format!("{}", if rounded == 0. { 0. } else { rounded })
}

/// The text field over a text layer being typed in.
fn writing(s: &Ink) -> Option<El> {
    let crate::state::Writing { id, edit, .. } = s.writing.as_ref()?;
    let node = s.shown().node(id)?;
    let local = s.shown().local(id)?;
    let zoom = s.view.camera.zoom;
    let (w, h) = (local.width * zoom, local.height * zoom);
    // The field can't follow several styles, so a caret of our own does.
    let ours = typography::draws_caret(s);
    let style = typography::field_style(node, s.shown().item(id), zoom);
    let (left, width) = typography::field_box(node, w, zoom);
    // Keep input, selection and the caret here. Only the scene paints glyphs, even
    // while a previous canvas frame is still on screen.
    let clear = ink().selection.alpha(0.);
    let field = text_input(edit, style)
        .key("writing")
        .color(clear)
        .no_focus_ring()
        .return_inserts_newline(true)
        .w(width)
        .label(crate::settings::t("Text"))
        .on_edit(|s: &mut Ink| &mut s.writing.get_or_insert_default().edit)
        .on_input_change(|s: &mut Ink, _| canvas::preview_writing(s))
        .on_input_key(|s: &mut Ink, e, tx| {
            if typography::input_key(s, e, tx) {
                return true;
            }
            let done = e.key == rune::Key::Escape || (e.key == rune::Key::Enter && e.mods.cmd);
            if done {
                canvas::finish_writing(s);
                typography::forget(s);
                tx.blur();
            }
            done
        });
    let field = if ours {
        field.caret(clear, clear)
    } else {
        field_marks(field, ink().selection)
    };
    let field = typography::field(field, node, Some(local.height), zoom);
    Some(
        over_layer(s, id)?
            .key("writing-box")
            .child(el().absolute(left, 0.).child(field))
            .children(typography::over(s, [w, h])),
    )
}

/// The words that keep their inspector settings open after typing.
fn chosen_words(s: &Ink) -> Option<El> {
    let (id, covers) = typography::kept(s)?;
    Some(over_layer(s, &id)?.key("chosen-words").children(covers))
}

/// A box over a layer that turns with it.
fn over_layer(s: &Ink, id: &str) -> Option<El> {
    let local = s.shown().local(id)?;
    let zoom = s.view.camera.zoom;
    let middle = center(ink_model::Rect {
        x: 0.,
        y: 0.,
        ..local
    });
    let world = s.shown().world(id);
    let [cx, cy] = s.view.to_screen(world.apply(middle));
    let (w, h) = (local.width * zoom, local.height * zoom);
    let mirrored = if world.is_mirrored() { -1. } else { 1. };
    Some(
        el().absolute(cx - w / 2., cy - h / 2.)
            .size(w, h)
            .rotate(world.degrees().to_radians())
            .scale_xy(mirrored, 1.),
    )
}
