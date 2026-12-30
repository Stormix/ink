//! Keys keep their order while they are dragged, and an edit with automatic keys looks the same
//! once it is stored.

#[path = "../../../crates/ink-desktop/src/motion/keys.rs"]
#[allow(dead_code)]
mod keys;
#[path = "../../../crates/ink-desktop/src/motion/moment.rs"]
#[allow(dead_code)]
mod moment;

use ink_model::{Animated, Animation, Kind, Node, Patch, Playback, Rect};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn property(path: &str) -> Animated {
    Animated::new(path).unwrap()
}

fn animation(value: Value) -> Animation {
    let animation: Animation = serde_json::from_value(value).unwrap();
    animation.check().unwrap();
    animation
}

fn fields(value: Value) -> Patch {
    value.as_object().unwrap().clone()
}

/// Two tracks whose keys are spread by the numbers given.
fn spread(places: [u8; 6]) -> Animation {
    let track = |property: &str, places: &[u8]| {
        let mut places: Vec<f32> = places.iter().map(|at| f32::from(*at) / 255.).collect();
        places.sort_by(f32::total_cmp);
        let keys: Vec<_> = places
            .iter()
            .map(|at| json!({"at": at, "value": at}))
            .collect();
        json!({"property": property, "keys": keys})
    };
    animation(json!({
        "tracks": [track("x", &places[..3]), track("opacity", &places[3..])], "ms": 800,
    }))
}

fn chosen(mask: u8) -> Vec<keys::Pick> {
    let all = (0..3).map(|index| (property("x"), index));
    let all = all.chain((0..3).map(|index| (property("opacity"), index)));
    let picked = all.enumerate().filter(|(bit, _)| mask >> bit & 1 == 1);
    picked.map(|(_, pick)| pick).collect()
}

/// Dragged keys keep their distances, stay between their neighbours and never leave the round.
/// The other keys stay where they are.
#[tear_pbt::test]
fn dragging_keeps_order(places: [u8; 6], mask: u8, by: i8) {
    let before = spread(places);
    let picks = chosen(mask);
    let mut after = before.clone();
    keys::shift(&mut after, &picks, f32::from(by) / 100.);
    prop_assert_eq!(after.check(), Ok(()));
    let mut moved: Option<f32> = None;
    for (old, new) in before.tracks.iter().zip(&after.tracks) {
        for (index, (old_key, new_key)) in old.keys.iter().zip(&new.keys).enumerate() {
            let distance = new_key.at - old_key.at;
            if !picks.contains(&(old.property.clone(), index)) {
                prop_assert_eq!(distance, 0.);
                continue;
            }
            prop_assert!(distance.abs() <= f32::from(by).abs() / 100. + 1e-5);
            prop_assert!((distance - *moved.get_or_insert(distance)).abs() < 1e-5);
        }
    }
}

/// What is left after removing keys can be stored, and nothing else is lost.
#[tear_pbt::test]
fn removing_leaves_whole_tracks(places: [u8; 6], mask: u8) {
    let before = spread(places);
    let picks = chosen(mask);
    let left = |name: &str| 3 - picks.iter().filter(|(p, _)| p.as_str() == name).count();
    let after = keys::remove(before, &picks);
    for name in ["x", "opacity"] {
        let track = after
            .as_ref()
            .and_then(|after| after.track(&property(name)));
        let count = track.map_or(0, |track| track.keys.len());
        prop_assert_eq!(count, if left(name) > 1 { left(name) } else { 0 });
    }
    prop_assert!(after.is_none_or(|after| after.check().is_ok()));
}

