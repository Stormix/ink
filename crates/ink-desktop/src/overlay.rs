//! The canvas and everything drawn over the artwork: outlines, handles, guides and participants.

#[cfg(not(ink_hot_view))]
pub mod activity;
mod reservations;

use std::sync::Mutex;

use ink_model::{Camera, Point};
use rune::{Color, El, LineCap, PointerButton, Shape, el, icon, row, text, text_input};

use crate::{
    appearance, brand,
    canvas::{self, Gesture, LABEL_HEIGHT, NAMED, beside},
    geometry::{center, corners, point},
    icons, path, requests,
    settings::{self, navigate},
    state::{Ink, Tool, is_virtual},
    theme::{ink, kit},
    typography,
};

const HAIR: f32 = 1.;
/// How large a document pixel is on screen before the lines between them show.
const PIXEL_GRID_ZOOM: f32 = 8.;

/// Room for a name at the edge of the canvas.
const AWAY: [f32; 2] = [248., 20.];
/// Between pointers at the same place.
const STACKED: f32 = 28.;

pub fn outline(shape: Shape, points: [[f32; 2]; 4], width: f32, color: Color) -> Shape {
    let mut points = points.to_vec();
    points.push(points[0]);
    points.push(points[1]);
    shape.stroke(points, width, color)
}

fn line(shape: Shape, a: [f32; 2], b: [f32; 2], width: f32, color: Color) -> Shape {
    shape.line(a, b, width, LineCap::Butt, color)
}

fn square(shape: Shape, [x, y]: [f32; 2], size: f32, fill: Color, edge: Color) -> Shape {
    let half = size / 2.;
    shape
        .rounded_rect(
            [x - half - 1., y - half - 1., size + 2., size + 2.],
            2.,
            edge,
        )
        .rounded_rect([x - half, y - half, size, size], 1., fill)
}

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

