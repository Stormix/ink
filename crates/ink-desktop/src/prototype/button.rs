//! Try the actual layer in its authored pointer states without changing the state being edited.

pub(crate) mod insert;

use std::collections::BTreeMap;

use ink_model::{Edge, Moment, State};
use rune::{Cursor, Drag, El, Key, Phase, Pixels, Tx, el, row, text};

use super::inspect::states;
use crate::{
    settings::t,
    state::Ink,
    theme::{ink, kit},
    wet::Spring,
};

#[derive(PartialEq, Clone)]
struct Target {
    tab: u64,
    revision: u64,
    owner: String,
    scale: f32,
}

#[derive(Default)]
pub(super) struct Preview {
    pending: bool,
    target: Option<Target>,
    pictures: [Option<Pixels>; 3],
    hovered: bool,
    focused: bool,
    down: bool,
    release: Option<f64>,
    last: Option<f64>,
    fill: f32,
    edge: Option<Edge>,
    pointer_edge: Option<Edge>,
    hover_seconds: f32,
    press_seconds: f32,
    press: Option<Spring>,
    origin: [f32; 2],
}

impl Preview {
    fn advance(&mut self, now: f64, tx: &mut Tx) -> bool {
        let held = self.down || self.release.is_some();
        let wet = self.hovered || self.focused || held;
        let fill = if wet && self.pictures[1].is_some() {
            1.
        } else {
            0.
        };
        let pressing = held && self.pictures[2].is_some();
        if self.fill != fill && (self.fill == 0. || self.fill == 1.) {
            self.edge = if self.focused {
                None
            } else {
                self.pointer_edge
            };
        }
        let dt = if crate::settings::reduced_motion() {
            1.
        } else {
            self.last
                .map_or(1. / 120., |time| (now - time).clamp(0., 0.05) as f32)
        };
        let press = self
            .press
            .get_or_insert_with(|| Spring::new(0., [2000., 62.]));
        press.goal = if pressing { 1. } else { 0. };
        let moving = if self.press_seconds <= 0. {
            let changed = press.at != press.goal;
            press.at = press.goal;
            press.speed = 0.;
            changed
        } else {
            press.step((dt * 0.11 / self.press_seconds).min(0.25), 0.001)
        };
        if self.fill == fill && !moving {
            self.last = None;
            return false;
        }
        let step = dt / self.hover_seconds.max(0.001);
        self.fill += (fill - self.fill).clamp(-step, step);
        self.last = Some(now);
        tx.wake_at(now);
        true
    }

    fn picture(&self, scale: f32) -> Option<El> {
        let [rest, hover, pressed] = &self.pictures;
        let size = |pixels: &Pixels| {
            let (w, h) = pixels.size();
            [w as f32 / scale, h as f32 / scale]
        };
        let [w, h] = self
            .pictures
            .iter()
            .flatten()
            .map(size)
            .fold([0_f32; 2], |[w, h], [a, b]| [w.max(a), h.max(b)]);
        let place = |pixels: &Pixels, x, y| {
            let [a, b] = size(pixels);
            el().absolute((w - a) * 0.5 - x, (h - b) * 0.5 - y)
                .size(a, b)
                .pixels(pixels)
        };
        let mut frame = el()
            .size(w, h)
            .clip_soft(0.)
            .inert()
            .child(place(rest.as_ref()?, 0., 0.).key("try/rest"));
        if let Some(pixels) = hover.as_ref().filter(|_| self.fill > 0.) {
            let (x, y, width, height) = match self.edge.unwrap_or(Edge::Left) {
                Edge::Left => (0., 0., w * self.fill, h),
                Edge::Right => (w * (1. - self.fill), 0., w * self.fill, h),
                Edge::Top => (0., 0., w, h * self.fill),
                Edge::Bottom => (0., h * (1. - self.fill), w, h * self.fill),
            };
            frame = frame.child(
                el().key("try/hover")
                    .absolute(x, y)
                    .size(width, height)
                    .clip_soft(0.)
                    .fill(ink().canvas)
                    .child(place(pixels, x, y)),
            );
        }
        let press = self.press.as_ref().map_or(0., |spring| spring.at);
        if let Some(pixels) = pressed.as_ref().filter(|_| press > 0.) {
            let [cx, cy] = [
                (w * 0.5 + self.origin[0]).clamp(0., w),
                (h * 0.5 + self.origin[1]).clamp(0., h),
            ];
            let r = cx.max(w - cx).hypot(cy.max(h - cy)) * press;
            let (x, y) = (cx - r, cy - r);
            frame = frame.child(
                el().key("try/pressed")
                    .absolute(x, y)
                    .size(2. * r, 2. * r)
                    .clip_rounded(r)
                    .fill(ink().canvas)
                    .child(place(pixels, x, y)),
            );
        }
        Some(frame)
    }
}

