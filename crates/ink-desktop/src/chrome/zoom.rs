use rune::{Cursor, Drag, El, Key, Phase, Tx, col, el, row, text};
use rune_kit::{Placement, Popover};

use super::{Ink, Open, icons, ink, keyboard_button, kit, mini, t};
use crate::{settings::navigate, wet::Pours, widgets};

const WIDTH: f32 = 220.;
const MAP: f32 = 132.;
const STEP: f32 = 86.;
const STOPS: [f32; 7] = [0.1, 0.25, 0.5, 1., 2., 4., 8.];

pub(super) fn bar(s: &Ink, layer: &mut Vec<El>, trigger: El) -> El {
    let open = s.open == Some(Open::Zoom);
    let trigger = trigger.on_press(move |s: &mut Ink| s.open = (!open).then_some(Open::Zoom));
    let k = &*kit();
    let mut popup = Popover::new("zoom-menu")
        .content_key("zoom-menu-menu")
        .trigger(trigger)
        .open(open)
        .focus_return_key("zoom")
        .label(t("Zoom"))
        .placement(Placement::Top)
        .gutter(11.)
        .width(WIDTH + 16.)
        .padding(0.)
        .surface_fill(k.c.layer_01)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        popup = popup.child(
            col()
                .w_full()
                .h(231.)
                .px(8.)
                .py(8.)
                .child(map(s))
                .child(dial(s))
                .child(presets(s).mt(8.)),
        );
    }
    let step = |key: &'static str, glyph, label, factor| {
        mini(key.into(), glyph, label, move |s, tx| {
            let from = s.view.camera;
            s.zoom_by(factor);
            animate(s, from, tx)
        })
        .size(28., 28.)
        .help_above()
    };
    widgets::pass_wheel(
        widgets::bar("zoom-bar")
            .px(3.)
            .py(3.)
            .gap(1.)
            .child(step("zoom-out", &icons::MINUS, "Zoom out", 0.8))
            .child(popup.pour_up(k, layer))
            .child(step("zoom-in", &icons::PLUS, "Zoom in", 1.25)),
    )
}

fn animate(s: &mut Ink, from: ink_model::Camera, tx: &mut Tx) {
    let to = std::mem::replace(&mut s.view.camera, from);
    navigate::travel(s, to, tx);
}

fn map(s: &Ink) -> El {
    let k = &*kit();
    let roots = &s.shown().document.roots;
    let bounds = s.bounds(roots).unwrap_or_default();
    let scale = ((WIDTH - 44.) / bounds.width.max(1.))
        .min((MAP - 32.) / bounds.height.max(1.))
        .min(0.182);
    let ox = 22. - bounds.x * scale;
    let oy = 16. - bounds.y * scale;
    let mut map = el()
        .key("zoom/map")
        .size(WIDTH, MAP)
        .fill(k.c.bg_base)
        .clip_rounded(0.)
        .hit()
        .cursor(Cursor::Grab)
        .focusable(true)
        .focus_ring(1.5, 2., k.c.border_focus)
        .on_key(|s: &mut Ink, e, _| {
            let (dx, dy) = match e.key {
                Key::Left => (-1., 0.),
                Key::Right => (1., 0.),
                Key::Up => (0., -1.),
                Key::Down => (0., 1.),
                _ => return false,
            };
            navigate::stop(s);
            let mut camera = s.view.camera;
            camera.x += dx * 40. / camera.zoom;
            camera.y += dy * 40. / camera.zoom;
            s.set_camera(camera);
            true
        })
        .label(t("Zoom"));
    for id in roots {
        let Some(item) = s.shown().item(id) else {
            continue;
        };
        let area = item.bounds;
        let active = s
            .selection
            .iter()
            .any(|key| key == id || s.shown().ancestry(key).any(|p| p == id));
        let color = if active {
            k.c.text_base
        } else {
            k.c.icon_faint
        };
        map = map.child(
            el().absolute(ox + area.x * scale, oy + area.y * scale)
                .size((area.width * scale).max(1.), (area.height * scale).max(1.))
                .inert()
                .fill(color),
        );
    }
    let [l, t, r, b] = s.insets();
    let [w, h] = s.view.size;
    let tl = s.view.to_world([l, t]);
    let br = s.view.to_world([w - r, h - b]);
    let [x, y, right, bottom] = [
        ox + tl.x * scale,
        oy + tl.y * scale,
        ox + br.x * scale,
        oy + br.y * scale,
    ];
    let overlay = |x, y, w: f32, h: f32| {
        el().absolute(x, y)
            .size(w.max(0.), h.max(0.))
            .inert()
            .fill(ink().canvas.alpha(0.53))
    };
    let [x0, x1] = [x, right].map(|v| v.clamp(0., WIDTH));
    let [y0, y1] = [y, bottom].map(|v| v.clamp(0., MAP));
    map.child(overlay(0., 0., WIDTH, y0))
        .child(overlay(0., y1, WIDTH, MAP - y1))
        .child(overlay(0., y0, x0, y1 - y0))
        .child(overlay(x1, y0, WIDTH - x1, y1 - y0))
        .child(
            el().absolute(x, y)
                .size(right - x, bottom - y)
                .border(1.5, k.c.border_focus)
                .inert(),
        )
        .on_drag(move |s: &mut Ink, drag: &mut Drag, _: &mut Tx| {
            if drag.phase == Phase::Down {
                drag.data_xy = [s.view.camera.x, s.view.camera.y];
            }
            if drag.cancelled() {
                let [x, y] = drag.data_xy;
                s.set_camera(ink_model::Camera {
                    x,
                    y,
                    ..s.view.camera
                });
                return;
            }
            navigate::stop(s);
            let zoom = s.view.camera.zoom;
            s.set_camera(ink_model::Camera {
                x: (drag.x - ox) / scale - (l - r) / (2. * zoom),
                y: (drag.y - oy) / scale - (t - b) / (2. * zoom),
                zoom,
            });
        })
}