/// A key shows on the ruler at the moment when the layer reaches it.
#[tear_pbt::test]
fn ruler_matches_playback(place: u8, delay: i16, way: u8, forever: bool) {
    let mut animation = spread([0, 128, 255, 0, 128, 255]);
    animation.delay_ms = f32::from(delay % 3_000);
    animation.direction =
        [Playback::Normal, Playback::Reverse, Playback::Alternate][way as usize % 3];
    if forever {
        animation.repeat = serde_json::from_value(json!("forever")).unwrap();
    }
    let at = (f32::from(place) + 0.5) / 256.;
    let ms = keys::when(&animation, at);
    prop_assert!((keys::at(&animation, ms) - at).abs() < 1e-3);
    // One that is over by the time the page opens has no whole round to show.
    if forever || animation.delay_ms >= 0. {
        prop_assert!(ms >= 0.);
        prop_assert!((animation.place(f64::from(ms)) - at).abs() < 1e-3);
    }
}

const PLACE: Rect = Rect {
    x: 40.,
    y: 24.,
    width: 120.,
    height: 80.,
};

/// A card that moves in one of several ways, or not at all.
fn card(way: u8) -> Node {
    let slide = |relative: bool, from: f32, to: f32| {
        json!({
            "tracks": [{"property": "x", "relative": relative, "keys": [
                {"at": 0, "value": from}, {"at": 0.5, "value": to}, {"at": 1, "value": from},
            ]}],
            "ms": 1000,
        })
    };
    let motion = match way % 4 {
        0 => json!({}),
        1 => json!({"slide": slide(false, 0., 200.)}),
        2 => json!({"slide": slide(true, 0., -60.)}),
        // Both change x, so a key has to allow for the other one.
        _ => json!({"drift": slide(true, 10., 50.), "slide": slide(false, 0., 200.)}),
    };
    let mut card = Node {
        id: "card".into(),
        name: "Card".into(),
        kind: Kind::Rectangle,
        x: PLACE.x,
        y: PLACE.y,
        width: PLACE.width,
        height: PLACE.height,
        radius: 8.,
        fill: serde_json::from_value(json!({"type": "solid", "color": "#336699"})).unwrap(),
        ..Node::default()
    };
    card.design.motion = serde_json::from_value(motion).unwrap();
    card
}

fn near(one: f32, other: f32) -> bool {
    (one - other).abs() < 0.02
}

/// An edit at the playhead shows as it was made, and the layer at rest doesn't change.
#[tear_pbt::test]
fn keyed_edits_show(
    way: u8,
    moment: u8,
    x: Option<i8>,
    turn: Option<i8>,
    fade: Option<u8>,
    wide: Option<u8>,
    red: bool,
) {
    let before = card(way);
    let ms = f64::from(moment) * 10.;
    let (posed, at) = moment::pose(&before, PLACE, ms);
    let mut patch = Patch::new();
    if let Some(x) = x {
        patch.insert("x".into(), json!(posed.x + f32::from(x)));
        patch.insert("y".into(), json!(posed.y));
    }
    if let Some(turn) = turn {
        patch.insert("rotation".into(), json!(posed.rotation + f32::from(turn)));
    }
    if let Some(fade) = fade {
        patch.insert("opacity".into(), json!(f32::from(fade) / 255.));
    }
    if let Some(wide) = wide {
        patch.insert("width".into(), json!(f32::from(wide) + 1.));
    }
    if red {
        patch.insert("fill".into(), json!({"type": "solid", "color": "#CC3300"}));
    }
    let wanted = posed.patched(&patch).unwrap();
    let split = moment::split((&before, PLACE), ms, &patch, true).unwrap();
    prop_assert!(split.rest.is_empty());
    for animation in split.motion.values() {
        prop_assert_eq!(animation.check(), Ok(()));
    }
    let stored = fields(json!({"design": {"motion": split.motion}}));
    let after = before.patched(&stored).unwrap();
    prop_assert_eq!(
        (after.x, after.width, after.rotation),
        (before.x, before.width, before.rotation)
    );
    prop_assert_eq!(&after.fill, &before.fill);
    let (shown, place) = moment::pose(&after, PLACE, ms);
    prop_assert!(near(shown.x, wanted.x) && near(shown.y, wanted.y));
    prop_assert!(near(place.x, at.x + wanted.x - posed.x));
    prop_assert!(near(shown.width, wanted.width) && near(shown.opacity, wanted.opacity));
    prop_assert!(near(
        (shown.rotation - wanted.rotation + 180.).rem_euclid(360.),
        180.
    ));
    let color = |node: &Node| node.animated_value(PLACE, &property("fill"));
    prop_assert_eq!(color(&shown), color(&wanted));
}

