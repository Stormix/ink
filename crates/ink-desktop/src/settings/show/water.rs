use super::{WATER, corners, frame, show};
use crate::{
    settings::{reduced_motion, t},
    state::Ink,
    theme::{ink, kit},
};
use rune::{Color, Cursor, Drag, El, Key, Phase, Shape, ShapeGradient, Tx, el};

const N: usize = 110;
const BOX: f32 = 54.;
const SURFACE: f32 = WATER * 0.48;

pub(super) struct Water {
    height: [f32; N],
    speed: [f32; N],
    center: [f32; 2],
    velocity: [f32; 2],
    tilt: f32,
    spin: f32,
    held: bool,
    pointer: Option<[f32; 2]>,
    moving: bool,
}

impl Default for Water {
    fn default() -> Self {
        Self {
            height: [0.; N],
            speed: [0.; N],
            center: [0.5, 30.],
            velocity: [0.; 2],
            tilt: 0.,
            spin: 0.,
            held: false,
            pointer: None,
            moving: true,
        }
    }
}

impl Water {
    fn at(&self, x: f32, width: f32) -> f32 {
        let i = (x / width).clamp(0., 1.) * (N - 1) as f32;
        SURFACE + self.height[i.round() as usize]
    }

    pub(super) fn hit(&mut self, x: f32, width: f32, force: f32, radius: f32) {
        if reduced_motion() {
            return;
        }
        for (i, v) in self.speed.iter_mut().enumerate() {
            let d = (i as f32 * width / (N - 1) as f32 - x) / radius;
            *v += force * (-d * d).exp();
        }
        self.moving = true;
    }

    pub(super) fn step(&mut self, width: f32, dt: f32) -> bool {
        if !self.moving || width < BOX {
            return false;
        }
        if reduced_motion() {
            self.rest();
            return true;
        }
        self.ripple(width, dt);
        let x = self.center[0] * width;
        let slope = (self.at(x + 20., width) - self.at(x - 20., width)).atan2(40.);
        let depth = self.center[1] + BOX * 0.18 - self.at(x, width);
        if !self.held {
            if depth > -6. {
                self.velocity[1] += (-depth * 70. - self.velocity[1] * 3.4) * dt;
                self.hit(x, width, (self.velocity[1] * dt * 8.).clamp(-40., 40.), 30.);
                self.velocity[0] += (slope * 150. - self.velocity[0] * 0.9) * dt;
            } else {
                self.velocity[1] += 1300. * dt;
            }
            self.center[1] += self.velocity[1] * dt;
            let next = x + self.velocity[0] * dt;
            let bounded = next.clamp(BOX / 2., width - BOX / 2.);
            if bounded != next {
                self.velocity[0] *= -0.5;
            }
            self.center[0] = bounded / width;
        }
        let angle = if self.held { 0. } else { slope * 0.95 };
        self.spin += ((angle - self.tilt) * 60. - self.spin * 4.) * dt;
        self.tilt += self.spin * dt;
        if (self.held || (depth.abs() < 0.1 && self.velocity.iter().all(|v| v.abs() < 0.5)))
            && self.spin.abs() < 0.01
            && self.tilt.abs() < 0.001
            && self.settled()
        {
            self.rest();
        }
        true
    }

    fn settled(&self) -> bool {
        self.height.iter().all(|h| h.abs() < 0.1) && self.speed.iter().all(|v| v.abs() < 1.)
    }

    pub(super) fn wave(&mut self, width: f32, dt: f32) -> bool {
        if !self.moving || width < BOX {
            return false;
        }
        if reduced_motion() || self.settled() {
            self.rest();
        } else {
            self.ripple(width, dt);
        }
        true
    }

    fn ripple(&mut self, width: f32, dt: f32) {
        // Wave speed is in points per second. A narrower panel needs shorter integration steps.
        let rate = 270. * N as f32 / width;
        let steps = (dt * rate * 2.).ceil().max(4.) as usize;
        let step = dt / steps as f32;
        let damping = (-1.1 * step).exp();
        for _ in 0..steps {
            for i in 0..N {
                let h = self.height[i];
                let bend =
                    self.height[i.saturating_sub(1)] + self.height[(i + 1).min(N - 1)] - 2. * h;
                self.speed[i] += (rate * rate * bend - 9. * h) * step;
                self.speed[i] *= damping;
            }
            for (h, v) in self.height.iter_mut().zip(self.speed) {
                *h = (*h + v * step).clamp(-60., 60.);
            }
        }
    }

