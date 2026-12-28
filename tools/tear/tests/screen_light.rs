//! One light turns the effects that follow it, on the screen, and leaves everything else alone.

use ink_engine::Engine;
use ink_model::{Batch, Command, Document, Fill, Kind, Light, Node, Rect, set_design};
use ink_scene::{
    film::{Cancel, FilmFormat, FilmLimits, FilmOptions, film},
    play::{Room, Session, View},
    raster, resolve,
};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SIDE: usize = 160;
/// The box covers pixels 40 to 119 both ways.
const FIRST: usize = 40;
const LAST: usize = 119;
const MIDDLE: usize = 80;
/// Where the light can come from: the top, right, bottom and left.
const SIDES: [f32; 4] = [270., 0., 90., 180.];

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: &str) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: Some(Fill::Solid {
            color: color.into(),
        }),
        ..Node::default()
    }
}

/// A screen with a box in its middle that has every effect with a direction.
fn board(follow: Value) -> Document {
    let side = SIDE as f32;
    let mut screen = layer("screen", Kind::Frame, [0., 0., side, side], "#FFFFFF");
    screen.children = vec!["box".into()];
    let mut own = layer("box", Kind::Rectangle, [40., 40., 80., 80.], "#808080");
    own.shadow = serde_json::from_value(
        json!({"x": 3, "y": 9, "blur": 6, "spread": 0, "color": "#00000080"}),
    )
    .unwrap();
    own.appearance = serde_json::from_value(json!({
        "effects": [
            {"kind": {"type": "inner_shadow", "x": 0, "y": 3, "blur": 2, "color": "#FFFFFF"}},
            {"kind": {"type": "inner_shadow", "x": 0, "y": -3, "blur": 2, "color": "#000000"}},
            {"kind": {"type": "glass", "depth": 10, "angle": 30}},
        ],
        "bevel": {"angle": 100, "depth": 6},
        "light": follow,
    }))
    .unwrap();
    Document {
        id: "board".into(),
        roots: vec!["screen".into()],
        nodes: [screen, own]
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn everything() -> Value {
    json!({"drop_shadow": true, "inner_shadow": true, "bevel": true, "glass": true})
}

fn change(document: &mut Document, edit: impl FnOnce(&mut Node)) {
    edit(document.nodes.get_mut("box").unwrap());
}

fn light(angle: i16, height: u8, strength: u8) -> Light {
    Light {
        angle: angle.into(),
        height: 10. + f32::from(height % 71),
        strength: f32::from(strength % 5) / 4.,
    }
}

fn draw(document: &Document) -> Vec<u8> {
    let view = Rect {
        x: 0.,
        y: 0.,
        width: SIDE as f32,
        height: SIDE as f32,
    };
    raster(document, &resolve(document), view, 1.).unwrap()
}

fn at(picture: &[u8], x: usize, y: usize) -> u8 {
    picture[(y * SIDE + x) * 4]
}

/// A pixel this far from one side of the box, outwards when `depth` is below zero.
fn beside(side: usize, depth: i32) -> (usize, usize) {
    let near = (FIRST as i32 + depth) as usize;
    let far = (LAST as i32 - depth) as usize;
    match side % 4 {
        0 => (MIDDLE, near),
        1 => (far, MIDDLE),
        2 => (MIDDLE, far),
        _ => (near, MIDDLE),
    }
}

/// The document without a light, whose box has the directions that the light gave it.
fn settled(document: &Document) -> Document {
    let scene = resolve(document);
    let mut out = document.clone();
    out.design.light = None;
    let node = out.nodes.get_mut("box").unwrap();
    assert!(scene.get("box").unwrap().settle_light(node));
    assert!(node.appearance.light.is_none());
    out
}

/// A light nobody follows, and followers without a light, look as before. Files without either
/// don't mention them.
#[tear_pbt::test]
fn nothing_changes_without_both(angle: i16, height: u8, strength: u8, turn: i8) {
    let mut plain = board(Value::Null);
    change(&mut plain, |node| node.rotation = turn.into());
    let before = draw(&plain);
    let saved = serde_json::to_value(&plain).unwrap();
    prop_assert!(saved["design"].get("light").is_none());
    prop_assert!(saved["nodes"]["box"]["appearance"].get("light").is_none());

    let mut lit = plain.clone();
    lit.design.light = Some(light(angle, height, strength));
    prop_assert!(draw(&lit) == before);

    let mut follower = board(everything());
    change(&mut follower, |node| node.rotation = turn.into());
    prop_assert!(draw(&follower) == before);
}

/// Shadows fall away from the light, white rims face it, and dark ones that point up stay behind.
#[tear_pbt::test]
fn effects_agree_on_one_light(toward: u8) {
    let toward = usize::from(toward % 4);
    let angle = SIDES[toward];
    let only = |kind: &str, look: Value| {
        let mut document = board(json!({(kind): true}));
        change(&mut document, |node| {
            node.shadow = None;
            node.appearance.effects.clear();
            node.appearance.bevel = None;
            let mut value = serde_json::to_value(&node.appearance).unwrap();
            for (key, part) in look.as_object().unwrap() {
                value[key] = part.clone();
            }
            node.appearance = serde_json::from_value(value).unwrap();
        });
        document.design.light = Some(Light {
            angle,
            ..Light::default()
        });
        let picture = draw(&document);
        move |side: usize, depth: i32| {
            let (x, y) = beside(side, depth);
            at(&picture, x, y)
        }
    };
    let effect = |kind: Value| json!({"effects": [{"kind": kind}]});

    let cast = only(
        "drop_shadow",
        effect(json!({"type": "drop_shadow", "x": 8, "y": 0, "blur": 0, "color": "#000000"})),
    );
    prop_assert_eq!(cast(toward, -4), 255);
    prop_assert_eq!(cast(toward + 2, -4), 0);

    let rim = json!({"type": "inner_shadow", "x": 0, "y": 6, "blur": 0, "color": "#FFFFFF"});
    let rim = only("inner_shadow", effect(rim));
    prop_assert_eq!(rim(toward, 2), 255);
    prop_assert_eq!(rim(toward + 2, 2), 128);

    let shade = json!({"type": "inner_shadow", "x": 0, "y": -6, "blur": 0, "color": "#000000"});
    let shade = only("inner_shadow", effect(shade));
    prop_assert_eq!(shade(toward, 2), 128);
    prop_assert_eq!(shade(toward + 2, 2), 0);

    let bevel = only("bevel", json!({"bevel": {"depth": 10, "light": 1}}));
    prop_assert!(bevel(toward, 1) > 140 && bevel(toward + 2, 1) < 116);
}

/// A square turned by quarters looks the same, because its light stays on the screen.
#[tear_pbt::test]
fn turning_a_layer_leaves_its_light(quarters: u8, flip: bool, angle: i16, strength: u8) {
    let mut still = board(everything());
    still.design.light = Some(light(angle, 35, strength));
    let mut turned = still.clone();
    change(&mut turned, |node| {
        node.rotation = f32::from(quarters % 4) * 90.;
        node.flip_x = flip;
    });
    let (still, turned) = (draw(&still), draw(&turned));
    let most = still.iter().zip(&turned).map(|(a, b)| a.abs_diff(*b)).max();
    // Turning moves edges by less than a thousandth of a pixel.
    prop_assert!(most.unwrap() <= 4, "{most:?}");
}

/// The canvas, exports and the player all show the directions that a Pen file would get.
#[tear_pbt::test]
fn everything_shows_one_look(
    angle: i16,
    height: u8,
    strength: u8,
    turn: i8,
    flip: bool,
    kinds: u8,
) {
    let on = |bit: u8| kinds >> bit & 1 == 1;
    let mut document = board(json!({
        "drop_shadow": true, "inner_shadow": on(0), "bevel": on(1), "glass": on(2),
    }));
    document.design.light = Some(light(angle, height, strength));
    change(&mut document, |node| {
        node.rotation = turn.into();
        node.flip_y = flip;
    });
    let plain = settled(&document);
    prop_assert!(draw(&document) == draw(&plain));

    let markup = |document: &Document| {
        let scene = resolve(document);
        let svg = ink_scene::svg(document, &scene, None).unwrap();
        let html = ink_scene::html(document, &scene, &[]).unwrap().markup;
        [svg, html]
    };
    prop_assert!(markup(&document) == markup(&plain));

    let play = |document: &Document| {
        let scene = resolve(document);
        let mut shot = Session::new("screen").shot();
        // A room makes the player lay the screen out on its own.
        shot.room = Some(Room {
            width: Some(SIDE as f32),
            height: SIDE as f32,
        });
        let view = View::new(document, &scene, shot).unwrap();
        view.picture(document, 1.).unwrap().rgba.to_vec()
    };
    prop_assert!(play(&document) == play(&plain));
}

/// A light without strength takes its shadows away, and a lower one makes them longer.
#[tear_pbt::test]
fn height_and_strength_shape_shadows(low: u8, high: u8) {
    let shadow = json!({"x": 0, "y": 10, "blur": 0, "spread": 0, "color": "#000000"});
    let cast = |height: f32, strength: f32| {
        let mut document = board(json!({"drop_shadow": true}));
        change(&mut document, |node| {
            node.shadow = serde_json::from_value(shadow.clone()).unwrap();
            node.appearance.effects.clear();
            node.appearance.bevel = None;
        });
        document.design.light = Some(Light {
            angle: 270.,
            height,
            strength,
        });
        let picture = draw(&document);
        (LAST + 1..SIDE)
            .filter(|y| at(&picture, MIDDLE, *y) < 128)
            .count()
    };
    let [low, high] = [low, high].map(|height| 20. + f32::from(height % 61));
    let (low, high) = (low.min(high), low.max(high));
    prop_assert!(cast(low, 1.) >= cast(high, 1.));
    prop_assert_eq!(cast(45., 1.), 10);
    prop_assert_eq!(cast(low, 0.), 0);
}

/// An edit changes the parts it names, wrong lights are refused, and undo takes the light away.
#[tear_pbt::test]
fn the_light_is_an_ordinary_edit(angle: i16, over: u8) {
    let before = board(everything());
    let mut engine = Engine::new(before.clone()).unwrap();
    let mut count = 0;
    let mut set = |engine: &mut Engine, light: Value| {
        count += 1;
        let batch = Batch {
            author: "agent".into(),
            request_id: format!("light-{count}"),
            base_revision: engine.document().revision,
            label: "Change screen light".into(),
            commands: vec![Command::DocumentScope, set_design(json!({"light": light}))],
        };
        engine.apply(batch).is_ok()
    };
    for wrong in [
        json!({"height": 81 + i32::from(over)}),
        json!({"height": 9 - i32::from(over)}),
        json!({"strength": 1.01 + f32::from(over)}),
        json!({"color": "#FFFFFF"}),
    ] {
        prop_assert!(!set(&mut engine, wrong));
        prop_assert!(engine.document().design.light.is_none());
    }
    prop_assert!(set(&mut engine, json!({"angle": angle})));
    let expected = Light {
        angle: angle.into(),
        ..Light::default()
    };
    prop_assert_eq!(engine.document().design.light, Some(expected));
    prop_assert!(set(&mut engine, json!({"height": 60})));
    let expected = Light {
        height: 60.,
        ..expected
    };
    prop_assert_eq!(engine.document().design.light, Some(expected));
    let saved = serde_json::to_string(engine.document()).unwrap();
    let opened: Document = serde_json::from_str(&saved).unwrap();
    prop_assert_eq!(opened.design.light, Some(expected));

    engine.undo("agent", "undo-1", None, true).unwrap();
    engine.undo("agent", "undo-2", None, true).unwrap();
    prop_assert_eq!(&engine.document().design, &before.design);
    prop_assert_eq!(&engine.document().nodes, &before.nodes);
}

/// The scene that an edit updates draws the same as one laid out from scratch.
#[tear_pbt::test]
fn a_moved_light_reaches_the_canvas(from: i16, to: i16) {
    let mut before = board(everything());
    before.design.light = Some(light(from, 35, 4));
    let mut after = before.clone();
    after.design.light = Some(light(to, 35, 4));
    let scene = ink_scene::resolve_for_editor(&before);
    let next = scene
        .updated(&before, &after)
        .unwrap_or_else(|| ink_scene::resolve_for_editor(&after));
    let view = Rect {
        x: 0.,
        y: 0.,
        width: SIDE as f32,
        height: SIDE as f32,
    };
    prop_assert!(raster(&after, &next, view, 1.).unwrap() == draw(&after));
    let is_same = f32::from(from) == f32::from(to);
    let damage = next.damage(&scene);
    prop_assert!(is_same || damage.is_none_or(|areas| !areas.is_empty()));
}

/// Lottie keeps one picture of a shadow that turns with its layer, and draws every step of one
/// whose light stays where it is.
#[test]
fn lottie_redraws_what_the_light_sweeps() {
    let pictures = |follow: Value| {
        let mut document = board(follow);
        document.design.light = Some(Light::default());
        change(&mut document, |node| {
            node.appearance.effects.clear();
            node.appearance.bevel = None;
            node.design.motion = serde_json::from_value(json!({"spin": {
                "tracks": [{"property": "rotation", "keys": [
                    {"at": 0, "value": 0}, {"at": 1, "value": 180},
                ]}],
                "ms": 400,
            }}))
            .unwrap();
        });
        let options = FilmOptions {
            format: FilmFormat::Lottie,
            fps: 30,
            ..FilmOptions::default()
        };
        let made = film(
            &document,
            &resolve(&document),
            &["screen"],
            &options,
            &FilmLimits::default(),
            &Cancel::default(),
            &|_, _| {},
        )
        .unwrap();
        let movie: Value = serde_json::from_slice(&made.file.read().unwrap()).unwrap();
        let assets = movie["assets"].as_array().unwrap().iter();
        assets.filter(|asset| asset.get("p").is_some()).count()
    };
    assert_eq!(pictures(Value::Null), 1);
    assert!(pictures(json!({"drop_shadow": true})) > 6);
}
