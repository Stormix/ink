//! Motion that follows someone's hand while they play: `design.prototype.reactions`, and layers
//! they can drag: `design.prototype.drag`.

use super::*;

/// What the player looks for under the pointer to find a layer that can be dragged. It is no
/// trigger, because dragging has its own setting.
pub const DRAG: &str = "drag";
/// After someone let go of a layer they dragged.
pub const DROP: &str = "drop";

pub const MOST_REACTIONS: usize = 20;
/// Places that one dragged layer can stop at.
pub const MOST_STOPS: usize = 50;
/// The furthest that a layer can move, in either direction.
const FURTHEST: f32 = 1_000_000.;
/// Seconds of its speed that a layer goes on for before it picks a stop.
const THROW: f32 = 0.2;

/// Reactions of a layer by name.
pub type Reactions = BTreeMap<String, Reaction>;

/// Moves a layer from one look to another as far as its cause has come. Nothing makes room for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reaction {
    pub by: Cause,
    pub moves: BTreeMap<Moving, Stretch>,
    /// How it catches up. Without one it is there at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spring: Option<Spring>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// While the pointer is over the layer.
    Hover,
    /// While the layer is held down.
    Press,
    /// Each click goes to the other end.
    Tap,
    /// While the layer is dragged.
    Drag,
    /// As far as the nearest frame around it is scrolled.
    Scroll(Scrolled),
    Value(Followed),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scrolled {
    #[serde(default, skip_serializing_if = "is_down")]
    pub axis: DragAxis,
    #[serde(default)]
    pub from: f32,
    pub to: f32,
}

fn is_down(axis: &DragAxis) -> bool {
    *axis == DragAxis::Y
}

/// A value as a number. A switch counts as 0 or 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Followed {
    pub value: String,
    #[serde(default)]
    pub from: f64,
    #[serde(default = "one")]
    pub to: f64,
}

fn one() -> f64 {
    1.
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moving {
    X,
    Y,
    Rotation,
    Scale,
    Opacity,
}

impl Moving {
    pub const ALL: [Self; 5] = [Self::X, Self::Y, Self::Rotation, Self::Scale, Self::Opacity];

    /// Where it leaves the layer as it is drawn.
    pub fn rest(self) -> f32 {
        match self {
            Self::X | Self::Y | Self::Rotation => 0.,
            Self::Scale | Self::Opacity => 1.,
        }
    }
}

/// From one end to the other, or from how the layer is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Stretch {
    To(f32),
    Between([f32; 2]),
}

impl Stretch {
    pub fn ends(self, moving: Moving) -> [f32; 2] {
        match self {
            Self::To(to) => [moving.rest(), to],
            Self::Between(ends) => ends,
        }
    }
}

/// What reactions make of a layer at one moment. Distances add up and factors multiply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReactionPose {
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Default for ReactionPose {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            rotation: 0.,
            scale: 1.,
            opacity: 1.,
        }
    }
}

/// How far something is between two ends, from 0 to 1.
fn along(at: f64, from: f64, to: f64) -> f32 {
    if from == to {
        return 0.;
    }
    ((at - from) / (to - from)).clamp(0., 1.) as f32
}

impl Scrolled {
    pub fn along(&self, offset: [f32; 2]) -> f32 {
        let at = match self.axis {
            DragAxis::X => offset[0],
            _ => offset[1],
        };
        along(at.into(), self.from.into(), self.to.into())
    }
}

impl Followed {
    pub fn along(&self, value: &Scalar) -> f32 {
        let at = match value {
            Scalar::Flag(on) => f64::from(u8::from(*on)),
            value => value.number().unwrap_or(self.from),
        };
        along(at, self.from, self.to)
    }
}