fn name(states: &BTreeMap<String, State>, moment: Moment) -> Option<String> {
    states
        .iter()
        .find(|(_, state)| state.on == Some(moment))
        .map(|(name, _)| name.clone())
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let preview = &mut s.ext.prototype.button;
    let mut changed = false;
    if let Some(until) = preview.release {
        if now >= until {
            preview.release = None;
            changed = true;
        } else {
            tx.wake_at(until);
        }
    }
    if preview.pending || s.at_home || !s.inspector_open || ink().wet.is_none() {
        return changed;
    }
    let Some(owner) = s.single().and_then(|id| states::owner(s, id)) else {
        s.ext.prototype.button = Preview::default();
        return changed;
    };
    let target = Target {
        owner: owner.to_owned(),
        tab: s.tab_id,
        revision: s.revision(),
        scale: tx.scale(),
    };
    if s.ext.prototype.button.target.as_ref() == Some(&target) {
        return s.ext.prototype.button.advance(now, tx) || changed;
    }
    let page = s.committed();
    let Some(node) = page.node(owner) else {
        return changed;
    };
    let states = node.design.states();
    let names = [name(&states, Moment::Hover), name(&states, Moment::Press)];
    if names.iter().all(Option::is_none) {
        s.ext.prototype.button = Preview::default();
        return changed;
    }
    let [hover_seconds, press_seconds] = names.each_ref().map(|name| {
        name.as_ref()
            .and_then(|name| states.get(name)?.transition)
            .filter(|t| t.kind != ink_model::Motion::Instant)
            .map_or(0., |t| t.ms / 1000.)
    });
    let scene = super::posing::current(s)
        .is_none()
        .then(|| page.scene.clone());
    let document = page.document.clone();
    s.ext.prototype.button = Preview {
        pending: true,
        target: Some(target.clone()),
        hover_seconds,
        press_seconds,
        ..Default::default()
    };
    s.link.run(
        move || {
            let render = |scene: &ink_scene::Scene| {
                let image =
                    ink_scene::thumbnail(scene, &target.owner, [196., 50.], target.scale).ok()?;
                Some(Pixels::from_shared(image.width, image.height, image.rgba))
            };
            let [hover, press] = names.map(|name| {
                let scene = ink_scene::resolve_posed(&document, &target.owner, &name?);
                render(&scene)
            });
            let rest = match scene {
                Some(scene) => render(&scene),
                None => render(&ink_scene::resolve_for_editor(&document)),
            };
            ([rest, hover, press], target)
        },
        |s, (pictures, target), _| {
            let preview = &mut s.ext.prototype.button;
            if preview.target.as_ref() == Some(&target) {
                preview.pending = false;
                preview.pictures = pictures;
            }
        },
    );
    changed
}

pub(super) fn well(s: &Ink, owner: &str, states: &BTreeMap<String, State>) -> Option<El> {
    let theme = ink();
    theme.wet?;
    if !states.values().any(|state| state.on.is_some()) {
        return None;
    }
    let key = "prototype/try-button";
    let k = kit();
    let preview = &s.ext.prototype.button;
    let target = preview.target.as_ref().filter(|target| {
        target.owner == owner && target.tab == s.tab_id && target.revision == s.revision()
    });
    let image = match target.and_then(|target| preview.picture(target.scale)) {
        Some(image) => image,
        None if target.is_some() && !preview.pending => text(t("Preview unavailable"))
            .font(k.ty.small)
            .color(k.c.text_muted),
        None => el(),
    };
    Some(
        row()
            .key(key)
            .w_full()
            .h(86.)
            .center()
            .clip_soft(0.)
            .fill(theme.canvas)
            .role("button")
            .label(t("Try the button"))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .keyboard_focus_only()
            .focus_ring(1.5, -2., k.c.border_focus)
            .child(image)
            .on_pointer_move_local(|s: &mut Ink, p, tx| {
                let preview = &mut s.ext.prototype.button;
                let x = p.x / p.w.max(1.) - 0.5;
                let y = p.y / p.h.max(1.) - 0.5;
                preview.pointer_edge = Some(if x.abs() >= y.abs() {
                    if x > 0. { Edge::Right } else { Edge::Left }
                } else if y > 0. {
                    Edge::Bottom
                } else {
                    Edge::Top
                });
                if preview.fill == 0. {
                    preview.edge = preview.pointer_edge;
                } else {
                    tx.live_only();
                }
            })
            .on_hover_change(|s: &mut Ink, on, _| s.ext.prototype.button.hovered = on)
            .on_focus_change(|s: &mut Ink, on, _| s.ext.prototype.button.focused = on)
            .on_drag(|s: &mut Ink, drag: &mut Drag, tx: &mut Tx| {
                let preview = &mut s.ext.prototype.button;
                if drag.phase == Phase::Down {
                    preview.origin = [drag.x - drag.w * 0.5, drag.y - drag.h * 0.5];
                    preview.release = Some(tx.clock() + 0.11);
                    tx.wake_at(tx.clock());
                } else if drag.cancelled() {
                    preview.release = None;
                }
                preview.down = drag.phase != Phase::Up && !drag.cancelled();
            })
            .on_key(|s: &mut Ink, e, tx: &mut Tx| {
                if !matches!(&e.key, Key::Enter)
                    && !matches!(&e.key, Key::Text(text) if text == " ")
                {
                    return false;
                }
                let until = tx.clock() + 0.11;
                s.ext.prototype.button.origin = [0.; 2];
                s.ext.prototype.button.release = Some(until);
                tx.wake_at(tx.clock());
                true
            }),
    )
}
