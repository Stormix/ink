//! Named animations of a layer: `design.motion`. They change what is drawn and nothing else.

use super::*;

/// Animations of a layer by name.
pub type Animations = BTreeMap<String, Open<Animation>>;

/// The longest that one round of an animation can take, in milliseconds.
pub const LONGEST_ANIMATION: f32 = 600_000.;
/// The most keys in one track.
pub const MOST_KEYS: usize = 200;
/// The furthest a key can move a layer, in either direction.
const FURTHEST: f32 = 1_000_000.;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub tracks: Vec<Track>,
    /// How long one round takes, in milliseconds.
    pub ms: f32,
    /// How long it waits first. A negative one starts partway through.
    #[serde(default, skip_serializing_if = "is_default")]
    pub delay_ms: f32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub repeat: Repeat,
    #[serde(default, skip_serializing_if = "is_default")]
    pub direction: Playback,
    #[serde(default, skip_serializing_if = "is_default")]
    pub play: Play,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Repeat {
    Times(u32),
    Endless(Endless),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Endless {
    Forever,
}

impl Default for Repeat {
    fn default() -> Self {
        Self::Times(1)
    }
}

/// Which way each round runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    #[default]
    Normal,
    Reverse,
    /// Every second round runs backwards.
    Alternate,
}

/// What starts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Play {
    #[default]
    Load,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub property: Animated,
    /// In the order of `at`.
    pub keys: Vec<Keyframe>,
    /// Adds to the layer's own value instead of replacing it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub relative: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Animated {
    X,
    Y,
    Rotation,
    /// A factor around the middle of the layer.
    Scale,
    Opacity,
}

impl Animated {
    pub const ALL: [Self; 5] = [Self::X, Self::Y, Self::Rotation, Self::Scale, Self::Opacity];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    /// The part of a round that has passed, from 0 to 1.
    pub at: f32,
    pub value: f32,
    /// How the value moves on to the next key. Steady when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub easing: Option<Ease>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ease {
    Named(Easing),
    Curve(Curve),
    Spring(Springy),
}

/// The two handles of a curve from 0, 0 to 1, 1, as in CSS.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curve {
    pub bezier: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Springy {
    pub spring: Spring,
}

/// A spring that pulls a weight of 1. It arrives by the next key even if it would swing longer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spring {
    pub stiffness: f32,
    pub damping: f32,
}

impl Easing {
    /// The progress to show when this part of the time has passed, both from 0 to 1.
    pub fn ease(self, at: f32) -> f32 {
        match self {
            Self::Linear => at,
            Self::EaseIn => at.powi(3),
            Self::EaseOut => 1. - (1. - at).powi(3),
            Self::EaseInOut if at < 0.5 => 4. * at.powi(3),
            Self::EaseInOut => 1. - (2. - 2. * at).powi(3) / 2.,
        }
    }
}

impl Ease {
    /// `Easing::ease`, for a stretch that takes this many milliseconds.
    fn ease(self, at: f32, ms: f32) -> f32 {
        if at <= 0. || at >= 1. {
            return at.clamp(0., 1.);
        }
        match self {
            Self::Named(easing) => easing.ease(at),
            Self::Curve(Curve { bezier }) => bend(bezier, at),
            Self::Spring(Springy { spring }) => {
                let seconds = ms / 1000.;
                // What is left at the end is spread over the way, so it doesn't jump there.
                let rest = 1. - spring.reach(seconds);
                spring.reach(at * seconds) + rest * at
            }
        }
    }
}

