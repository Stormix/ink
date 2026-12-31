//! A read-only rehearsal of the selected layer's first screen change.

use std::cell::{Cell, RefCell};

use ink_model::{Motion, Transition};
use ink_scene::play::{Morph, Move, Shot, View};
use rune::{El, Live, Pixels, Tx, el};

use crate::{
    settings::{reduced_motion, t},
    state::Ink,
    theme::ink,
};

const WIDTH: f32 = 240.;
const HEIGHT: f32 = 168.;
const REST: f64 = 1.7;

#[derive(Default)]
pub(super) struct Preview {
    busy: Cell<bool>,
    clip: RefCell<Option<Clip>>,
}

struct Frame {
    pixels: Pixels,
    rect: [f32; 4],
}

impl Frame {
    fn picture(&self) -> El {
        let [x, y, w, h] = self.rect;
        el().absolute(x, y)
            .size(w, h)
            .pixel_snap(false)
            .pixels(&self.pixels)
    }
}

struct Clip {
    tab: u64,
    revision: u64,
    layer: String,
    step: Move,
    frames: Vec<Frame>,
    start: Option<f64>,
    hover: bool,
    position: Live<f32>,
    offsets: [Live<[f32; 2]>; 2],
    alpha: Live<f32>,
    index: usize,
}

fn draw(snapshot: ink_owner::Snapshot, step: &Move) -> Result<Vec<Frame>, String> {
    let doc = &snapshot.document;
    let view = |screen: &str| {
        View::new(
            doc,
            &snapshot.scene,
            Shot {
                screen: screen.into(),
                ..Shot::default()
            },
        )
    };
    let (a, b) = (view(&step.from)?, view(&step.to)?);
    let morph = (step.transition.kind == Motion::Morph).then(|| Morph::new(doc, &a, &b));
    let count = if morph.is_some() {
        (step.transition.ms / 40.).round().clamp(4., 24.) as usize
    } else {
        1
    };
    let size = |view: &View| [view.slide().width, view.slide().height];
    let [first, last] = [&a, &b].map(size);
    (0..=count)
        .map(|i| {
            let u = i as f32 / count as f32;
            let mix = |a: f32, b: f32| a + (b - a) * u;
            let (w, h) = (mix(first[0], last[0]), mix(first[1], last[1]));
            let [mw, mh] = Morph::size(&a, &b, u);
            let scale = ((WIDTH - 24.) / w)
                .min((HEIGHT - 24.) / h)
                .min(WIDTH * 2. / mw)
                .min(HEIGHT * 2. / mh);
            let picture = match &morph {
                Some(m) => m.frame(doc, &a, &b, u, scale)?,
                None => {
                    let screen = if i == 0 { &a } else { &b };
                    screen.picture(doc, scale)?
                }
            };
            let rect = [
                (WIDTH - w * scale) / 2.,
                (HEIGHT - h * scale) / 2.,
                mw * scale,
                mh * scale,
            ];
            Ok(Frame {
                pixels: Pixels::from_shared(picture.width, picture.height, picture.rgba),
                rect,
            })
        })
        .collect()
}

impl Clip {
    fn advance(&mut self, u: f32) -> bool {
        let (offsets, alpha) = self.step.pose(u);
        for (shift, [x, y]) in self.offsets.iter().zip(offsets) {
            shift.set([x * WIDTH * 0.9, y * HEIGHT]);
        }
        self.position.set(u);
        self.alpha.set(alpha);
        let frame = (u * self.frames.len().saturating_sub(1) as f32).round() as usize;
        let changed = self.index != frame && self.step.transition.kind == Motion::Morph;
        self.index = frame;
        changed
    }