impl Reaction {
    /// Adds this reaction to a pose. A spring can carry `at` past 0 and 1.
    pub fn bring(&self, at: f32, pose: &mut ReactionPose) {
        for (moving, stretch) in &self.moves {
            let [from, to] = stretch.ends(*moving);
            let value = from + (to - from) * at;
            match moving {
                Moving::X => pose.x += value,
                Moving::Y => pose.y += value,
                Moving::Rotation => pose.rotation += value,
                Moving::Scale => pose.scale *= value.max(0.),
                Moving::Opacity => pose.opacity *= value.clamp(0., 1.),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DragAxis {
    X,
    #[default]
    Y,
    Both,
}

impl DragAxis {
    fn has(self) -> [bool; 2] {
        [self != Self::Y, self != Self::X]
    }

    /// The only direction, as a place in a pair.
    fn single(self) -> Option<usize> {
        match self {
            Self::X => Some(0),
            Self::Y => Some(1),
            Self::Both => None,
        }
    }
}

/// Lets someone move the layer while they play. Every place is a distance from where it is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dragging {
    pub axis: DragAxis,
    /// How far it goes, from the least to the most. Without them it goes anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<[f32; 2]>,
    /// Where it can come to rest. Without any it stays where it is let go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<DragStop>,
    /// How it goes to where it rests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spring: Option<Spring>,
    /// The value that says where the layer is, also when something else changes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sets: Option<Carried>,
}

/// A distance along the only direction, or one for each.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DragStop {
    Along(f32),
    At([f32; 2]),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Carried {
    pub value: String,
    /// What the value is at both limits. Without it, the value is the distance itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
}

/// Rounds to hundredths, so that a recorded distance leads to the very same place again.
fn round(at: f32) -> f32 {
    ((f64::from(at) * 100.).round() / 100.) as f32
}

impl Dragging {
    fn limits(&self) -> [Option<[f32; 2]>; 2] {
        [self.x, self.y]
    }

    /// The nearest place it can be at.
    pub fn within(&self, at: [f32; 2]) -> [f32; 2] {
        let (has, limits) = (self.axis.has(), self.limits());
        [0, 1].map(|axis| {
            let [low, high] = limits[axis].unwrap_or([-FURTHEST, FURTHEST]);
            if has[axis] {
                at[axis].max(low).min(high)
            } else {
                0.
            }
        })
    }

    fn stop(&self, stop: DragStop) -> [f32; 2] {
        match (stop, self.axis) {
            (DragStop::At(at), _) => at,
            (DragStop::Along(at), DragAxis::X) => [at, 0.],
            (DragStop::Along(at), _) => [0., at],
        }
    }

    /// Where it comes to rest when it is let go at some speed, in units per second.
    pub fn rest(&self, at: [f32; 2], speed: [f32; 2]) -> [f32; 2] {
        let thrown = [0, 1].map(|axis| at[axis] + speed[axis] * THROW);
        let aim = self.within(thrown);
        let far = |stop: &[f32; 2]| (stop[0] - aim[0]).hypot(stop[1] - aim[1]);
        let stops = self.stops.iter().map(|stop| self.stop(*stop));
        let nearest = stops.min_by(|one, other| far(one).total_cmp(&far(other)));
        nearest.unwrap_or_else(|| self.within(at).map(round))
    }

    /// The direction the value is about, with both limits and what the value is there.
    fn scale(&self) -> Option<(usize, Option<([f32; 2], [f64; 2])>)> {
        let axis = self.axis.single()?;
        let ends = self.sets.as_ref()?.at;
        Some((axis, self.limits()[axis].zip(ends)))
    }

    /// What the value is while the layer is somewhere.
    pub fn read(&self, at: [f32; 2]) -> Option<f64> {
        let (axis, ends) = self.scale()?;
        let at = f64::from(at[axis]);
        let value = match ends {
            Some(([low, high], [first, last])) if low < high => {
                let part = (at - f64::from(low)) / f64::from(high - low);
                first + (last - first) * part
            }
            _ => at,
        };
        Some((value * 1e4).round() / 1e4)
    }

    /// Where the layer is while the value is something.
    pub fn place(&self, value: &Scalar) -> Option<[f32; 2]> {
        let (axis, ends) = self.scale()?;
        let value = value.number()?;
        let at = match ends {
            Some(([low, high], [first, last])) if first != last => {
                f64::from(low) + f64::from(high - low) * (value - first) / (last - first)
            }
            _ => value,
        };
        let mut place = [0.; 2];
        place[axis] = at as f32;
        Some(self.within(place))
    }

    pub fn spring(&self) -> Spring {
        self.spring.unwrap_or(Spring {
            stiffness: 300.,
            damping: 30.,
        })
    }
}

impl Spring {
    /// Where a weight is after some seconds, and its speed. `gap` is how far it is from where it
    /// rests, and `speed` how fast it already goes.
    pub fn swing(self, gap: f32, speed: f32, seconds: f32) -> (f32, f32) {
        let (gap, speed, time) = (f64::from(gap), f64::from(speed), f64::from(seconds));
        let (pull, drag) = (f64::from(self.stiffness), f64::from(self.damping) / 2.);
        let turns = pull - drag * drag;
        let push = speed + drag * gap;
        let (at, speed) = if turns > 1e-6 {
            let turn = turns.sqrt();
            let (sin, cos) = (turn * time).sin_cos();
            let left = (-drag * time).exp();
            (
                left * (gap * cos + push / turn * sin),
                left * (speed * cos - (drag * speed + pull * gap) / turn * sin),
            )
        } else if turns < -1e-6 {
            let fast = -drag - (-turns).sqrt();
            let slow = pull / fast;
            let one = (speed - fast * gap) / (slow - fast);
            let other = gap - one;
            let (one, other) = (one * (slow * time).exp(), other * (fast * time).exp());
            (one + other, slow * one + fast * other)
        } else {
            let left = (-drag * time).exp();
            (
                left * (gap + push * time),
                left * (speed - drag * push * time),
            )
        };
        (at as f32, speed as f32)
    }
}

impl NodeDesign {
    /// Reactions this version can play.
    pub fn reactions(&self) -> Reactions {
        let all = self.prototype.get("reactions").and_then(Value::as_object);
        let known = all.into_iter().flatten().filter_map(|(name, reaction)| {
            let reaction = serde_json::from_value(reaction.clone()).ok()?;
            Some((name.clone(), reaction))
        });
        known.collect()
    }

    pub fn dragging(&self) -> Option<Dragging> {
        self.setting(DRAG)
    }
}

fn check_spring(spring: Option<Spring>) -> Result<(), String> {
    let fits = |value: f32| (1. ..=10_000.).contains(&value);
    match spring {
        Some(spring) if !(fits(spring.stiffness) && fits(spring.damping)) => {
            Err("a spring needs stiffness and damping from 1 to 10000".into())
        }
        _ => Ok(()),
    }
}

fn is_near(at: f32) -> bool {
    (-FURTHEST..=FURTHEST).contains(&at)
}

pub(super) fn check_reactions(value: &Value) -> Result<(), String> {
    let all = value.as_object().ok_or("it must be an object")?;
    if all.len() > MOST_REACTIONS {
        return Err(format!("a layer can have {MOST_REACTIONS} at most"));
    }
    for (name, value) in all {
        super::settings::check_name(name)?;
        let reaction = serde_json::from_value::<Reaction>(value.clone());
        let checked = reaction
            .map_err(|error| error.to_string())
            .and_then(|reaction| reaction.check());
        checked.map_err(|reason| format!("{name}: {reason}"))?;
    }
    Ok(())
}

impl Reaction {
    fn check(&self) -> Result<(), String> {
        match &self.by {
            Cause::Scroll(scroll) => {
                if scroll.axis == DragAxis::Both {
                    return Err("scroll needs axis x or y".into());
                }
                if !(is_near(scroll.from) && is_near(scroll.to)) || scroll.from == scroll.to {
                    return Err("scroll needs two different distances in from and to".into());
                }
            }
            Cause::Value(follow) => {
                super::settings::check_name(&follow.value)?;
                if follow.from == follow.to {
                    return Err("value needs two different numbers in from and to".into());
                }
            }
            Cause::Hover | Cause::Press | Cause::Tap | Cause::Drag => {}
        }
        if self.moves.is_empty() {
            return Err("it needs something in moves".into());
        }
        for (moving, stretch) in &self.moves {
            let range = match moving {
                Moving::Opacity => 0. ..=1.,
                Moving::Scale => 0. ..=100.,
                _ => -FURTHEST..=FURTHEST,
            };
            if !stretch.ends(*moving).iter().all(|end| range.contains(end)) {
                let name = format!("{moving:?}").to_lowercase();
                let (low, high) = (range.start(), range.end());
                return Err(format!("{name} needs values from {low} to {high}"));
            }
        }
        check_spring(self.spring)
    }
}

impl Dragging {
    pub(super) fn check(&self) -> Result<(), String> {
        let has = self.axis.has();
        for (axis, limits) in self.limits().into_iter().enumerate() {
            let Some([low, high]) = limits else {
                continue;
            };
            if !has[axis] {
                return Err("it only has limits for the axis it moves along".into());
            }
            if !(is_near(low) && is_near(high) && low <= 0. && high >= 0.) {
                return Err(
                    "limits go from 0 or less to 0 or more, because 0 is where the layer is drawn"
                        .into(),
                );
            }
        }
        if self.stops.len() > MOST_STOPS {
            return Err(format!("it can have {MOST_STOPS} stops at most"));
        }
        for stop in &self.stops {
            let fits = matches!(stop, DragStop::At(_)) == (self.axis == DragAxis::Both);
            if !fits {
                return Err(
                    "stops are numbers for one axis, and pairs such as [0, 120] for both".into(),
                );
            }
            let at = self.stop(*stop);
            if !at.into_iter().all(is_near) || self.within(at) != at {
                return Err("every stop has to be inside the limits".into());
            }
        }
        if let Some(sets) = &self.sets {
            super::settings::check_name(&sets.value)?;
            let Some(axis) = self.axis.single() else {
                return Err("a value can only follow one axis".into());
            };
            if let Some([first, last]) = sets.at {
                let limits = self.limits()[axis];
                if first == last || limits.is_none_or(|[low, high]| low == high) {
                    return Err(
                        "at needs two different numbers, and limits for the axis it moves along"
                            .into(),
                    );
                }
            }
        }
        check_spring(self.spring)
    }
}