/// Edits that can't be keyed move the resting layer by as much as the one on screen.
#[tear_pbt::test]
fn other_edits_reach_the_resting_layer(way: u8, moment: u8, x: i8, y: i8) {
    let before = card(way);
    let ms = f64::from(moment) * 10.;
    let (posed, _) = moment::pose(&before, PLACE, ms);
    let patch = fields(json!({
        "x": posed.x + f32::from(x), "y": posed.y + f32::from(y), "name": "Moved",
    }));
    let whole = moment::split((&before, PLACE), ms, &patch, false).unwrap();
    prop_assert!(whole.motion.is_empty());
    let after = before.patched(&whole.rest).unwrap();
    prop_assert!(near(after.x, PLACE.x + f32::from(x)) && near(after.y, PLACE.y + f32::from(y)));
    prop_assert_eq!(after.name.as_str(), "Moved");
    // With keys, only the name is left for it.
    let split = moment::split((&before, PLACE), ms, &patch, true).unwrap();
    prop_assert_eq!(split.rest.keys().collect::<Vec<_>>(), vec!["name"]);
}

fn model(yaw: f32, distance: Option<f32>) -> Node {
    serde_json::from_value(json!({
        "id": "model", "name": "Model", "kind": "rectangle", "width": 100., "height": 80.,
        "appearance": { "fills": [{ "source": { "type": "model", "model": {
            "asset": "a",
            "camera": { "yaw": yaw, "distance": distance },
            "poses": [{ "clip": "Other" }, { "clip": "Lift.001", "at": 0.1 }],
        } } }] },
        "design": { "motion": { "play": { "ms": 1000., "tracks": [{
            "property": "appearance.fills.0.source.model.poses.Lift.001.at",
            "keys": [{ "at": 0., "value": 0. }, { "at": 1., "value": 1. }],
        }] } } },
    }))
    .unwrap()
}

/// What an edit to the model does while the clip is halfway and new keys are automatic.
fn edited(before: &Node, edit: impl Fn(&mut Value)) -> moment::Split {
    let (posed, _) = moment::pose(before, PLACE, 500.);
    let mut look = json!(posed.appearance);
    edit(&mut look["fills"][0]["source"]["model"]);
    let patch = fields(json!({ "appearance": { "fills": look["fills"] } }));
    moment::split((before, PLACE), 500., &patch, true).unwrap()
}

#[test]
fn a_held_clip_keeps_its_resting_moment() {
    // Without a distance at rest, one can't be keyed.
    let split = edited(&model(30., None), |model| {
        model["camera"]["distance"] = json!(5.);
    });
    let view = &split.rest["appearance"]["fills"][0]["source"]["model"];
    assert_eq!(view["camera"]["distance"], json!(5.));
    let at = view["poses"][1]["at"].as_f64().unwrap();
    assert!((at - 0.1).abs() < 1e-6, "{at}");
}

#[tear_pbt::test]
fn a_turn_past_the_back_takes_the_short_way(by: i8) {
    let split = edited(&model(170., None), |model| {
        let yaw = 170. + f32::from(by);
        model["camera"]["yaw"] = json!((yaw + 180.).rem_euclid(360.) - 180.);
    });
    prop_assert!(split.rest.is_empty());
    // Without a turn there is nothing to key.
    let yaw = property("appearance.fills.0.source.model.camera.yaw");
    let track = split.motion.get("play").and_then(|play| play.track(&yaw));
    prop_assert_eq!(track.is_some(), by != 0);
    let keys = track.into_iter().flat_map(|track| &track.keys);
    let numbers: Vec<_> = keys.filter_map(|key| key.value.number()).collect();
    if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
        prop_assert!((first - 170.).abs() < 1e-3);
        prop_assert!((last - 170. - f32::from(by)).abs() < 1e-2);
    }
}
