use ink_model::{Batch, Command, Document, Fill, Kind, Node, check_command};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4]) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        ..Node::default()
    }
}

fn document(nodes: Vec<Node>, roots: &[&str]) -> Document {
    Document {
        id: "board".into(),
        roots: roots.iter().map(|id| (*id).to_owned()).collect(),
        nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
        ..Document::default()
    }
}

fn paint(color: &str) -> Option<Fill> {
    Some(serde_json::from_value(json!({"type": "solid", "color": color})).unwrap())
}

/// A clipping screen with a group that holds a turned shape. The group is what moves.
fn screen(motion: Value) -> Document {
    let mut screen = layer("screen", Kind::Frame, [0., 0., 120., 80.]);
    screen.clip = true;
    screen.fill = paint("#FFFFFF");
    screen.children = vec!["wave".into()];
    let mut wave = layer("wave", Kind::Frame, [24., 16., 48., 32.]);
    wave.fill = paint("#336699");
    wave.children = vec!["crest".into()];
    wave.design.motion = serde_json::from_value(motion).unwrap();
    let mut crest = layer("crest", Kind::Rectangle, [8., 8., 16., 8.]);
    crest.rotation = 30.;
    crest.fill = paint("#CC3300");
    document(vec![screen, wave, crest], &["screen"])
}

fn pixels(document: &Document, scene: &Scene) -> Vec<u8> {
    ink_scene::png(document, scene, Some("screen"), 1.).unwrap()
}

fn track(property: &str, relative: bool, to: f32) -> Value {
    let from = if property == "opacity" { 1. } else { 0. };
    json!({
        "property": property, "relative": relative,
        "keys": [{"at": 0, "value": from}, {"at": 1, "value": to}],
    })
}

/// A moved layer looks exactly as if it were laid out there, and only the picture changes.
#[tear_pbt::test]
fn moving_matches_layout(x: i8, y: i8, turn: i8, eighth: u8, relative: bool) {
    let eighth = f32::from(eighth % 8);
    let [x, y, turn] = [x, y, turn].map(|to| f32::from(to) * 8.);
    let moving = screen(json!({"drift": {
        "tracks": [
            track("x", relative, x), track("y", relative, y),
            track("rotation", relative, turn), track("opacity", false, 0.),
        ],
        "ms": 800, "repeat": "forever",
    }}));
    let mut placed = screen(json!({}));
    let wave = placed.nodes.get_mut("wave").unwrap();
    let [own_x, own_y] = if relative { [wave.x, wave.y] } else { [0.; 2] };
    let part = eighth / 8.;
    (wave.x, wave.y) = (own_x + x * part, own_y + y * part);
    wave.rotation = turn * part;
    wave.opacity = 1. - part;

    let rest = resolve(&moving);
    let before = pixels(&moving, &rest);
    let shown = rest.at(f64::from(eighth * 100.));
    let expected = resolve(&placed);
    prop_assert_eq!(pixels(&moving, &shown), pixels(&placed, &expected));
    for id in ["wave", "crest"] {
        let (shown, expected) = (shown.get(id).unwrap(), expected.get(id).unwrap());
        prop_assert_eq!(shown.bounds, expected.bounds);
        prop_assert_eq!(shown.reach, expected.reach);
    }
    prop_assert_eq!(pixels(&moving, &rest), before.clone());
    prop_assert_eq!(pixels(&placed, &resolve(&screen(json!({})))), before);
}

/// Every round looks the same, however long it has played and whatever it starts with.
#[tear_pbt::test]
fn rounds_repeat(ms: u16, rounds: u8, delay: i16, twelfth: u8, alternate: bool) {
    let ms = f64::from(ms % 5_000 + 12);
    let delay = -f64::from(delay.unsigned_abs());
    let document = screen(json!({"drift": {
        "tracks": [track("x", true, 90.), {
            "property": "scale",
            "keys": [
                {"at": 0, "value": 1, "easing": {"spring": {"stiffness": 200, "damping": 12}}},
                {"at": 0.5, "value": 2, "easing": {"bezier": [0.3, 0., 0.2, 1.]}},
                {"at": 1, "value": 1},
            ],
        }],
        "ms": ms, "delay_ms": delay, "repeat": "forever",
        "direction": if alternate { "alternate" } else { "normal" },
    }}));
    let rest = resolve(&document);
    let bounds = |time: f64| rest.at(time).get("wave").unwrap().bounds;
    let near = |one: f32, other: f32| (one - other).abs() < 0.05;
    let time = ms * f64::from(twelfth % 12) / 12. + ms / 24.;
    let period = if alternate { ms * 2. } else { ms };
    let (first, later) = (bounds(time), bounds(time + period * f64::from(rounds)));
    prop_assert!(near(first.x, later.x) && near(first.width, later.width));
    prop_assert!(rest.is_moving(time + period * f64::from(rounds)));
    // The end of a round is the start of the next.
    let (start, again) = (bounds(-delay), bounds(period - delay));
    prop_assert!(near(start.x, again.x) && near(start.width, again.width));
}

