//! The selection in screen points, with directions in the layer's own axes.

use ink_model::Rect;

use crate::geometry::{Transform, View, center, point};

const OUTSET: f32 = 5.;
const ARM: f32 = 12.;
const ROTATE_REACH: f32 = 20.;
const CORNERS: [[f32; 2]; 4] = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Bracket([f32; 2]),
    Resize([f32; 2]),
    Rotate,
}

pub struct Handles {
    center: [f32; 2],
    half: [f32; 2],
    axes: Transform,
}

impl Handles {
    pub fn new(view: View, axes: Transform, area: Rect) -> Self {
        Self {
            center: view.to_screen(axes.apply(center(area))),
            half: [area.width, area.height].map(|size| size * view.camera.zoom / 2.),
            axes,
        }
    }

    // Leave space between the two caps, even on a flat path or a zoomed-out layer.
    fn arms(&self) -> [f32; 2] {
        self.half.map(|h| ARM.min(h + OUTSET - 2.))
    }

    pub fn brackets(&self) -> [[[f32; 2]; 3]; 4] {
        let [w, h] = self.half;
        let [horizontal, vertical] = self.arms();
        CORNERS.map(|[sx, sy]| {
            let at = |dx, dy| {
                let offset = self
                    .axes
                    .turn(point(sx * (w + OUTSET - dx), sy * (h + OUTSET - dy)));
                [self.center[0] + offset.x, self.center[1] + offset.y]
            };
            [at(horizontal, 0.), at(0., 0.), at(0., vertical)]
        })
    }

    pub fn hit(&self, at: [f32; 2]) -> Option<Grip> {
        let p = self
            .axes
            .inverse()
            .turn(point(at[0] - self.center[0], at[1] - self.center[1]));
        let [sx, sy] = [p.x.signum(), p.y.signum()];
        let [w, h] = self.half;
        let (x, y) = (p.x.abs() - w, p.y.abs() - h);
        let [horizontal, vertical] = self.arms();
        let on_arm = |along: f32, across: f32, length: f32| {
            (across - OUTSET).abs() <= 3. && along <= OUTSET + 3. && along >= OUTSET - length - 3.
        };
        if on_arm(x, y, horizontal) || on_arm(y, x, vertical) {
            return Some(Grip::Bracket([sx, sy]));
        }
        let distance = x.hypot(y);
        let outside = x > 0. || y > 0.;
        // Keep the middle of small layers free for moving them.
        if distance <= 7. && (outside || distance <= w.min(h) * 0.7) {
            return Some(Grip::Resize([sx, sy]));
        }
        let edge = |off: f32, along: f32, half: f32, depth: f32| {
            off >= -depth * 0.7
                && along <= half
                && (along.hypot(off) <= 7. || (half >= 12. && off.abs() <= 4.))
        };
        if edge(x, p.y.abs(), h, w) {
            return Some(Grip::Resize([sx, 0.]));
        }
        if edge(y, p.x.abs(), w, h) {
            return Some(Grip::Resize([0., sy]));
        }
        (outside && distance <= ROTATE_REACH).then_some(Grip::Rotate)
    }

    pub fn wet_hit(&self, at: [f32; 2]) -> Option<Grip> {
        let [w, h] = self.half;
        // Keep the middle of tiny layers available for dragging.
        if w < 14. || h < 14. {
            return self.hit(at);
        }
        let p = self
            .axes
            .inverse()
            .turn(point(at[0] - self.center[0], at[1] - self.center[1]));
        let [sx, sy] = [p.x.signum(), p.y.signum()];
        let [x, y] = [p.x.abs() - w, p.y.abs() - h];
        let corner = |v, sign| {
            if sign < 0. {
                (-10. ..=10.).contains(&v)
            } else {
                (-11. ..=9.).contains(&v)
            }
        };
        let edge = |v| (-3. ..=9.).contains(&v);
        if corner(x, sx) && corner(y, sy) {
            Some(Grip::Bracket([sx, sy]))
        } else if edge(x) && y <= -13. {
            Some(Grip::Resize([sx, 0.]))
        } else if edge(y) && x <= -13. {
            Some(Grip::Resize([0., sy]))
        } else if (-1. ..=25.).contains(&x) && (-1. ..=25.).contains(&y) {
            Some(Grip::Rotate)
        } else {
            None
        }
    }
}
