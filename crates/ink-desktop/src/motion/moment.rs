//! Edits to a layer as it looks at one moment, turned into keys. Free of Rune, so that Tear can
//! check them.

use std::collections::{BTreeMap, BTreeSet};

use ink_model::{
    Animated, Animation, Animations, KeyValue, Keyframe, Node, Open, Outline, Patch, Rect,
    animatable,
};
use serde_json::{Value, json};

use super::keys;

/// Numbers this close are the same, since layout and transforms round.
const SAME: f32 = 1e-3;
/// Parts of a look that a layer can lack. Keys would show one that its resting look doesn't have.
const PARTS: [&str; 11] = [
    "adjust",
    "fade",
    "dissolve",
    "motion_blur",
    "noise",
    "rough_edge",
    "outer_glow",
    "inner_glow",
    "bevel",
    "soft_edge",
    "headroom",
];

/// What an edit comes to: fields for the resting layer, and animations by name.
#[derive(Debug, Default, PartialEq)]
pub struct Split {
    pub rest: Patch,
    pub motion: BTreeMap<String, Animation>,
}

/// A layer and its box after layout, `ms` after its animations began.
pub fn pose(node: &Node, local: Rect, ms: f64) -> (Node, Rect) {
    let (mut posed, mut at) = (node.clone(), local);
    posed.animate(&mut at, &|_| Some(ms));
    posed.x += at.x - local.x;
    posed.y += at.y - local.y;
    posed.width += at.width - local.width;
    posed.height += at.height - local.height;
    (posed, at)
}

/// One property of the layer: at rest, as it showed, and as the edit wants it.
struct Change {
    property: Animated,
    rest: KeyValue,
    was: KeyValue,
    now: KeyValue,
}

impl Change {
    fn moves(&self) -> bool {
        match (&self.was, &self.now) {
            (KeyValue::Number(was), KeyValue::Number(now)) => (was - now).abs() > SAME,
            (was, now) => was != now,
        }
    }

    /// The field of a patch that it belongs to.
    fn field(&self) -> &str {
        let path = self.property.as_str();
        path.split('.').next().unwrap_or(path)
    }

    fn is_turn(&self) -> bool {
        let path = self.property.as_str();
        path == "rotation" || path.ends_with(".yaw")
    }

    /// How much a number grows. A turn takes the short way.
    fn by(&self) -> Option<f32> {
        let by = self.now.number()? - self.was.number()?;
        Some(if self.is_turn() {
            (by + 180.).rem_euclid(360.) - 180.
        } else {
            by
        })
    }

    /// The same edit to the resting layer.
    fn at_rest(&self) -> Option<Value> {
        match (&self.rest, self.by()) {
            (KeyValue::Number(rest), Some(by)) => {
                let next = rest + by;
                // Layers only take one round, and keys as many as they like.
                let is_far = self.is_turn() && next.abs() > 360.;
                Some(json!(if is_far { next % 360. } else { next }))
            }
            // Keys write a path in another way than layers do.
            (KeyValue::Path(_), _) => None,
            (rest, _) => (!self.moves()).then(|| json!(rest)),
        }
    }
}

fn changes(rest: (&Node, Rect), was: (&Node, Rect), now: (&Node, Rect)) -> Vec<Change> {
    let listed = animatable(now.0).into_iter().map(|entry| entry.property);
    let moving = keys::known(&rest.0.design.motion)
        .flat_map(|(_, animation)| &animation.tracks)
        .map(|track| track.property.clone());
    let properties: BTreeSet<Animated> = listed.chain(moving).collect();
    let is_own = |property: &Animated| {
        let path = property.as_str();
        // These follow the radius or the width until each has its own.
        !(path.starts_with("shape.corners") && now.0.shape.corners.is_none()
            || path.starts_with("appearance.stroke.sides")
                && now.0.appearance.stroke.sides.is_none())
    };
    let look = serde_json::to_value(&rest.0.appearance).unwrap_or_default();
    let has_part = |property: &Animated| {
        let mut path = property.as_str().split('.');
        let part = path.nth(1).filter(|part| PARTS.contains(part));
        part.is_none_or(|part| look.get(part).is_some_and(|part| !part.is_null()))
    };
    let value =
        |(node, local): (&Node, Rect), property: &Animated| node.animated_value(local, property);
    let properties = properties.into_iter();
    properties
        .filter(|property| is_own(property) && has_part(property))
        .filter_map(|property| {
            Some(Change {
                rest: value(rest, &property)?,
                was: value(was, &property)?,
                now: value(now, &property)?,
                property,
            })
        })
        .collect()
}