/// The first key shows before it starts and the last one once it is over.
#[tear_pbt::test]
fn ends_stay(times: u8, delay: u16, after: u16, reverse: bool) {
    let times = u32::from(times % 5) + 1;
    let document = screen(json!({"fade_in": {
        "tracks": [{"property": "opacity", "keys": [
            {"at": 0, "value": 0.25}, {"at": 1, "value": 0.75, "easing": "ease_in"},
        ]}],
        "ms": 300, "delay_ms": delay, "repeat": times,
        "direction": if reverse { "reverse" } else { "normal" },
    }}));
    let rest = resolve(&document);
    let opacity = |time: f64| rest.at(time).get("wave").unwrap().node.opacity;
    let [first, last] = if reverse { [0.75, 0.25] } else { [0.25, 0.75] };
    let end = f64::from(delay) + f64::from(times) * 300.;
    prop_assert_eq!(opacity(0.), first);
    prop_assert_eq!(opacity(f64::from(delay)), first);
    prop_assert_eq!(opacity(end + f64::from(after)), last);
    prop_assert!(rest.is_moving(end - 1.) && !rest.is_moving(end + f64::from(after)));
}

/// Instances move like their component, and can replace or remove one animation.
#[tear_pbt::test]
fn instances_choose(own: Option<bool>, eighth: u8) {
    let slide = |property: &str, to: f32| json!({"tracks": [track(property, true, to)], "ms": 800, "repeat": "forever"});
    let mut master = layer("master", Kind::Frame, [0., 0., 20., 20.]);
    master.component = true;
    master.design.motion =
        serde_json::from_value(json!({"across": slide("x", 80.), "down": slide("y", 40.)}))
            .unwrap();
    let mut copy = layer("copy", Kind::Instance, [200., 100., 20., 20.]);
    copy.master = Some("master".into());
    let before = document(vec![master, copy], &["master", "copy"]);
    let mut engine = ink_engine::Engine::new(before).unwrap();
    if let Some(removes) = own {
        let across = if removes {
            Value::Null
        } else {
            slide("x", -160.)
        };
        let patch = json!({"design": {"motion": {"across": across}}});
        let command = Command::Update {
            id: "copy".into(),
            patch: patch.as_object().unwrap().clone(),
        };
        prop_assert_eq!(check_command(engine.document(), &command), Ok(()));
        let batch = Batch {
            author: "a".into(),
            request_id: "own".into(),
            base_revision: engine.document().revision,
            label: "Own motion".into(),
            commands: vec![command],
        };
        engine.apply(batch).unwrap();
    }
    let part = f32::from(eighth % 8) / 8.;
    let rest = resolve(engine.document());
    let shown = rest.at(f64::from(part * 800.));
    let place = |id: &str| {
        let bounds = shown.get(id).unwrap().bounds;
        [bounds.x, bounds.y]
    };
    let across = match own {
        None => 80.,
        Some(true) => 0.,
        Some(false) => -160.,
    };
    prop_assert_eq!(place("master"), [80. * part, 40. * part]);
    prop_assert_eq!(place("copy"), [200. + across * part, 100. + 40. * part]);
}

/// What a newer Ink writes survives being opened and saved here, and nobody can write it here.
#[tear_pbt::test]
fn newer_motion_is_kept(place: u8, number: i32) {
    let good = json!({"tracks": [track("x", true, 8.)], "ms": 100});
    let mut later = good.clone();
    match place % 6 {
        0 => later["play"] = json!("hover"),
        1 => later["tracks"][0]["property"] = json!("perspective_origin"),
        2 => later["tracks"][0]["keys"][0]["value"] = json!({"contours": number}),
        3 => later["tracks"][0]["keys"][0]["easing"] = json!({"steps": number}),
        4 => later["later"] = json!(number),
        _ => later["repeat"] = json!("until_click"),
    }
    let before = screen(json!({"good": good, "later": later}));
    before.validate().unwrap();
    let after: Document = serde_json::from_str(&serde_json::to_string(&before).unwrap()).unwrap();
    prop_assert_eq!(&after, &before);
    let stored = serde_json::to_value(&after.nodes["wave"].design).unwrap();
    prop_assert_eq!(&stored["motion"]["later"], &later);
    // The one that is known plays without it.
    let moved = resolve(&after).at(100.);
    prop_assert_eq!(moved.get("wave").unwrap().bounds.x, 32.);
    let write = |to: &Document, entry: &Value| {
        let patch = json!({"design": {"motion": {"mine": entry}}});
        let patch = patch.as_object().unwrap().clone();
        check_command(
            to,
            &Command::Update {
                id: "wave".into(),
                patch,
            },
        )
    };
    let empty = screen(json!({}));
    prop_assert!(write(&empty, &later).is_err());
    prop_assert_eq!(write(&empty, &good), Ok(()));
    let mut wrong = good.clone();
    match place % 5 {
        0 => wrong["ms"] = json!(0),
        1 => wrong["repeat"] = json!(0),
        2 => wrong["tracks"][0]["keys"][1]["at"] = json!(-0.5),
        3 => wrong["tracks"] = json!([]),
        _ => wrong["tracks"][0]["property"] = json!("path"),
    }
    prop_assert!(write(&empty, &wrong).is_err());
}

/// Designs without motion stay readable in versions that don't know it.
#[tear_pbt::test]
fn plain_designs_do_not_mention_motion(kind: bool) {
    let kind = if kind { Kind::Frame } else { Kind::Text };
    let value = serde_json::to_value(layer("a", kind, [0., 0., 10., 10.])).unwrap();
    prop_assert!(value["design"].get("motion").is_none());
}
