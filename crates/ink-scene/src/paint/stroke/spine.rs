//! The line a shaped stroke follows, measured along its length.

use ink_model::Wiggle;
use std::ops::{Add, Mul, Neg, Sub};
use tiny_skia::{Path, PathBuilder, PathSegment};

/// Cosine of the largest turn between two points on a curve, and of the smallest at a corner.
const CURVED: f64 = 0.966;
const CORNER: f64 = 0.9995;
/// Most points on all contours of one layer, not counting those its curves need.
const POINTS: f64 = 8000.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct V {
    pub x: f64,
    pub y: f64,
}

impl Add for V {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        v(self.x + o.x, self.y + o.y)
    }
}

impl Sub for V {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        v(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f64> for V {
    type Output = Self;
    fn mul(self, by: f64) -> Self {
        v(self.x * by, self.y * by)
    }
}

impl Neg for V {
    type Output = Self;
    fn neg(self) -> Self {
        v(-self.x, -self.y)
    }
}

pub(super) fn v(x: f64, y: f64) -> V {
    V { x, y }
}

impl V {
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub fn cross(self, o: Self) -> f64 {
        self.x * o.y - self.y * o.x
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn unit(self) -> Option<Self> {
        let length = self.length();
        (length > 1e-12 && length.is_finite()).then(|| self * (1. / length))
    }

    /// A quarter turn, to the side of a line that counts as positive.
    pub fn normal(self) -> Self {
        v(-self.y, self.x)
    }

    pub fn mix(self, to: Self, at: f64) -> Self {
        self + (to - self) * at
    }
}

pub(super) fn smooth(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A number from 0 to 1 that only depends on its arguments.
pub(super) fn chance(seed: u32, stream: u64, index: i64) -> f64 {
    let mut z = (u64::from(seed) << 32)
        ^ stream.wrapping_mul(0xD6E8_FEB8_6659_FD93)
        ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

/// Moves smoothly between a `chance` at every whole `x`.
pub(super) fn drift(seed: u32, stream: u64, x: f64) -> f64 {
    let whole = x.floor();
    let [a, b] = [0, 1].map(|next| chance(seed, stream, whole as i64 + next));
    a + (b - a) * smooth(x - whole)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Spot {
    pub at: V,
    /// Distance from the start of the contour.
    pub s: f64,
    /// Unit directions of the line before and after this place.
    pub into: V,
    pub out: V,
}

impl Spot {
    pub fn is_corner(&self) -> bool {
        self.into.dot(self.out) < CORNER
    }

    /// The direction halfway through a corner.
    pub fn along(&self) -> V {
        (self.into + self.out).unit().unwrap_or(self.out)
    }
}

/// One contour. A closed one ends with the place it started from.
#[derive(Clone, Debug)]
pub(super) struct Spine {
    pub spots: Vec<Spot>,
    pub closed: bool,
}

pub(super) type Curve = [V; 4];

pub(super) fn bend([a, b, c, d]: Curve, t: f64) -> V {
    let u = 1. - t;
    a * (u * u * u) + b * (3. * u * u * t) + c * (3. * u * t * t) + d * (t * t * t)
}

/// The direction at one end of a curve, which may have a handle on its anchor.
fn heading([a, b, c, d]: Curve, end: bool) -> Option<V> {
    if end {
        (d - c).unit().or((d - b).unit()).or((d - a).unit())
    } else {
        (b - a).unit().or((c - a).unit()).or((d - a).unit())
    }
}

fn halves([a, b, c, d]: Curve) -> [Curve; 2] {
    let (ab, bc, cd) = (a.mix(b, 0.5), b.mix(c, 0.5), c.mix(d, 0.5));
    let (abc, bcd) = (ab.mix(bc, 0.5), bc.mix(cd, 0.5));
    let middle = abc.mix(bcd, 0.5);
    [[a, ab, abc, middle], [middle, bcd, cd, d]]
}

/// About as long as the curve.
fn reach([a, b, c, d]: Curve) -> f64 {
    ((d - a).length() + (b - a).length() + (c - b).length() + (d - c).length()) / 2.
}

pub(super) fn contours(path: &Path) -> Vec<(Vec<Curve>, bool)> {
    let mut out: Vec<(Vec<Curve>, bool)> = Vec::new();
    let (mut start, mut last) = (V::default(), V::default());
    let mut fresh = true;
    let p = |p: tiny_skia::Point| v(p.x.into(), p.y.into());
    for segment in path.segments() {
        let curve = match segment {
            PathSegment::MoveTo(to) => {
                (start, last, fresh) = (p(to), p(to), true);
                continue;
            }
            PathSegment::Close => {
                let line = [
                    last,
                    last.mix(start, 1. / 3.),
                    last.mix(start, 2. / 3.),
                    start,
                ];
                if let Some((curves, closed)) = out.last_mut().filter(|_| !fresh) {
                    curves.push(line);
                    *closed = true;
                }
                (last, fresh) = (start, true);
                continue;
            }
            PathSegment::LineTo(to) => {
                let to = p(to);
                [last, last.mix(to, 1. / 3.), last.mix(to, 2. / 3.), to]
            }
            PathSegment::QuadTo(by, to) => {
                let (by, to) = (p(by), p(to));
                [last, last.mix(by, 2. / 3.), to.mix(by, 2. / 3.), to]
            }
            PathSegment::CubicTo(a, b, to) => [last, p(a), p(b), p(to)],
        };
        if fresh {
            out.push((Vec::new(), false));
            fresh = false;
        }
        if let Some((curves, _)) = out.last_mut() {
            curves.push(curve);
        }
        last = curve[3];
    }
    out
}

impl Spine {
    /// Every contour that has a length, with places at most `step` apart where there is room.
    pub fn trace(path: &Path, step: f64) -> Vec<Self> {
        let contours = contours(path);
        let total: f64 = contours
            .iter()
            .flat_map(|own| &own.0)
            .copied()
            .map(reach)
            .sum();
        let step = step.max(total / POINTS);
        contours
            .into_iter()
            .filter_map(|(curves, closed)| Self::of(&curves, closed, step, total * 1e-9))
            .collect()
    }

    fn of(curves: &[Curve], closed: bool, step: f64, tiny: f64) -> Option<Self> {
        let mut spots: Vec<Spot> = Vec::new();
        for curve in curves {
            // The way back to the start of a contour that already ended there.
            if reach(*curve) <= tiny {
                continue;
            }
            // A curve can turn back on itself between ends that point the same way.
            for part in halves(*curve).into_iter().flat_map(halves) {
                divide(part, step, 0, &mut spots);
            }
        }
        if spots.len() < 2 {
            return None;
        }
        let end = spots.len() - 1;
        if closed {
            let (into, out) = (spots[end].into, spots[0].out);
            for index in [0, end] {
                (spots[index].into, spots[index].out) = (into, out);
            }
        }
        for spot in spots.iter_mut().filter(|spot| !spot.is_corner()) {
            let along = spot.along();
            (spot.into, spot.out) = (along, along);
        }
        Some(Self { spots, closed })
    }

    /// Adds places until they are at most `step` apart.
    pub fn refine(&mut self, step: f64) {
        let mut spots = Vec::with_capacity(self.spots.len());
        for pair in self.spots.windows(2) {
            spots.push(pair[0]);
            let run = pair[1].s - pair[0].s;
            let parts = (run / step).ceil().max(1.);
            let places = (1..parts as u32).map(|part| pair[0].s + run * f64::from(part) / parts);
            spots.extend(places.map(|s| self.at(s)));
        }
        spots.extend(self.spots.last().copied());
        self.spots = spots;
    }

    pub fn length(&self) -> f64 {
        self.spots.last().map_or(0., |spot| spot.s)
    }

    /// The place at a distance from the start, on a curve through the places around it.
    pub fn at(&self, s: f64) -> Spot {
        let next = self.spots.partition_point(|spot| spot.s <= s);
        if next == 0 {
            return self.spots[0];
        }
        let Some(b) = self.spots.get(next) else {
            return self.spots[self.spots.len() - 1];
        };
        let a = &self.spots[next - 1];
        let span = b.s - a.s;
        let t = (s - a.s) / span;
        if t <= 0. {
            return *a;
        }
        let third = (b.at - a.at).length() / 3.;
        let curve = [a.at, a.at + a.out * third, b.at - b.into * third, b.at];
        let along = a.out.mix(b.into, t).unit().unwrap_or(a.out);
        Spot {
            at: bend(curve, t),
            s,
            into: along,
            out: along,
        }
    }

    /// The places from one distance to another, both included.
    pub fn piece(&self, from: f64, to: f64) -> Vec<Spot> {
        let mut first = self.at(from);
        first.into = first.out;
        let mut last = self.at(to);
        last.out = last.into;
        let slack = self.length() * 1e-9;
        let between = self.spots.iter();
        let between = between.filter(|spot| spot.s > from + slack && spot.s < to - slack);
        let mut out = vec![first];
        out.extend(between.copied());
        out.push(last);
        out
    }

    /// Moves the line from side to side. `calm` is how much of each end stays on the path.
    pub fn wiggle(&mut self, wiggle: &Wiggle, stream: u64, calm: [f64; 2]) {
        let total = self.length();
        let (size, length) = (f64::from(wiggle.size), f64::from(wiggle.length));
        let uneven = f64::from(wiggle.uneven);
        // Whole waves around a closed contour, so that its ends meet.
        let wave = if self.closed {
            total / (total / length).round().max(1.)
        } else {
            length
        };
        let noise = |s: f64| drift(wiggle.seed, stream, s * 2. / length) * 2. - 1.;
        let hand = |s: f64| self.closed_mix(s, length, noise);
        let moved: Vec<V> = self
            .spots
            .iter()
            .map(|spot| {
                let even = (std::f64::consts::TAU * spot.s / wave).sin();
                let mut by = size * (even * (1. - uneven) + hand(spot.s) * uneven);
                for (calm, left) in calm.into_iter().zip([spot.s, total - spot.s]) {
                    if calm > 0. {
                        by *= smooth(left / calm - 0.5);
                    }
                }
                spot.at + spot.along().normal() * by
            })
            .collect();
        self.follow(&moved);
    }

    /// `noise` along the contour, which comes back to where it began when the contour does.
    pub fn closed_mix(&self, s: f64, blend: f64, noise: impl Fn(f64) -> f64) -> f64 {
        let total = self.length();
        let blend = blend.min(total);
        let past = s - (total - blend);
        if !self.closed || past <= 0. {
            return noise(s);
        }
        let share = smooth(past / blend);
        noise(s) * (1. - share) + noise(s - total) * share
    }

    /// Runs the line through new places, with corners where it had them.
    fn follow(&mut self, places: &[V]) {
        let end = places.len() - 1;
        let chord = |from: usize| (places[from + 1] - places[from]).unit();
        let mut s = 0.;
        let corners: Vec<bool> = self.spots.iter().map(Spot::is_corner).collect();
        for (index, at) in places.iter().enumerate() {
            let old = self.spots[index];
            if index > 0 {
                s += (*at - places[index - 1]).length();
            }
            let before = match index {
                0 if self.closed => chord(end - 1),
                0 => None,
                _ => chord(index - 1),
            };
            let after = match index {
                _ if index < end => chord(index),
                _ if self.closed => chord(0),
                _ => None,
            };
            let into = before.or(after).unwrap_or(old.into);
            let out = after.or(before).unwrap_or(old.out);
            let along = (into + out).unit().filter(|_| !corners[index]);
            self.spots[index] = Spot {
                at: *at,
                s,
                into: along.unwrap_or(into),
                out: along.unwrap_or(out),
            };
        }
    }

    /// The line itself as a path.
    pub fn draw(&self, out: &mut PathBuilder) {
        let first = self.spots[0].at;
        out.move_to(first.x as f32, first.y as f32);
        for pair in self.spots.windows(2) {
            let third = (pair[1].at - pair[0].at).length() / 3.;
            let (a, b) = (
                pair[0].at + pair[0].out * third,
                pair[1].at - pair[1].into * third,
            );
            let to = pair[1].at;
            out.cubic_to(
                a.x as f32,
                a.y as f32,
                b.x as f32,
                b.y as f32,
                to.x as f32,
                to.y as f32,
            );
        }
        if self.closed {
            out.close();
        }
    }
}

fn divide(curve: Curve, step: f64, depth: u8, spots: &mut Vec<Spot>) {
    let (Some(out), Some(into)) = (heading(curve, false), heading(curve, true)) else {
        return;
    };
    let chord = (curve[3] - curve[0]).length();
    if depth < 14 && (reach(curve) > step || out.dot(into) < CURVED) {
        for half in halves(curve) {
            divide(half, step, depth + 1, spots);
        }
        return;
    }
    let s = match spots.last_mut() {
        Some(last) => {
            last.out = out;
            last.s
        }
        None => {
            spots.push(Spot {
                at: curve[0],
                s: 0.,
                into: out,
                out,
            });
            0.
        }
    };
    // The length of an arc with this chord and turn.
    let turn = (1. - out.dot(into)).max(0.);
    spots.push(Spot {
        at: curve[3],
        s: s + chord * (1. + turn / 12.),
        into,
        out: into,
    });
}
