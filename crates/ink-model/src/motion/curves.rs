//! Contours as curves with lengths, for shapes that turn into others and layers that follow a path.

use super::*;

pub(super) type P = [f64; 2];

/// Straight pieces that stand for a curve when it is measured.
const PIECES: usize = 24;

pub(super) fn mix(from: P, to: P, at: f64) -> P {
    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * at)
}

pub(super) fn away(from: P, to: P) -> f64 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

pub(super) fn wide(point: Point) -> P {
    [point.x.into(), point.y.into()]
}

fn narrow(point: P) -> Point {
    Point {
        x: point[0] as f32,
        y: point[1] as f32,
    }
}

/// From one anchor to the next. A line has its handles a third of the way in, where a curve that
/// draws the same line at an even pace has them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Curve {
    pub at: [P; 4],
    pub is_line: bool,
}

impl Curve {
    pub fn line(from: P, to: P) -> Self {
        Self {
            at: [from, mix(from, to, 1. / 3.), mix(from, to, 2. / 3.), to],
            is_line: true,
        }
    }

    pub fn place(&self, t: f64) -> P {
        let [a, b, c, d] = self.at;
        let u = 1. - t;
        let parts = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
        [0, 1].map(|axis| {
            a[axis] * parts[0] + b[axis] * parts[1] + c[axis] * parts[2] + d[axis] * parts[3]
        })
    }

    pub fn split(&self, t: f64) -> [Self; 2] {
        let [a, b, c, d] = self.at;
        let (ab, bc, cd) = (mix(a, b, t), mix(b, c, t), mix(c, d, t));
        let (abc, bcd) = (mix(ab, bc, t), mix(bc, cd, t));
        let middle = mix(abc, bcd, t);
        let part = |at| Self {
            at,
            is_line: self.is_line,
        };
        [part([a, ab, abc, middle]), part([middle, bcd, cd, d])]
    }

    fn reversed(&self) -> Self {
        let [a, b, c, d] = self.at;
        Self {
            at: [d, c, b, a],
            is_line: self.is_line,
        }
    }

    pub fn length(&self) -> f64 {
        if self.is_line {
            return away(self.at[0], self.at[3]);
        }
        self.steps().map(|(length, _)| length).sum()
    }

    /// The straight pieces with the place each ends at.
    fn steps(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        let mut last = self.at[0];
        (1..=PIECES).map(move |step| {
            let t = step as f64 / PIECES as f64;
            let next = self.place(t);
            let length = away(last, next);
            last = next;
            (length, t)
        })
    }

    /// The parameter after a distance from the start.
    pub fn after(&self, distance: f64) -> f64 {
        if self.is_line {
            return (distance / self.length().max(1e-12)).clamp(0., 1.);
        }
        let mut left = distance;
        for (length, t) in self.steps() {
            if left <= length {
                let part = if length > 0. { left / length } else { 0. };
                return (t - (1. - part.max(0.)) / PIECES as f64).clamp(0., 1.);
            }
            left -= length;
        }
        1.
    }

    /// The direction at a parameter, also where a handle sits on its anchor.
    pub fn heading(&self, t: f64) -> P {
        let mut step = 1e-4;
        while step < 1. {
            let (from, to) = (
                self.place((t - step).max(0.)),
                self.place((t + step).min(1.)),
            );
            let length = away(from, to);
            if length > 1e-9 {
                return [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
            }
            step *= 10.;
        }
        [1., 0.]
    }
}

/// One contour. The curve that closes it is in the list.
#[derive(Clone, Debug)]
pub(super) struct Chain {
    pub curves: Vec<Curve>,
    pub closed: bool,
}

impl Chain {
    pub fn of(contour: &Contour) -> Self {
        let anchors = &contour.anchors;
        let back = contour.closed.then(|| anchors.first()).flatten();
        let ends = anchors.iter().skip(1).chain(back);
        let curves = anchors.iter().zip(ends).map(|(from, to)| {
            let (start, end) = (wide(from.position), wide(to.position));
            if from.outgoing.is_none() && to.incoming.is_none() {
                return Curve::line(start, end);
            }
            Curve {
                at: [
                    start,
                    from.outgoing.map_or(start, wide),
                    to.incoming.map_or(end, wide),
                    end,
                ],
                is_line: false,
            }
        });
        Self {
            curves: curves.collect(),
            closed: contour.closed,
        }
    }

    pub fn contour(&self) -> Contour {
        let anchor = |position| Anchor {
            position,
            ..Anchor::default()
        };
        let mut anchors = Vec::with_capacity(self.curves.len() + 1);
        if let Some(first) = self.curves.first() {
            anchors.push(anchor(narrow(first.at[0])));
        }
        for (index, curve) in self.curves.iter().enumerate() {
            let [_, a, b, end] = curve.at.map(narrow);
            if !curve.is_line {
                anchors[index].outgoing = Some(a);
            }
            let incoming = (!curve.is_line).then_some(b);
            if self.closed && index + 1 == self.curves.len() {
                anchors[0].incoming = incoming;
            } else {
                anchors.push(Anchor {
                    incoming,
                    ..anchor(end)
                });
            }
        }
        Contour {
            anchors,
            closed: self.closed,
        }
    }

    pub fn length(&self) -> f64 {
        self.curves.iter().map(Curve::length).sum()
    }

    /// Where each curve ends, as a share of the length. Curves without any share it evenly.
    pub fn shares(&self) -> Vec<f64> {
        let total = self.length();
        let count = self.curves.len() as f64;
        let mut sum = 0.;
        let ends = self.curves.iter().enumerate().map(|(index, curve)| {
            sum += curve.length();
            if total > 1e-9 {
                sum / total
            } else {
                (index + 1) as f64 / count
            }
        });
        ends.collect()
    }

    /// The curve at a share of the length, and the parameter in it.
    pub fn at(&self, shares: &[f64], share: f64) -> (usize, f64) {
        let last = self.curves.len() - 1;
        let index = shares.partition_point(|end| *end < share).min(last);
        let start = index.checked_sub(1).map_or(0., |before| shares[before]);
        let part = (share - start) / (shares[index] - start).max(1e-12);
        let curve = &self.curves[index];
        (index, curve.after(part.clamp(0., 1.) * curve.length()))
    }

    pub fn reversed(&self) -> Self {
        Self {
            curves: self.curves.iter().rev().map(Curve::reversed).collect(),
            closed: self.closed,
        }
    }

    /// Twice the area inside, which is negative for a contour that runs the other way.
    pub fn area(&self) -> f64 {
        let corners = self.curves.iter().flat_map(|curve| {
            let count = if curve.is_line { 1 } else { 8 };
            (0..count).map(move |step| curve.place(f64::from(step) / f64::from(count)))
        });
        let corners: Vec<P> = corners.collect();
        let next = corners.iter().cycle().skip(1);
        let pairs = corners.iter().zip(next);
        pairs.map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum()
    }

    /// The middle of the box around the anchors.
    pub fn middle(&self) -> P {
        let mut low = [f64::INFINITY; 2];
        let mut high = [f64::NEG_INFINITY; 2];
        for end in self
            .curves
            .iter()
            .flat_map(|curve| [curve.at[0], curve.at[3]])
        {
            for axis in [0, 1] {
                low[axis] = low[axis].min(end[axis]);
                high[axis] = high[axis].max(end[axis]);
            }
        }
        mix(low, high, 0.5)
    }
}