fn accent(s: &Ink, id: &str) -> Color {
    let shown = s.shown();
    let reusable =
        is_virtual(id) || shown.is_instance(id) || shown.node(id).is_some_and(|n| n.component);
    if reusable {
        ink().component
    } else {
        ink().selection
    }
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
        .label(crate::settings::t("Canvas"))
        .pointer_buttons([PointerButton::Middle])
        .on_layout(|s: &mut Ink, [_, _, w, h]| s.resized([w, h]))
        .on_drag(canvas::drag)
        .on_pointer_move_local(canvas::hover)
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
    let artwork = s.renderer.pieces(s.view).into_iter().map(|piece| {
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
    canvas
        .child(
            el().key("artwork")
                .absolute(0., 0.)
                .size(w, h)
                .children(artwork),
        )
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
        .child(
            el().key("overlay")
                .absolute(0., 0.)
                .size(w, h)
                .shape(shape(s, &wires)),
        )
        .children(labels(s))
        .children(crate::prototype::labels(s, &wires))
        .children(reservations::tags(s))
        .children(chosen_words(s))
        .children(writing(s))
        .children(pointers(s))
        .children(crate::browser::controls(s))
        .children(requests::overlay(s))
}

/// Dots that move with the document and thin out instead of crowding when zoomed.
fn grid(s: &Ink) -> El {
    let ink = ink();
    let [w, h] = s.view.size;
    let mut pitch = ink.dot_pitch * s.view.camera.zoom;
    while pitch < ink.dot_pitch * 0.75 {
        pitch *= 2.;
    }
    while pitch > ink.dot_pitch * 1.5 {
        pitch /= 2.;
    }
    let origin = s.view.to_screen(Point::default());
    let start = origin.map(|o| o.rem_euclid(pitch) - pitch);
    el().key("grid")
        .absolute(start[0], start[1])
        .size(w + pitch * 2., h + pitch * 2.)
        .pixel_snap(false)
        .pixels_tile(&dot_tile(ink.dot), [pitch, pitch])
}

/// The canvas's dots at their own size, to stand for a canvas elsewhere.
pub fn dots() -> El {
    let ink = ink();
    el().absolute(0., 0.)
        .w_full()
        .h_full()
        .pixels_tile(&dot_tile(ink.dot), [ink.dot_pitch, ink.dot_pitch])
}

/// One soft dot in the middle of a transparent square. Kept until the theme changes its colour.
fn dot_tile(color: [u8; 3]) -> rune::Pixels {
    static TILE: Mutex<Option<([u8; 3], rune::Pixels)>> = Mutex::new(None);
    const SIDE: u32 = 72;
    let mut kept = TILE.lock().unwrap();
    if let Some((_, tile)) = kept.as_ref().filter(|(of, _)| *of == color) {
        return tile.clone();
    }
    let radius = 3.4;
    let rgba = (0..SIDE * SIDE)
        .flat_map(|i| {
            let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
            let away = (x - SIDE as f32 / 2.).hypot(y - SIDE as f32 / 2.);
            let cover = (radius + 0.5 - away).clamp(0., 1.);
            [color[0], color[1], color[2], (cover * 255.) as u8]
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
        shape = line(shape, [x, 0.], [x, h], HAIR, color);
    }
    for step in 0..=(h / zoom) as u32 + 1 {
        let [_, y] = s.view.to_screen(point(0., start.y.floor() + step as f32));
        shape = line(shape, [0., y], [w, y], HAIR, color);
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
    let mut edge = vec![];
    let mut taken: Vec<[f32; 2]> = vec![];
    beside(s)
        .filter_map(|other| Some((other, other.cursor?)))
        .map(|(other, at)| {
            let color = s.colors.color(&other.session);
            let caption = s.ext.activity.caption(&other.session, &other.name);
            let [x, y] = s.view.to_screen(at);
            if x < 0. || y < 0. || x > width || y > height {
                return away(s, other, at, &caption, &mut edge);
            }
            // Agents at the same layer point at the same place, and each name has to show.
            let mut below = 0.;
            while taken
                .iter()
                .any(|place| (place[0] - x).abs() < 120. && (place[1] - y - below).abs() < STACKED)
            {
                below += STACKED;
            }
            taken.push([x, y + below]);
            let label = tag(
                format!("name/{}", other.session),
                [18., 19.],
                &caption,
                color,
                ink().on_presence,
            )
            .instant_changes();
            let mut mark = el()
                .key("mark")
                .offset(at.x * zoom, at.y * zoom + below)
                .child(brand::pointer(color).absolute(0., 0.))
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
fn away(
    s: &Ink,
    other: &ink_model::Presence,
    at: Point,
    caption: &str,
    taken: &mut Vec<[f32; 2]>,
) -> El {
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
    let ink = ink();
    // The pointer is drawn aiming up and to the left.
    let turn = (y - top).atan2(x - left) + std::f32::consts::PI * 0.75;
    let label = row()
        .key("label")
        .max_w(AWAY[0])
        .h(17.)
        .px(5.)
        .gap(4.)
        .items_center()
        .radius(kit().radius.xs)
        .fill(s.colors.color(&other.session))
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
                .color(ink.on_presence)
                .rotate(turn),
        )
        .child(
            text(caption)
                .font(kit().ty.small_medium)
                .color(ink.on_presence)
                .truncate(),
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
    place.child(label)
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
        let Some(item) = mask.and_then(|_| shown.item(id)).filter(|item| item.visible) else {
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

fn shape(s: &Ink, wires: &[(ink_model::Rect, crate::prototype::End)]) -> Shape {
    let ink = ink();
    let mut shape = masks(s, operands(s, Shape::new()));

    let moving = !matches!(s.gesture, Gesture::Idle | Gesture::Press { .. });
    if let Some(id) = s
        .hover
        .id
        .as_ref()
        .filter(|id| !moving && !s.selection.contains(id))
        && let Some(points) = layer_corners(s, id)
    {
        shape = outline(shape, points, HAIR, accent(s, id));
    }

    if s.editing.is_none() {
        for id in &s.selection {
            if let Some(points) = layer_corners(s, id) {
                let width = if s.selection.len() == 1 { 1.5 } else { HAIR };
                shape = outline(shape, points, width, accent(s, id));
            }
        }
        if s.selection.len() > 1
            && let Some(area) = s.bounds(&s.selection)
        {
            shape = outline(
                shape,
                corners(area).map(|p| s.view.to_screen(p)),
                HAIR,
                ink.selection,
            );
        }
        if !matches!(s.gesture, Gesture::Move { .. } | Gesture::Marquee { .. }) {
            let color = s
                .selection
                .first()
                .map_or(ink.selection, |id| accent(s, id));
            for (_, at) in canvas::handles(s).into_iter().take(4) {
                shape = square(shape, at, ink.handle_size, ink.handle, color);
            }
            for (handle, [x, y], parent) in crate::inspector::tidy::handles(s) {
                let half = if handle.axis == 0 {
                    point(0., 6.)
                } else {
                    point(6., 0.)
                };
                let d = parent.turn(half);
                shape = shape.line(
                    [x - d.x, y - d.y],
                    [x + d.x, y + d.y],
                    4.,
                    LineCap::Round,
                    ink.selection,
                );
            }
        }
    }

    for (a, b) in &s.guides {
        shape = line(
            shape,
            s.view.to_screen(*a),
            s.view.to_screen(*b),
            HAIR,
            ink.guide,
        );
    }

    match &s.gesture {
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
            if s.tool == Tool::Ellipse {
                let [x, y, w, h] = s.view.rect(area);
                let ring = (0..=64)
                    .map(|i| {
                        let (sin, cos) = (i as f32 / 64. * std::f32::consts::TAU).sin_cos();
                        [x + w / 2. + cos * w / 2., y + h / 2. + sin * h / 2.]
                    })
                    .collect::<Vec<_>>();
                shape = shape.stroke(ring, 1.5, ink.selection);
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
            let [x, y, w, _] = s.view.rect(shown.item(id)?.bounds);
            let [width, height] = s.view.size;
            if w < NAMED || x > width || x + w < 0. || y < 0. || y > height + LABEL_HEIGHT {
                return None;
            }
            let color = if s.selection.contains(id) {
                accent(s, id)
            } else {
                ink().frame_label
            };
            let mut name = text(node.name.as_str())
                .font(kit().ty.small)
                .color(color)
                .truncate();
            let pin = pins.get(id).copied();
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
                    .absolute(x, y - LABEL_HEIGHT)
                    .w(w - pin.unwrap_or_default())
                    .h(LABEL_HEIGHT - 4.)
                    .items_center()
                    .child(name),
            )
        })
        .collect()
}

fn tag(key: String, at: [f32; 2], label: &str, fill: Color, ink: Color) -> El {
    el().key(key).absolute(at[0], at[1]).child(
        row()
            .max_w(AWAY[0])
            .px(5.)
            .h(17.)
            .items_center()
            .radius(kit().radius.xs)
            .fill(fill)
            .child(
                text(label)
                    .font(kit().ty.small_medium)
                    .color(ink)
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
        let color = s.colors.color(&other.session);
        out.push(tag(
            format!("who/{}", other.session),
            [x - 1., y - 19.],
            &s.ext.activity.caption(&other.session, &other.name),
            color,
            ink.on_presence,
        ));
    }
    let measured =
        s.writing.is_none() && s.editing.is_none() && !matches!(s.gesture, Gesture::Marquee { .. });
    let area = match &s.gesture {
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
        let label = format!("{} × {}", number(size.width), number(size.height));
        let [x, y, w, h] = s.view.rect(area);
        const WIDTH: f32 = 160.;
        out.push(
            row()
                .key("measure")
                .absolute(x + w / 2. - WIDTH / 2., y + h + 7.)
                .w(WIDTH)
                .justify_center()
                .child(
                    row()
                        .px(5.)
                        .h(17.)
                        .items_center()
                        .radius(kit().radius.xs)
                        .fill(s.single().map_or(ink.measure, |id| {
                            if accent(s, id) == ink.component {
                                ink.component
                            } else {
                                ink.measure
                            }
                        }))
                        .child(text(label).font(kit().ty.small).color(
                            if s.single().is_some_and(|id| accent(s, id) == ink.component) {
                                ink.on_presence
                            } else {
                                ink.on_measure
                            },
                        )),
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
    let [caret, cover] = if ours { [0., 0.] } else { [1., 0.25] };
    let style = typography::field_style(node, s.shown().item(id), zoom);
    let (left, width) = typography::field_box(node, w, zoom);
    // Keep input, selection and the caret here. Only the scene paints glyphs, even
    // while a previous canvas frame is still on screen.
    let field = text_input(edit, style)
        .key("writing")
        .color(ink().selection.alpha(0.))
        .caret(ink().selection.alpha(caret), ink().selection.alpha(cover))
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