fn bend([x1, y1, x2, y2]: [f32; 4], x: f32) -> f32 {
    let along = |a: f32, b: f32, t: f32| {
        let rest = 1. - t;
        3. * rest * rest * t * a + 3. * rest * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..24 {
        let middle = (low + high) / 2.;
        if along(x1, x2, middle) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(y1, y2, (low + high) / 2.)
}

impl Spring {
    /// How far it got after some seconds, where 1 is where it rests.
    fn reach(self, seconds: f32) -> f32 {
        let (time, pull) = (f64::from(seconds), f64::from(self.stiffness).sqrt());
        let drag = f64::from(self.damping) / 2.;
        let swing = pull * pull - drag * drag;
        let left = if swing > 1e-6 {
            let turn = swing.sqrt();
            let angle = turn * time;
            (-drag * time).exp() * (angle.cos() + drag / turn * angle.sin())
        } else if swing < -1e-6 {
            let apart = (-swing).sqrt();
            let (slow, fast) = (apart - drag, -apart - drag);
            (slow * (fast * time).exp() - fast * (slow * time).exp()) / (slow - fast)
        } else {
            (-drag * time).exp() * (1. + drag * time)
        };
        (1. - left) as f32
    }
}

impl Animation {
    /// The place in the round after some milliseconds, from 0 to 1. A round that begins again is
    /// back at 0, so the last key and the first never show in turn.
    fn place(&self, ms: f64) -> f32 {
        let rounds = ((ms - f64::from(self.delay_ms)) / f64::from(self.ms)).max(0.);
        let (round, part) = match self.repeat {
            Repeat::Times(times) if rounds >= f64::from(times) => {
                (f64::from(times.saturating_sub(1)), 1.)
            }
            _ => (rounds.floor(), rounds.fract()),
        };
        let backwards = match self.direction {
            Playback::Normal => false,
            Playback::Reverse => true,
            Playback::Alternate => round % 2. == 1.,
        };
        (if backwards { 1. - part } else { part }) as f32
    }

    /// When it stops moving, in milliseconds. `None` when it never does.
    fn end(&self) -> Option<f64> {
        match self.repeat {
            Repeat::Times(times) => {
                Some(f64::from(self.delay_ms) + f64::from(self.ms) * f64::from(times))
            }
            Repeat::Endless(_) => None,
        }
    }
}

impl Track {
    /// The value at a place in a round that takes `ms`.
    fn value(&self, place: f32, ms: f32) -> Option<f32> {
        let next = self.keys.partition_point(|key| key.at <= place);
        let after = self.keys.get(next);
        let Some(before) = next.checked_sub(1).and_then(|index| self.keys.get(index)) else {
            return after.map(|key| key.value);
        };
        let Some(after) = after else {
            return Some(before.value);
        };
        let length = after.at - before.at;
        let part = (place - before.at) / length;
        let ease = before.easing.unwrap_or(Ease::Named(Easing::Linear));
        let along = ease.ease(part, length * ms);
        Some(before.value + (after.value - before.value) * along)
    }
}

/// What the animations of a layer make of its values at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tween {
    /// By property, in the order of `Animated::ALL`: what replaces the value, and what is added.
    values: [(Option<f32>, f32); Animated::ALL.len()],
}

impl Tween {
    pub fn of(&self, property: Animated, own: f32) -> f32 {
        let (instead, more) = self.values[property as usize];
        instead.unwrap_or(own) + more
    }
}

impl NodeDesign {
    fn animations(&self) -> impl Iterator<Item = &Animation> {
        self.motion.values().filter_map(Open::known)
    }

    /// Where its animations are after some milliseconds. `None` when it has none.
    pub fn tween(&self, ms: f64) -> Option<Tween> {
        let mut tween = Tween::default();
        let mut moves = false;
        for animation in self.animations() {
            let place = animation.place(ms);
            for track in &animation.tracks {
                let Some(value) = track.value(place, animation.ms) else {
                    continue;
                };
                moves = true;
                let (instead, more) = &mut tween.values[track.property as usize];
                if track.relative {
                    *more += value;
                } else {
                    *instead = Some(value);
                }
            }
        }
        moves.then_some(tween)
    }

    /// Whether something still moves after some milliseconds.
    pub fn is_moving(&self, ms: f64) -> bool {
        self.animations()
            .any(|animation| animation.end().is_none_or(|end| ms < end))
    }
}

/// Reads one animation the way an author writes it. Files are read more leniently, so what this
/// version can't play would otherwise be saved without a word.
pub(super) fn check_animation(name: &str, value: &Value) -> Result<(), String> {
    let fail = |reason: String| Err(format!("The animation {name} is invalid: {reason}"));
    if let Some(play) = value.get("play").and_then(Value::as_str)
        && ["hover", "click", "visible"].contains(&play)
    {
        return fail(format!("play {play} is not supported yet. Use load"));
    }
    let tracks = value.get("tracks").and_then(Value::as_array);
    for track in tracks.into_iter().flatten() {
        if let Some(property) = track.get("property").and_then(Value::as_str)
            && ["fill", "path", "dash_offset"].contains(&property)
        {
            return fail(format!(
                "{property} can't be animated yet. Use x, y, rotation, scale or opacity"
            ));
        }
    }
    match serde_json::from_value::<Animation>(value.clone()) {
        Ok(animation) => animation.check().or_else(fail),
        Err(error) => fail(error.to_string()),
    }
}

impl Animation {
    fn check(&self) -> Result<(), String> {
        if !(1. ..=LONGEST_ANIMATION).contains(&self.ms) {
            return Err(format!("ms must be from 1 to {LONGEST_ANIMATION}"));
        }
        if !(-LONGEST_ANIMATION..=LONGEST_ANIMATION).contains(&self.delay_ms) {
            return Err(format!(
                "delay_ms must be from -{LONGEST_ANIMATION} to {LONGEST_ANIMATION}"
            ));
        }
        if self.repeat == Repeat::Times(0) {
            return Err("repeat must be at least 1, or \"forever\"".into());
        }
        if self.tracks.is_empty() {
            return Err("it needs a track".into());
        }
        for (index, track) in self.tracks.iter().enumerate() {
            let property = track.property;
            let mut before = self.tracks[..index].iter();
            if before.any(|other| other.property == property) {
                return Err(format!("it has two tracks for {property:?}").to_lowercase());
            }
            track
                .check()
                .map_err(|reason| format!("{} {reason}", format!("{property:?}").to_lowercase()))?;
        }
        Ok(())
    }
}

impl Track {
    fn check(&self) -> Result<(), String> {
        if !(2..=MOST_KEYS).contains(&self.keys.len()) {
            return Err(format!("needs 2 to {MOST_KEYS} keys"));
        }
        if self.relative && self.property == Animated::Scale {
            return Err("can't be relative, because it is a factor already".into());
        }
        let range = match self.property {
            Animated::Opacity if self.relative => -1. ..=1.,
            Animated::Opacity => 0. ..=1.,
            Animated::Scale => 0. ..=100.,
            _ => -FURTHEST..=FURTHEST,
        };
        let mut last = 0.;
        for key in &self.keys {
            if !(last..=1.).contains(&key.at) {
                return Err("needs keys in order, with at from 0 to 1".into());
            }
            last = key.at;
            if !range.contains(&key.value) {
                let (low, high) = (range.start(), range.end());
                return Err(format!("needs values from {low} to {high}"));
            }
            match key.easing {
                Some(Ease::Curve(Curve {
                    bezier: [x1, y1, x2, y2],
                })) => {
                    let inside = |x: f32| (0. ..=1.).contains(&x);
                    let near = |y: f32| (-10. ..=10.).contains(&y);
                    if !(inside(x1) && inside(x2) && near(y1) && near(y2)) {
                        return Err("needs a bezier with x from 0 to 1 and y from -10 to 10".into());
                    }
                }
                Some(Ease::Spring(Springy { spring })) => {
                    let fits = |value: f32| (1. ..=10_000.).contains(&value);
                    if !(fits(spring.stiffness) && fits(spring.damping)) {
                        return Err(
                            "needs a spring with stiffness and damping from 1 to 10000".into()
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
