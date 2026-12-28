//! Where keys show on the timeline, and edits to them. Free of Rune, so that Tear can check them.

use ink_model::{
    Animated, Animation, Animations, Curve, Ease, Easing, KeyValue, Keyframe, LONGEST_ANIMATION,
    Playback, Repeat, Track,
};

/// Moments this close, in milliseconds, are the same one.
const SAME: f32 = 0.5;
/// The least an animation made here takes.
const NEW_MS: f32 = 1_000.;

/// A key by its property and its place in the track.
pub type Pick = (Animated, usize);

/// When the round that shows on the timeline begins, in milliseconds. It is the first one that is
/// whole, since a negative delay cuts into the ones before it.
pub fn start(animation: &Animation) -> f32 {
    if animation.delay_ms >= 0. {
        return animation.delay_ms;
    }
    let step = match animation.direction {
        Playback::Alternate => animation.ms * 2.,
        _ => animation.ms,
    };
    let skipped = (-animation.delay_ms / step).ceil() * step;
    match animation.repeat {
        Repeat::Times(times) if skipped >= animation.ms * times as f32 => animation.delay_ms,
        _ => animation.delay_ms + skipped,
    }
}

/// When a key shows on the timeline, in milliseconds.
pub fn when(animation: &Animation, at: f32) -> f32 {
    let along = match animation.direction {
        Playback::Reverse => 1. - at,
        _ => at,
    };
    start(animation) + along * animation.ms
}

/// The place in the round that shows at a time on the timeline.
pub fn at(animation: &Animation, ms: f32) -> f32 {
    let along = ((ms - start(animation)) / animation.ms).clamp(0., 1.);
    match animation.direction {
        Playback::Reverse => 1. - along,
        _ => along,
    }
}

/// How far some milliseconds on the timeline take a key through the round.
pub fn at_distance(animation: &Animation, ms: f32) -> f32 {
    let part = ms / animation.ms;
    match animation.direction {
        Playback::Reverse => -part,
        _ => part,
    }
}

/// The key at a place in the round.
pub fn key_at(animation: &Animation, track: &Track, at: f32) -> Option<usize> {
    let near = |key: &Keyframe| (key.at - at).abs() * animation.ms <= SAME;
    track.keys.iter().position(near)
}

/// An animation without tracks that is still going after some milliseconds.
pub fn fresh(ms: f64) -> Animation {
    Animation {
        tracks: vec![],
        ms: (ms as f32).ceil().clamp(NEW_MS, LONGEST_ANIMATION),
        delay_ms: 0.,
        repeat: Repeat::default(),
        direction: Playback::default(),
        play: Default::default(),
        path: None,
    }
}

/// The animation of a layer that a new key for a property goes to. An absolute track that wins
/// comes first, then a relative one, then any animation.
pub fn target(motion: &Animations, property: &Animated) -> Option<String> {
    let having = |relative: bool| {
        let mut known = known(motion).filter(|(_, animation)| {
            let track = animation.track(property);
            track.is_some_and(|track| track.relative == relative)
        });
        known.next_back()
    };
    let found = having(false).or_else(|| having(true));
    let found = found.or_else(|| known(motion).next_back());
    found.map(|(name, _)| name.clone())
}

/// A name no animation of the layer has.
pub fn free_name(motion: &Animations) -> String {
    let numbered = (2..).map(|number| format!("motion_{number}"));
    let mut names = std::iter::once("motion".to_owned()).chain(numbered);
    names
        .find(|name| !motion.contains_key(name))
        .unwrap_or_default()
}

/// The animations of a layer that this version can edit, by name.
pub fn known(motion: &Animations) -> impl DoubleEndedIterator<Item = (&String, &Animation)> {
    let entries = motion.iter();
    entries.filter_map(|(name, animation)| Some((name, animation.known()?)))
}

/// A value that the property accepts.
pub fn within(track: &Track, value: KeyValue) -> KeyValue {
    match (track.property.limits(track.relative), value) {
        (Some([least, most]), KeyValue::Number(number)) => {
            KeyValue::Number(number.clamp(least, most))
        }
        (_, value) => value,
    }
}

/// Puts a key in a track without another at the same moment. Its index.
pub fn insert(animation: &mut Animation, index: usize, at: f32, value: KeyValue) -> usize {
    let near = key_at(animation, &animation.tracks[index], at);
    let track = &mut animation.tracks[index];
    let value = within(track, value);
    let at = near.map_or(at, |near| track.keys[near].at);
    track.set_key(at, value)
}

/// Moves keys by a part of the round. They keep their distances and stay between the keys around
/// them, so none changes places.
pub fn shift(animation: &mut Animation, picks: &[Pick], by: f32) {
    let (mut least, mut most) = (f32::MIN, f32::MAX);
    for track in &animation.tracks {
        let picked = |index: usize| is_picked(picks, track, index);
        for (index, key) in track.keys.iter().enumerate().filter(|(i, _)| picked(*i)) {
            let before = (0..index).rev().find(|other| !picked(*other));
            let after = (index + 1..track.keys.len()).find(|other| !picked(*other));
            least = least.max(before.map_or(0., |other| track.keys[other].at) - key.at);
            most = most.min(after.map_or(1., |other| track.keys[other].at) - key.at);
        }
    }
    let by = by.min(most).max(least);
    for track in &mut animation.tracks {
        for index in 0..track.keys.len() {
            if is_picked(picks, track, index) {
                let low = index.checked_sub(1).map_or(0., |last| track.keys[last].at);
                track.keys[index].at = (track.keys[index].at + by).clamp(low, 1.);
            }
        }
    }
}

fn is_picked(picks: &[Pick], track: &Track, index: usize) -> bool {
    let mut picks = picks.iter();
    picks.any(|(property, picked)| *picked == index && *property == track.property)
}

/// Takes keys away, with every track that is left with fewer than two. Nothing when no track is.
pub fn remove(mut animation: Animation, picks: &[Pick]) -> Option<Animation> {
    for track in &mut animation.tracks {
        let gone: Vec<bool> = (0..track.keys.len())
            .map(|index| is_picked(picks, track, index))
            .collect();
        let mut gone = gone.into_iter();
        track.keys.retain(|_| !gone.next().unwrap_or(false));
    }
    animation.tracks.retain(|track| track.keys.len() > 1);
    (!animation.tracks.is_empty()).then_some(animation)
}

pub fn set_easing(animation: &mut Animation, picks: &[Pick], easing: Option<Ease>) {
    for track in &mut animation.tracks {
        for index in 0..track.keys.len() {
            if is_picked(picks, track, index) {
                track.keys[index].easing = easing;
            }
        }
    }
}

/// The handles that draw an easing. A spring has none.
pub fn handles(easing: Option<Ease>) -> Option<[f32; 4]> {
    const THIRD: f32 = 1. / 3.;
    match easing {
        None | Some(Ease::Named(Easing::Linear)) => Some([THIRD, THIRD, 2. * THIRD, 2. * THIRD]),
        Some(Ease::Named(Easing::EaseIn)) => Some([THIRD, 0., 2. * THIRD, 0.]),
        Some(Ease::Named(Easing::EaseOut)) => Some([THIRD, 1., 2. * THIRD, 1.]),
        // The two halves of this one don't fit a single curve, so it is the nearest.
        Some(Ease::Named(Easing::EaseInOut)) => Some([0.65, 0., 0.35, 1.]),
        Some(Ease::Curve(Curve { bezier })) => Some(bezier),
        Some(Ease::Spring(_)) => None,
    }
}
