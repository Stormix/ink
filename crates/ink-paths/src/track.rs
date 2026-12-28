//! Measures the curve that text follows.

use std::borrow::Cow;

use ink_model::{Contour, Node, PathData, Point};
use kurbo::{ParamCurve, ParamCurveArclen, ParamCurveNearest, PathSeg, Vec2};

use crate::convert::{k, p, segment, segment_count};
use crate::geometry::{reverse, transform};
use crate::shape::view_map;

const ACCURACY: f64 = 1e-3;

/// The curve a text layer follows, in its own space at the given size after layout.
pub fn guide(node: &Node, width: f32, height: f32) -> Option<Cow<'_, PathData>> {
    node.text_path()?;
    Some(match node.view_box {
        None => Cow::Borrowed(&node.path),
        Some(view) => {
            let mut path = node.path.clone();
            transform(&mut path, view_map(view, width, height));
            Cow::Owned(path)
        }
    })
}

/// One contour, measured from its start.
pub struct Track {
    /// Each segment with its length.
    segments: Vec<(PathSeg, f64)>,
    length: f64,
    closed: bool,
}

/// A place on a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub point: Point,
    /// Unit vector in the direction of the track.
    pub along: Point,
}

impl Track {
    /// Measures the first contour that has a length, from its end if `flip` is set.
    pub fn new(path: &PathData, flip: bool) -> Option<Self> {
        path.contours.iter().find_map(|contour| {
            if !flip {
                return Self::of(contour);
            }
            let mut path = PathData {
                contours: vec![contour.clone()],
            };
            reverse(&mut path, 0).ok()?;
            let contour = &mut path.contours[0];
            if contour.closed && !contour.anchors.is_empty() {
                // It still starts where it did.
                contour.anchors.rotate_right(1);
            }
            Self::of(contour)
        })
    }

    fn of(contour: &Contour) -> Option<Self> {
        let segments: Vec<_> = (0..segment_count(contour))
            .map(|index| segment(contour, index))
            .map(|curve| (curve, curve.arclen(ACCURACY)))
            .filter(|(_, length)| *length > 0.)
            .collect();
        let length: f64 = segments.iter().map(|(_, length)| length).sum();
        (length > ACCURACY && length.is_finite()).then_some(Self {
            segments,
            length,
            closed: contour.closed,
        })
    }

    pub fn length(&self) -> f32 {
        self.length as f32
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// How far along the track its closest place to a point is.
    pub fn nearest(&self, point: Point) -> f32 {
        let point = k(point);
        let mut before = 0.;
        let mut best = (f64::INFINITY, 0.);
        for (curve, length) in &self.segments {
            let found = curve.nearest(point, ACCURACY);
            if found.distance_sq < best.0 {
                let part = curve.subsegment(0.0..found.t).arclen(ACCURACY);
                best = (found.distance_sq, before + part);
            }
            before += length;
        }
        best.1 as f32
    }

    /// The place at a distance from the start. A closed track goes round, and an open one has
    /// nothing past its ends.
    pub fn at(&self, distance: f32) -> Option<Spot> {
        let mut rest = f64::from(distance);
        if self.closed {
            rest = rest.rem_euclid(self.length);
        } else {
            // Callers add up lengths in single precision.
            let slack = ACCURACY + self.length * 1e-6;
            if rest < -slack || rest > self.length + slack {
                return None;
            }
        }
        let last = self.segments.len() - 1;
        let mut index = 0;
        while index < last && rest > self.segments[index].1 {
            rest -= self.segments[index].1;
            index += 1;
        }
        let (curve, length) = &self.segments[index];
        let t = match curve {
            PathSeg::Line(_) => rest / length,
            _ => curve.inv_arclen(rest.clamp(0., *length), ACCURACY),
        }
        .clamp(0., 1.);
        let along = direction(curve, t);
        Some(Spot {
            point: p(curve.eval(t)),
            along: Point {
                x: along.x as f32,
                y: along.y as f32,
            },
        })
    }
}

/// Measured between two places near `t`, because a curve has no derivative where a handle sits on
/// its anchor.
fn direction(curve: &PathSeg, t: f64) -> Vec2 {
    let mut step = 1e-4;
    while step < 1. {
        let along = curve.eval((t + step).min(1.)) - curve.eval((t - step).max(0.));
        if along.hypot() > 1e-9 {
            return along.normalize();
        }
        step *= 10.;
    }
    (curve.end() - curve.start()).normalize()
}
