//! Scrolling and zooming the canvas the way the preferences ask.

use ink_model::Camera;
use rune::{MagnifyEvent, RegionToken, RetainedRegion, Tx, WheelEvent};

use super::{prefs, prefs::Wheel, reduced_motion};
use crate::state::Ink;

/// How quickly an eased wheel step arrives, and how quickly a fling slows, per second.
const EASE: f64 = 18.;
const DRAG: f64 = 4.5;
/// Seconds the canvas takes to go somewhere it was asked to show.
const TRAVEL: f64 = 0.35;
/// Points per second below which a fling is over.
const STILL: f32 = 12.;

/// Movement that goes on after the input. It ends if anything else moves the camera.
#[derive(Clone, Copy, Debug, Default)]
pub enum Glide {
    #[default]
    Rest,
    /// The rest of a wheel step, in points.
    Ease {
        left: [f32; 2],
        at: f64,
        camera: Camera,
    },
    /// Coasting, in points per second.
    Coast {
        speed: [f32; 2],
        at: f64,
        camera: Camera,
    },
    /// On the way to a place, since a moment.
    Travel {
        from: Camera,
        to: Camera,
        since: f64,
        camera: Camera,
    },
}

/// Parts of the window that redraw on their own: those that follow the camera, and the layer rows.
#[derive(Default)]
pub struct Regions {
    pub canvas: RetainedRegion,
    pub zoom: RetainedRegion,
    pub layers: RetainedRegion,
    pub web: RetainedRegion,
}

/// Ends a handler that only changed which layer the pointer is over.
pub fn hovered(s: &Ink, tx: &mut Tx) {
    let Regions { canvas, layers, .. } = &s.ext.settings.regions;
    if !canvas.is_mounted() {
        return;
    }
    if layers.is_mounted() {
        tx.invalidate_region(layers.token());
    }
    tx.retained_only(canvas.token());
    // Others see where the pointer is.
    tx.request_poll();
}

/// What the window showed before the camera moved.
#[derive(Clone, Copy)]
pub struct Before {
    zoom: f32,
    following: bool,
}

impl Before {
    pub fn of(s: &Ink) -> Self {
        Self {
            zoom: s.view.camera.zoom,
            following: s.following.is_some(),
        }
    }

    /// The canvas, with the zoom level already asked to redraw if it changed. `None` when the
    /// whole window has to: the status bar names who is followed, and moving by hand stops that.
    /// The bar of a browser page is part of the window and follows its page.
    fn region(self, s: &Ink, tx: &mut Tx) -> Option<RegionToken> {
        let Regions { canvas, zoom, .. } = &s.ext.settings.regions;
        let whole =
            self.following || s.browser.has_bar() || s.open == Some(crate::state::Open::Zoom);
        if whole || !canvas.is_mounted() || !zoom.is_mounted() {
            return None;
        }
        if self.zoom != s.view.camera.zoom {
            tx.invalidate_region(zoom.token());
        }
        Some(canvas.token())
    }

    /// Ends a handler that did nothing but move the camera.
    pub fn moved(self, s: &Ink, tx: &mut Tx) {
        if let Some(canvas) = self.region(s, tx) {
            tx.retained_only(canvas);
            // Rune only polls after a handler by itself when the whole view is stale, and the
            // artwork is requested in `poll`.
            tx.request_poll();
        }
    }
}

fn pan(s: &mut Ink, [dx, dy]: [f32; 2]) {
    let camera = s.view.camera;
    s.set_camera(Camera {
        x: camera.x - dx / camera.zoom,
        y: camera.y - dy / camera.zoom,
        ..camera
    });
}

fn glides() -> bool {
    prefs::prefs().momentum && !reduced_motion()
}

pub fn wheel(s: &mut Ink, e: WheelEvent, tx: &mut Tx) -> bool {
    if !e.mods.cmd && e.dy != 0. && crate::appearance::wheel(s, [e.x, e.y], e.dy, tx) {
        return true;
    }
    let prefs = prefs::prefs();
    let before = Before::of(s);
    // Rune sends Control+wheel as magnify, but Command+wheel arrives here.
    if (super::MAC && e.mods.cmd) || (prefs.wheel == Wheel::Zoom && !e.precise && !e.mods.shift) {
        let turn = if prefs.reverse_zoom { -e.dy } else { e.dy };
        let factor = (turn * 0.0025 * prefs.scroll_speed).exp();
        stop(s);
        s.set_camera(s.view.zoom_at([e.x, e.y], s.view.camera.zoom * factor));
        before.moved(s, tx);
        return true;
    }
    let step = [e.dx, e.dy].map(|d| d * prefs.scroll_speed);
    if e.precise || !glides() {
        stop(s);
        pan(s, step);
        before.moved(s, tx);
        return true;
    }
    let (left, at) = match s.ext.settings.glide {
        Glide::Ease { left, at, camera } if camera == s.view.camera => (left, at),
        _ => ([0.; 2], tx.clock()),
    };
    s.following = None;
    s.ext.settings.glide = Glide::Ease {
        left: [left[0] + step[0], left[1] + step[1]],
        at,
        camera: s.view.camera,
    };
    if !before.following {
        tx.live_only();
    }
    tx.wake_at(tx.clock());
    true
}