/// Whether showing these values makes a field exactly what the edit wants.
fn explains(changes: &[&Change], field: &str, was: (&Node, Rect), now: &Node) -> bool {
    let (mut shown, mut local) = (was.0.clone(), was.1);
    let track = |change: &&Change| {
        let key = |at| Keyframe {
            at,
            value: change.now.clone(),
            easing: None,
        };
        ink_model::Track {
            property: change.property.clone(),
            keys: vec![key(0.), key(1.)],
            relative: false,
        }
    };
    let still = Animation {
        tracks: changes.iter().map(track).collect(),
        ..keys::fresh(0.)
    };
    shown.design.motion = Animations::from([("still".to_owned(), Open::Known(still))]);
    shown.animate(&mut local, &|_| Some(0.));
    let number = match field {
        "x" => Some((was.0.x + local.x - was.1.x, now.x)),
        "y" => Some((was.0.y + local.y - was.1.y, now.y)),
        "width" => Some((was.0.width + local.width - was.1.width, now.width)),
        "height" => Some((was.0.height + local.height - was.1.height, now.height)),
        _ => None,
    };
    if let Some((shown, now)) = number {
        return (shown - now).abs() <= SAME;
    }
    if field == "path" {
        return Outline::new(&shown.path) == Outline::new(&now.path);
    }
    let of = |node: &Node| serde_json::to_value(node).ok()?.get(field).cloned();
    of(&shown) == of(now)
}

/// Turns an edit to a layer as it shows after `ms` into keys at that moment. What can't be keyed
/// goes to the resting layer, and so does everything when `keyed` is false. `None` when the
/// layer doesn't take the edit.
pub fn split(rest: (&Node, Rect), ms: f64, patch: &Patch, keyed: bool) -> Option<Split> {
    let (posed, at) = pose(rest.0, rest.1, ms);
    let was = (&posed, at);
    let next = posed.patched(patch).ok()?;
    let to = Rect {
        x: at.x + next.x - posed.x,
        y: at.y + next.y - posed.y,
        width: at.width + next.width - posed.width,
        height: at.height + next.height - posed.height,
    };
    let changes = changes(rest, was, (&next, to));
    let of = |field: &str| -> Vec<&Change> {
        let own = changes.iter().filter(|change| change.field() == field);
        own.filter(|change| change.moves()).collect()
    };
    let explained = |field: &str| explains(&of(field), field, was, &next);
    // A side that can't be keyed takes the corner it moves along to the resting layer.
    let mut sides = ["width", "height"].into_iter();
    let resizes = sides.any(|side| patch.contains_key(side) && !explained(side));

    let mut split = Split::default();
    let mut motion = rest.0.design.motion.clone();
    for (field, value) in patch {
        let is_place = matches!(field.as_str(), "x" | "y" | "width" | "height");
        if field == "design" {
            split.rest.insert(field.clone(), value.clone());
        } else if keyed && !(is_place && resizes) && explained(field) {
            for change in of(field) {
                let (name, animation) = record(&motion, change, ms);
                motion.insert(name.clone(), Open::Known(animation.clone()));
                split.motion.insert(name, animation);
            }
        } else {
            let mut value = json!({ field.as_str(): value });
            for change in changes.iter().filter(|change| change.field() == field) {
                rebase(&mut value, change);
            }
            split
                .rest
                .insert(field.clone(), value[field.as_str()].take());
        }
    }
    Some(split)
}

/// Takes what the animations add out of a value that is about to be stored at rest.
fn rebase(patch: &mut Value, change: &Change) {
    let path = change.property.as_str();
    if let Some((model, clip)) = path.split_once(".poses.") {
        // Clips are in a list and go by their name.
        let poses = patch.pointer_mut(&format!("/{}/poses", model.replace('.', "/")));
        let mut poses = poses.and_then(Value::as_array_mut).into_iter().flatten();
        let clip = clip.strip_suffix(".at");
        if let Some(pose) = poses.find(|pose| pose["clip"].as_str() == clip)
            && let Some(value) = change.at_rest()
        {
            pose["at"] = value;
        }
        return;
    }
    let mut path = format!("/{}", path.replace('.', "/"));
    if path == "/fill" {
        path.push_str("/color");
    }
    if let Some(slot) = patch.pointer_mut(&path)
        && !slot.is_null()
        && let Some(value) = change.at_rest()
    {
        *slot = value;
    }
}

fn record(motion: &Animations, change: &Change, ms: f64) -> (String, Animation) {
    let name = keys::target(motion, &change.property);
    let known = name.as_ref().and_then(|name| motion[name].known().cloned());
    let name = name.unwrap_or_else(|| keys::free_name(motion));
    let mut animation = known.unwrap_or_else(|| keys::fresh(ms));
    let at = animation.place(ms);
    let mut tracks = animation.tracks.iter();
    let index = tracks.position(|track| track.property == change.property);
    let Some(index) = index else {
        let rest = change.rest.clone();
        // A route already takes the layer part of the way there, and a turn can pass the back.
        let now = match rest.number().zip(change.by()) {
            Some((rest, by)) => KeyValue::Number(rest + by),
            _ => change.now.clone(),
        };
        animation.record(&change.property, at, now, rest);
        return (name, animation);
    };
    // Other animations can add to the same property, so the key moves by as much as the layer.
    let shown = animation.tracks[index].value(at, animation.ms);
    let shown = shown.and_then(|value| value.number());
    let value = match shown.zip(change.by()) {
        Some((shown, by)) => KeyValue::Number(shown + by),
        None => change.now.clone(),
    };
    keys::insert(&mut animation, index, at, value);
    (name, animation)
}
