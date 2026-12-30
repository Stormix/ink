//! Clips, which move the parts of a model as rigid pieces.

use crate::{Bounds, Model};
use glam::{Mat4, Quat, Vec3};
use std::{iter::Sum, ops::Mul};

/// A movement the file has a name for.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    /// How long it takes in milliseconds.
    pub ms: f32,
}

/// A clip held at a share of its length, from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub clip: String,
    pub at: f32,
}

/// An object in the file. The one it is in always comes before it.
#[derive(Debug)]
pub(crate) struct Joint {
    pub above: Option<usize>,
    pub rest: Mat4,
    /// The same as the file has it, since taking `rest` apart loses flips and shrinks to nothing.
    pub stand: Stand,
}

/// Stretches, then turns, then moves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stand {
    pub stretch: Vec3,
    pub turn: Quat,
    pub by: Vec3,
}

#[derive(Debug)]
pub(crate) struct Action {
    pub clip: Clip,
    /// In seconds.
    pub start: f32,
    pub end: f32,
    pub channels: Vec<Channel>,
}

/// How one part of one object's place changes.
#[derive(Debug)]
pub(crate) struct Channel {
    pub joint: usize,
    pub times: Vec<f32>,
    pub values: Values,
    pub ease: Ease,
}

#[derive(Debug)]
pub(crate) enum Values {
    Move(Vec<Vec3>),
    Turn(Vec<Quat>),
    Stretch(Vec<Vec3>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ease {
    Hold,
    Straight,
    /// Each key has the slope before it, its value and the slope after it.
    Smooth,
}

impl Channel {
    fn value<T: Copy + Mul<f32, Output = T> + Sum>(
        &self,
        values: &[T],
        at: f32,
        straight: impl Fn(T, T, f32) -> T,
    ) -> T {
        let after = self.times.partition_point(|time| *time <= at);
        let before = after.saturating_sub(1);
        let after = after.min(self.times.len() - 1);
        let seconds = self.times[after] - self.times[before];
        let share = match seconds > 0. {
            true => ((at - self.times[before]) / seconds).clamp(0., 1.),
            false => 0.,
        };
        match self.ease {
            Ease::Hold => values[before],
            Ease::Straight => straight(values[before], values[after], share),
            Ease::Smooth => {
                let (t, tt, ttt) = (share, share * share, share * share * share);
                let parts = [
                    (values[before * 3 + 1], 2. * ttt - 3. * tt + 1.),
                    (values[before * 3 + 2], (ttt - 2. * tt + t) * seconds),
                    (values[after * 3 + 1], 3. * tt - 2. * ttt),
                    (values[after * 3], (ttt - tt) * seconds),
                ];
                parts.into_iter().map(|(value, by)| value * by).sum()
            }
        }
    }
}

impl Model {
    pub fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.actions.iter().map(|action| &action.clip)
    }

    /// Where every part is while clips are held, and the box around them all. Clips the file
    /// doesn't have change nothing. Where two move the same thing, the later one does.
    pub(crate) fn posed(&self, poses: &[Pose]) -> (Vec<Mat4>, Bounds) {
        let rest = || self.parts.iter().map(|part| part.place).collect();
        let actions = poses.iter().filter_map(|pose| {
            let action = self.actions.iter().find(|own| own.clip.name == pose.clip)?;
            let share = pose.at.clamp(0., 1.);
            Some((action, action.start + (action.end - action.start) * share))
        });
        let mut moved: Vec<Option<Stand>> = vec![None; self.joints.len()];
        for (action, at) in actions {
            for channel in &action.channels {
                let rest = self.joints[channel.joint].stand;
                let stand = moved[channel.joint].get_or_insert(rest);
                match &channel.values {
                    Values::Move(values) => stand.by = channel.value(values, at, Vec3::lerp),
                    Values::Stretch(values) => {
                        stand.stretch = channel.value(values, at, Vec3::lerp);
                    }
                    Values::Turn(values) => {
                        let turn = channel.value(values, at, Quat::slerp);
                        stand.turn = match turn.length_squared() > 1e-12 {
                            true => turn.normalize(),
                            false => Quat::IDENTITY,
                        };
                    }
                }
            }
        }
        if moved.iter().all(Option::is_none) {
            return (rest(), self.bounds());
        }
        let mut places: Vec<Mat4> = Vec::with_capacity(self.joints.len());
        for (joint, moved) in self.joints.iter().zip(moved) {
            let own = moved.map_or(joint.rest, |Stand { stretch, turn, by }| {
                Mat4::from_scale_rotation_translation(stretch, turn, by)
            });
            let above = joint.above.map_or(Mat4::IDENTITY, |above| places[above]);
            places.push(above * own);
        }
        let places: Vec<_> = self.parts.iter().map(|part| places[part.joint]).collect();
        let parts = self.parts.iter().zip(&places);
        let corners = parts.flat_map(|(part, place)| {
            let corners = part.bounds.corners().into_iter();
            corners.map(|corner| place.transform_point3(corner))
        });
        let Some(bounds) = Bounds::around(corners)
            .filter(|bounds| bounds.is_solid() && places.iter().all(|place| place.is_finite()))
        else {
            return (rest(), self.bounds());
        };
        (places, bounds)
    }
}