/// A pinch, or Ctrl and the wheel. Windows reports both the same way.
pub fn magnify(s: &mut Ink, e: MagnifyEvent, tx: &mut Tx) -> bool {
    let prefs = prefs::prefs();
    let before = Before::of(s);
    let mut factor = 1. + e.delta;
    if tx.mods().ctrl && factor > 0. {
        factor = factor.powf(prefs.scroll_speed);
        if prefs.reverse_zoom {
            factor = 1. / factor;
        }
    }
    stop(s);
    s.set_camera(s.view.zoom_at([e.x, e.y], s.view.camera.zoom * factor));
    before.moved(s, tx);
    true
}

/// Keeps the canvas moving after a drag lets go at `speed`, in points per second.
pub fn fling(s: &mut Ink, speed: [f32; 2], tx: &mut Tx) {
    if !glides() || speed[0].hypot(speed[1]) < STILL * 8. {
        return;
    }
    s.ext.settings.glide = Glide::Coast {
        speed: speed.map(|v| v.clamp(-6000., 6000.)),
        at: tx.clock(),
        camera: s.view.camera,
    };
    tx.wake_at(tx.clock());
}

/// Takes the canvas to `to`, at once with reduced motion. Moving it by hand meanwhile ends that.
pub fn travel(s: &mut Ink, to: Camera, tx: &mut Tx) {
    let from = s.view.camera;
    if reduced_motion() || from == to {
        stop(s);
        s.restore_camera(to);
        return;
    }
    // It counts as fitted from here on, so nothing else fits the canvas on the way.
    s.restore_camera(from);
    let since = tx.clock();
    s.ext.settings.glide = Glide::Travel {
        from,
        to,
        since,
        camera: from,
    };
    tx.wake_at(since);
}

/// The camera `part` of the way, from 0 to 1. A change of zoom keeps one point of the window
/// still, so the place that is asked for never swings out of sight.
fn between(from: Camera, to: Camera, part: f32) -> Camera {
    if part >= 1. {
        return to;
    }
    let zoom = from.zoom * (to.zoom / from.zoom).powf(part);
    let whole = 1. / from.zoom - 1. / to.zoom;
    let part = match (to.zoom / from.zoom - 1.).abs() < 0.01 {
        true => part,
        false => (1. / from.zoom - 1. / zoom) / whole,
    };
    Camera {
        x: from.x + (to.x - from.x) * part,
        y: from.y + (to.y - from.y) * part,
        zoom,
    }
}

pub fn stop(s: &mut Ink) {
    s.ext.settings.glide = Glide::Rest;
}

/// Moves a glide on by one frame. True when the whole window has to redraw for it.
pub fn step(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let (by, next) = match s.ext.settings.glide {
        Glide::Rest => return false,
        Glide::Ease { camera, .. } | Glide::Coast { camera, .. } | Glide::Travel { camera, .. }
            if camera != s.view.camera =>
        {
            stop(s);
            return false;
        }
        Glide::Travel {
            from, to, since, ..
        } => {
            let age = (now - since).max(0.);
            let part = if crate::theme::ink().wet.is_some() {
                // Unit step response of a 190 / 27 spring.
                let omega = (190_f64 - 13.5 * 13.5).sqrt();
                let (sin, cos) = (age * omega).sin_cos();
                let left = (-13.5 * age).exp() * (cos + sin * 13.5 / omega);
                if left < 0.0001 { 1. } else { 1. - left as f32 }
            } else {
                1. - (1. - (age / TRAVEL).min(1.) as f32).powi(3)
            };
            let camera = between(from, to, part);
            let before = Before::of(s);
            s.set_camera(camera);
            s.ext.settings.glide = if part >= 1. {
                Glide::Rest
            } else {
                tx.wake_at(now);
                Glide::Travel {
                    from,
                    to,
                    since,
                    camera,
                }
            };
            return redraw(s, before, tx);
        }
        Glide::Ease { left, at, camera } => {
            let part = 1. - (-(now - at).clamp(0., 0.05) * EASE).exp() as f32;
            if left[0].hypot(left[1]) < 0.4 {
                (left, Glide::Rest)
            } else {
                let by = left.map(|d| d * part);
                let left = [left[0] - by[0], left[1] - by[1]];
                (
                    by,
                    Glide::Ease {
                        left,
                        at: now,
                        camera,
                    },
                )
            }
        }
        Glide::Coast { speed, at, camera } => {
            let elapsed = (now - at).clamp(0., 0.05);
            let by = speed.map(|v| v * elapsed as f32);
            let speed = speed.map(|v| v * (-elapsed * DRAG).exp() as f32);
            if speed[0].hypot(speed[1]) < STILL {
                (by, Glide::Rest)
            } else {
                (
                    by,
                    Glide::Coast {
                        speed,
                        at: now,
                        camera,
                    },
                )
            }
        }
    };
    let before = Before::of(s);
    pan(s, by);
    s.ext.settings.glide = match next {
        Glide::Rest | Glide::Travel { .. } => Glide::Rest,
        Glide::Ease { left, at, .. } => Glide::Ease {
            left,
            at,
            camera: s.view.camera,
        },
        Glide::Coast { speed, at, .. } => Glide::Coast {
            speed,
            at,
            camera: s.view.camera,
        },
    };
    if !matches!(s.ext.settings.glide, Glide::Rest) {
        tx.wake_at(now);
    }
    if by == [0.; 2] {
        return false;
    }
    redraw(s, before, tx)
}

/// Redraws what follows the camera. True when that is the whole window.
fn redraw(s: &Ink, before: Before, tx: &mut Tx) -> bool {
    match before.region(s, tx) {
        Some(canvas) => {
            tx.invalidate_region(canvas);
            false
        }
        None => true,
    }
}