    fn rest(&mut self) {
        self.height.fill(0.);
        self.speed.fill(0.);
        self.tilt = 0.;
        self.spin = 0.;
        self.velocity = [0.; 2];
        if !self.held {
            self.center[1] = SURFACE - BOX * 0.18;
        }
        self.moving = false;
    }
    pub(super) fn paint(&self, width: f32, height: f32, level: f32) -> El {
        let Some(wet) = ink().wet else { return el() };
        let surface: Vec<_> = self
            .height
            .iter()
            .enumerate()
            .map(|(i, h)| [i as f32 * width / (N - 1) as f32, (level + h).min(height)])
            .collect();
        let mut area = surface.clone();
        area.extend([[width, height], [0., height]]);
        let top = self.height.iter().copied().fold(0., f32::min) + level;
        let depth = height - top;
        let scale = 2. * width * depth / (width * width + depth * depth);
        let gradient = ShapeGradient::linear(
            [0., top],
            [scale * depth, top + scale * width],
            [(0., wet.deep), (0.62, wet.blue), (1., wet.edge)],
        );
        let sea = Shape::new()
            .fill_gradient(area, gradient)
            .stroke(surface, 2., wet.line);
        el().absolute(0., 0.).size(width, height).shape(sea).inert()
    }
}

pub(in crate::settings) fn view(s: &Ink, width: f32) -> El {
    let water = &s.ext.settings.show.water;
    let [x, y] = [
        water.center[0] * width - BOX / 2.,
        water.center[1] - BOX / 2.,
    ];
    let tokens = ink();
    let arrow = Shape::new().fill(
        [[14., 14.], [42., 25.], [30., 30.], [25., 42.]],
        Color::BLACK,
    );
    frame("show/water", width, WATER)
        .child(
            el().absolute(x, y)
                .size(BOX, BOX)
                .fill(tokens.paper)
                .rotate(water.tilt)
                .shape(arrow)
                .inert(),
        )
        .child(water.paint(width, WATER, SURFACE).opacity(0.88))
        .children(
            water
                .held
                .then(|| corners(x, y, BOX, BOX))
                .into_iter()
                .flatten(),
        )
        .cursor(Cursor::Grab)
        .label(t("Pull the box and let go"))
        .focusable(true)
        .focus_ring(1.5, 0., kit().c.border_focus)
        .description(t("Press Enter to drop the box."))
        .on_key(|s: &mut Ink, e, tx| {
            if e.key != Key::Enter {
                return false;
            }
            let water = &mut show(s).water;
            if !reduced_motion() {
                water.center[1] = 30.;
                water.velocity = [0.; 2];
                water.moving = true;
                tx.wake_at(tx.clock());
            }
            true
        })
        .on_pointer_move_local(move |s: &mut Ink, e, tx| {
            let water = &mut show(s).water;
            let last = water.pointer.replace([e.x, e.y]);
            if let Some([lx, ly]) = last
                && !water.held
                && !reduced_motion()
                && width >= BOX
                && (e.y - water.at(e.x, width)).abs() < 46.
            {
                let force = (e.y - ly) * 9. + (e.x - lx).abs() * 2.4;
                water.hit(e.x, width, force.clamp(-150., 150.), 16.);
                tx.wake_at(tx.clock());
            }
        })
        .on_drag(|s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            if d.w < BOX {
                return;
            }
            let water = &mut show(s).water;
            let x = d.w * water.center[0];
            let y = water.center[1];
            if d.phase == Phase::Down {
                water.held = (d.x - x).abs() < 44. && (d.y - y).abs() < 44.;
                if water.held {
                    d.data_xy = [x - d.x, y - d.y];
                    water.velocity = [0.; 2];
                } else {
                    water.hit(d.x, d.w, 240., 20.);
                }
            } else if water.held {
                if d.phase == Phase::Up {
                    water.held = false;
                } else {
                    let nx = (d.x + d.data_xy[0]).clamp(BOX / 2., d.w - BOX / 2.);
                    let ny = (d.y + d.data_xy[1]).clamp(10., WATER - 20.);
                    water.center = [nx / d.w, ny];
                    water.velocity = [
                        ((nx - x) * 22.).clamp(-1200., 1200.),
                        ((ny - y) * 30.).clamp(-900., 900.),
                    ];
                }
            }
            water.moving = true;
            tx.wake_at(tx.clock());
        })
}