fn dial(s: &Ink) -> El {
    let k = &*kit();
    let zoom = s.view.camera.zoom;
    let at = zoom.log2();
    let set = |s: &mut Ink, target: f32| {
        navigate::stop(s);
        s.zoom_by(target.clamp(0.1, 8.) / s.view.camera.zoom);
    };
    let mut dial = el()
        .key("zoom/dial")
        .size(WIDTH, 46.)
        .clip_rounded(0.)
        .role("slider")
        .label(t("Zoom"))
        .focusable(true)
        .focus_ring(1.5, 2., k.c.border_focus)
        .cursor(Cursor::ResizeEw)
        .range_value(f64::from((zoom * 100.).clamp(10., 800.)), 10., 800.)
        .a11y_value(format!("{:.0}%", zoom * 100.))
        .on_step(move |s: &mut Ink, by, _| set(s, (at + by as f32 * 0.1).exp2()))
        .on_key(move |s: &mut Ink, e, _| {
            let target = match e.key {
                Key::Home => 0.1,
                Key::End => 8.,
                Key::Left | Key::Down => (at - 0.1).exp2(),
                Key::Right | Key::Up => (at + 0.1).exp2(),
                _ => return false,
            };
            set(s, target);
            true
        })
        .hit();
    let center = WIDTH / 2.;
    for i in -34..=30 {
        let x = center + (i as f32 / 10. - at) * STEP;
        if (0. ..WIDTH).contains(&x) {
            let height = if i % 5 == 0 { 14. } else { 8. };
            dial = dial.child(
                el().absolute(x, 4.)
                    .size(1., height)
                    .inert()
                    .fill(k.c.icon_faint),
            );
        }
    }
    for stop in STOPS {
        let x = center + (stop.log2() - at) * STEP;
        if !(-20. ..WIDTH + 20.).contains(&x) {
            continue;
        }
        let color = if (stop / zoom - 1.).abs() < 0.04 {
            k.c.text_base
        } else {
            k.c.text_muted
        };
        dial = dial.child(
            row()
                .absolute(x - 20., 30.)
                .size(40., 16.)
                .center()
                .inert()
                .child(
                    text(format!("{:.0}", stop * 100.))
                        .font(k.ty.mono)
                        .color(color),
                ),
        );
    }
    dial.child(
        el().absolute(center - 1., 4.)
            .size(2., 24.)
            .fill(k.c.text_base)
            .inert(),
    )
    .on_drag(|s: &mut Ink, drag: &mut Drag, _: &mut Tx| {
        if drag.phase == Phase::Down {
            navigate::stop(s);
            drag.data_xy[0] = s.view.camera.zoom.log2();
            return;
        }
        if drag.cancelled() {
            s.zoom_by(drag.data_xy[0].exp2() / s.view.camera.zoom);
            return;
        }
        let at = drag.data_xy[0] - drag.dx / STEP;
        let zoom = STOPS
            .into_iter()
            .find(|z| (z.log2() - at).abs() < 0.05)
            .unwrap_or_else(|| at.exp2().clamp(0.1, 8.));
        s.zoom_by(zoom / s.view.camera.zoom);
    })
}

fn presets(s: &Ink) -> El {
    let k = &*kit();
    let mut strip = row().size(WIDTH, 29.).fill(ink().field).focus_group();
    for (index, label) in ["Fit", "Selection", "100%"].into_iter().enumerate() {
        let key = ["fit-all", "fit-selection", "zoom-actual"][index];
        let enabled = index != 1 || !s.selection.is_empty();
        let tile = row()
            .h_full()
            .w(0.)
            .grow(1.)
            .center()
            .role("button")
            .key(key)
            .label(t(label))
            .child(text(t(label)).font(k.ty.ui).color(if enabled {
                k.c.text_muted
            } else {
                k.c.icon_faint
            }));
        let tile = if enabled {
            keyboard_button(k.interactive(tile)).on_press(move |s: &mut Ink, tx: &mut Tx| {
                let from = s.view.camera;
                match index {
                    0 => s.zoom_to(None, 1.),
                    1 => s.zoom_to(Some(&s.selection.clone()), 4.),
                    _ => s.zoom_by(1. / from.zoom),
                }
                animate(s, from, tx);
            })
        } else {
            tile
        };
        strip = strip.child(tile);
    }
    crate::wet::segments("zoom/presets", false, None, strip)
}
