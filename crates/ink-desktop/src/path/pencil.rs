//! Freehand samples keep their age only while the ink is drying.

use ink_model::{MAX_WIDTH_POINTS, Point, WidthPoint};
use rune::{LineCap, Shape, Tx};

use super::Hold;
use crate::{edit, geometry::distance, overlay, settings, state::Ink, theme::ink};

const DRY: f64 = 1.1;
const PAUSE: f64 = 0.14;

struct Sample {
    at: Point,
    time: f64,
    width: f32,
    length: f32,
}

pub struct Pencil {
    samples: Vec<Sample>,
    zoom: f32,
    speed: f32,
    now: f64,
    wet: bool,
}

pub struct Drying {
    stroke: Pencil,
    revision: u64,
    page: String,
}

impl Pencil {
    pub fn new(at: Point, zoom: f32, now: f64) -> Self {
        Self {
            samples: vec![Sample {
                at,
                time: now,
                width: 2.,
                length: 0.,
            }],
            zoom,
            speed: 0.,
            now,
            wet: ink().wet.is_some(),
        }
    }

    fn last(&self) -> &Sample {
        self.samples.last().expect("a stroke starts with a point")
    }

    pub fn is_tap(&self, now: f64) -> bool {
        self.samples.len() == 1 || (self.samples.len() < 3 && now - self.samples[0].time < 0.15)
    }

    fn tip(&self, now: f64) -> f32 {
        let last = self.last();
        let paused = (now - last.time - PAUSE).max(0.) as f32;
        if settings::reduced_motion() {
            last.width
        } else {
            (last.width + paused * 17.).min(30.)
        }
    }

    pub fn push(&mut self, at: Point, now: f64, pressure: Option<f32>) {
        let step = distance(self.last().at, at) * self.zoom;
        if step == 0. || (self.wet && step < 2.4) {
            return;
        }
        let ms = ((now - self.last().time) * 1000.).max(2.) as f32;
        self.speed += 0.22 * (step / ms - self.speed);
        let factor = pressure.filter(|v| *v > 0.).map_or(1., |p| 2. * p);
        let target = (9.5 - 4.6 * self.speed).clamp(2., 9.5) * factor;
        let tip = self.tip(now);
        self.samples.last_mut().unwrap().width = tip;
        self.samples.push(Sample {
            at,
            time: now,
            width: tip + (target - tip) * 0.3,
            length: self.last().length + step,
        });
        self.now = now;
    }

    // Reserve room in the document profile for later edits with the width handles.
    fn profile(&self) -> Vec<WidthPoint> {
        let mut knots = vec![0, self.samples.len() - 1];
        while knots.len() < MAX_WIDTH_POINTS / 2 {
            let mut error = 0.25;
            let mut next = None;
            for (slot, pair) in knots.windows(2).enumerate() {
                let (a, b) = (&self.samples[pair[0]], &self.samples[pair[1]]);
                for i in pair[0] + 1..pair[1] {
                    let point = &self.samples[i];
                    let t = (point.length - a.length) / (b.length - a.length);
                    let difference = (point.width - (a.width + t * (b.width - a.width))).abs();
                    if difference > error {
                        error = difference;
                        next = Some((slot + 1, i));
                    }
                }
            }
            let Some((slot, i)) = next else { break };
            knots.insert(slot, i);
        }
        knots
            .into_iter()
            .map(|i| {
                let p = &self.samples[i];
                WidthPoint {
                    at: p.length / self.last().length,
                    width: p.width / 3.,
                }
            })
            .collect()
    }

    pub fn finish(mut self, s: &mut Ink, now: f64) {
        let points: Vec<_> = self.samples.iter().map(|p| p.at).collect();
        let Some(mut node) = ink_paths::freehand(&points, self.zoom).and_then(edit::path_node)
        else {
            return;
        };
        if self.wet
            && let Some(stroke) = &mut node.stroke
        {
            let tip = self.tip(now);
            self.samples.last_mut().unwrap().width = tip;
            if now - self.last().time < PAUSE {
                for (p, taper) in self.samples.iter_mut().rev().zip([0.18, 0.42, 0.66, 0.90]) {
                    p.width *= taper;
                }
            }
            stroke.width = 3. / self.zoom;
            node.appearance.stroke.width_profile = Some(self.profile());
        }
        if edit::create(s, node, vec![]).is_some() && self.wet && !settings::reduced_motion() {
            self.now = now;
            s.ext.shapes.drying = Some(Drying {
                stroke: self,
                revision: s.revision(),
                page: s.page_id.clone(),
            });
        }
    }

    fn draw(&self, s: &Ink, mut shape: Shape, held: bool) -> Shape {
        let Some(wet) = ink().wet.filter(|_| self.wet) else {
            if self.samples.len() < 2 {
                return shape;
            }
            let line = self
                .samples
                .iter()
                .map(|p| s.view.to_screen(p.at))
                .collect();
            return overlay::stroke(shape, line, 1.5, ink().selection);
        };
        let scale = s.view.camera.zoom / self.zoom;
        let still = settings::reduced_motion();
        for (i, pair) in self.samples.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let age = (self.now - b.time) / DRY;
            if !held && age >= 1. {
                continue;
            }
            let band = (age as f32 * 6.).floor().clamp(0., 5.);
            let color = if still || age >= 1. {
                wet.blue
            } else {
                wet.pale.mix(wet.blue, (band + 0.4) / 6.)
            };
            let width = if held && i + 2 == self.samples.len() {
                self.tip(self.now)
            } else {
                b.width
            };
            shape = shape.line(
                s.view.to_screen(a.at),
                s.view.to_screen(b.at),
                (width + a.width) * 0.5 * scale,
                LineCap::Round,
                color,
            );
        }
        if held {
            let [x, y] = s.view.to_screen(self.last().at);
            let width = self.tip(self.now) * scale;
            let r = width / 2.;
            shape = shape.rounded_rect([x - r, y - r, width, width], r, wet.pale);
        }
        shape
    }
}

pub(super) fn overlay(s: &Ink, mut shape: Shape) -> Shape {
    if let Some(dry) = &s.ext.shapes.drying
        && dry.revision == s.revision()
        && dry.page == s.page_id
        && !s.is_previewing()
        && !settings::reduced_motion()
    {
        shape = dry.stroke.draw(s, shape, false);
    }
    if let Hold::Pencil(stroke) = &s.ext.shapes.grip.hold {
        shape = stroke.draw(s, shape, true);
    }
    shape
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx, active: bool) -> bool {
    let mut changed = false;
    if let Hold::Pencil(stroke) = &mut s.ext.shapes.grip.hold
        && stroke.wet
        && active
        && stroke.tip(stroke.now) < 30.
    {
        stroke.now = now;
        tx.wake_at(now);
        changed = true;
    }
    if let Some(dry) = &s.ext.shapes.drying {
        if !active
            || now - dry.stroke.last().time >= DRY
            || dry.revision != s.revision()
            || dry.page != s.page_id
            || s.is_previewing()
        {
            s.ext.shapes.drying = None;
        } else if let Some(dry) = &mut s.ext.shapes.drying {
            dry.stroke.now = now;
            tx.wake_at(now + 1. / 30.);
        }
        changed = true;
    }
    changed
}