    fn paint(&self, base: El) -> El {
        if self.frames.is_empty() {
            return base.child(crate::inspector::note("Preview unavailable"));
        }
        if self.step.transition.kind == Motion::Morph {
            return base.child(self.frames[self.index].picture());
        }
        let mut base = base.child(self.frames[0].picture().live_offset(&self.offsets[0]));
        if self.step.transition.kind == Motion::Slide {
            let [x, y, w, h] = self.frames[0].rect;
            base = base.child(
                el().absolute(x, y)
                    .size(w, h)
                    .fill(crate::theme::kit().c.black.alpha(0.6))
                    .live_opacity(&self.position),
            );
        }
        let next = self.frames[1].picture();
        if self.step.transition.kind == Motion::Ink {
            let wave = super::super::player::ink_wave(self.step.transition, &self.position);
            base.child(
                el().absolute(0., 0.)
                    .size(WIDTH, HEIGHT)
                    .fill(ink().canvas)
                    .child(next)
                    .shader(wave),
            )
        } else {
            base.child(next.live_offset(&self.offsets[1]).live_opacity(&self.alpha))
        }
    }
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let selection = s.single();
    let mut slot = s.ext.prototype.links.preview.clip.borrow_mut();
    let Some(clip) = slot.as_mut() else {
        return false;
    };
    if s.at_home
        || clip.tab != s.tab_id
        || Some(clip.layer.as_str()) != selection
        || ink().wet.is_none()
        || clip.revision != s.full().revision
    {
        *slot = None;
        return false;
    }
    let Some(start) = clip.start else {
        return false;
    };
    if reduced_motion() || clip.step.transition.kind == Motion::Instant || clip.frames.is_empty() {
        clip.start = None;
        return clip.advance(1.);
    }
    if now < start {
        tx.wake_at(start);
        return false;
    }
    let elapsed = ((now - start) * 1000.) as f32;
    let u = if clip.step.transition.kind == Motion::Ink {
        (elapsed / clip.step.transition.ms.max(1.)).min(1.)
    } else {
        clip.step.progress(elapsed)
    };
    if u >= 1. {
        clip.start = clip.hover.then_some(now + REST);
        if let Some(next) = clip.start {
            tx.wake_at(next);
        }
    } else {
        tx.wake_at(now);
    }
    clip.advance(u)
}

pub(crate) fn panel(
    s: &Ink,
    key: &str,
    from: &str,
    to: &str,
    transition: Transition,
) -> Option<El> {
    ink().wet?;
    let layer = s.single()?;
    let (tab, revision) = (s.tab_id, s.full().revision);
    let cache = &s.ext.prototype.links.preview;
    let stage = el()
        .key(key)
        .size(WIDTH, HEIGHT)
        .clip_soft(0.)
        .fill(ink().canvas)
        .label(t("Replay transition"))
        .on_hover_change(|s: &mut Ink, inside, tx| {
            if let Some(clip) = s.ext.prototype.links.preview.clip.get_mut() {
                clip.hover = inside;
                if inside && clip.start.is_none() {
                    clip.start = Some(tx.clock());
                    tx.wake_at(tx.clock());
                }
            }
        })
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if let Some(clip) = s.ext.prototype.links.preview.clip.get_mut() {
                clip.start = Some(tx.clock());
                tx.wake_at(tx.clock());
            }
        });
    if let Some(clip) = cache.clip.borrow().as_ref()
        && clip.tab == tab
        && clip.revision == revision
        && clip.layer == layer
        && clip.step.to == to
    {
        return Some(clip.paint(stage));
    }
    if !cache.busy.replace(true) {
        let layer = layer.to_owned();
        let step = Move {
            from: from.to_owned(),
            to: to.to_owned(),
            transition,
            reversed: false,
        };
        let snapshot = s.owner.snapshot();
        s.link.run(
            move || {
                let frames = draw(snapshot, &step).unwrap_or_default();
                (step, frames)
            },
            move |s, (step, frames), tx| {
                s.ext.prototype.links.preview.busy.set(false);
                if tab != s.tab_id
                    || revision != s.full().revision
                    || s.single() != Some(layer.as_str())
                {
                    return;
                }
                let mut clip = Clip {
                    tab,
                    revision,
                    layer,
                    step,
                    frames,
                    start: Some(tx.clock() + 0.6),
                    hover: false,
                    position: Live::new(0.),
                    offsets: [Live::new([0.; 2]), Live::new([0.; 2])],
                    alpha: Live::new(1.),
                    index: 0,
                };
                clip.advance(if reduced_motion() || transition.kind == Motion::Instant {
                    1.
                } else {
                    0.
                });
                s.ext.prototype.links.preview.clip.replace(Some(clip));
                tx.wake_at(tx.clock());
            },
        );
    }
    Some(stage)
}
