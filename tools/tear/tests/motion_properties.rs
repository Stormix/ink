//! Tracks for paint, effects, size and shader settings.

use ink_model::{
    Animated, AnimatedKind, Animation, Batch, Command, Document, KeyValue, Kind, Node, Rect,
    animatable, check_command, mix_color,
};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const MS: f32 = 800.;

const CODE: &str = "
precision mediump float;
/** @default 0.5 @min 0 @max 1 */ uniform float amount;
/** @default #4488FF */ uniform vec3 tint;
/** @default 0.25,0.75 */ uniform vec2 center;
void main() {
    vec2 uv = gl_FragCoord.xy / uResolution;
    float far = length(uv - center) * amount;
    gl_FragColor = vec4(mix(tint, vec3(far), 0.5), 1.0);
}";

fn shader(amount: f32) -> Value {
    json!({
        "type": "shader", "code": CODE,
        "uniforms": { "amount": amount, "tint": "#336699", "center": [0.25, 0.75] },
    })
}

/// A layer with one of every part that can move. `split` gives corners and sides their own values.
fn rich(kind: Kind, split: bool, radial: bool) -> Node {
    let stops = json!([
        { "offset": 0.1, "color": "#FF6B35" }, { "offset": 0.8, "color": "#2A9D8F80" },
    ]);
    let fill = if radial {
        json!({ "type": "radial", "center": { "x": 0.5, "y": 0.5 }, "radius": 0.6, "stops": stops })
    } else {
        json!({ "type": "linear", "angle": 30., "stops": stops })
    };
    let source = json!({
        "type": "gradient", "shape": "linear", "stops": stops,
        "from": { "x": 0., "y": 0. }, "to": { "x": 1., "y": 1. }, "side": { "x": -1., "y": 1. },
    });
    let shadow = json!({ "x": 2., "y": 3., "blur": 4., "spread": 1., "color": "#00000080" });
    let mut inner = shadow.clone();
    inner["type"] = json!("inner_shadow");
    let look = json!({
        "fills": [
            { "opacity": 0.5, "source": source },
            { "opacity": 0.5, "source": { "type": "solid", "color": "#F4D35E" } },
            { "opacity": 0.5, "source": { "type": "shader", "shader": { "pen": shader(0.5) } } },
        ],
        "stroke": {
            "paints": [{ "opacity": 0.5, "source": { "type": "solid", "color": "#264653" } }],
            "dashes": [6., 4.],
            "sides": split.then_some([1., 2., 3., 4.]),
        },
        "effects": [
            { "kind": inner },
            { "kind": {
                "type": "layer_blur", "radius": 2.,
                "progressive": { "start": 0., "angle": 90., "from": 0.1, "to": 0.9 },
            } },
            { "kind": { "type": "glass" } },
            { "kind": { "type": "shader", "pen": shader(0.25), "opacity": 0.4 } },
        ],
        "motion_blur": { "length": 3., "angle": 20. },
        "adjust": { "exposure": 0.1 },
        "fade": { "start": 0.2, "end": 0.9, "opacity": 0.3 },
        "dissolve": { "amount": 0.1 },
        "noise": { "colors": ["#111111", "#FFFFFF"] },
        "rough_edge": { "depth": 2. },
        "outer_glow": { "blur": 6. },
        "inner_glow": { "blur": 6. },
        "bevel": { "depth": 3. },
        "soft_edge": { "depth": 4. },
        "headroom": 1.,
    });
    Node {
        id: "art".into(),
        name: "art".into(),
        kind,
        x: 20.,
        y: 20.,
        width: 48.,
        height: 32.,
        fill: Some(serde_json::from_value(fill).unwrap()),
        stroke: Some(serde_json::from_value(json!({ "color": "#E76F51", "width": 2. })).unwrap()),
        shadow: Some(serde_json::from_value(shadow).unwrap()),
        appearance: serde_json::from_value(look).unwrap(),
        shape: serde_json::from_value(json!({ "corners": split.then_some([2., 4., 6., 8.]) }))
            .unwrap(),
        ..Node::default()
    }
}

fn plain(kind: Kind) -> Node {
    Node {
        id: "art".into(),
        name: "art".into(),
        kind,
        x: 20.,
        y: 20.,
        width: 48.,
        height: 32.,
        fill: Some(serde_json::from_value(json!({ "type": "solid", "color": "#336699" })).unwrap()),
        ..Node::default()
    }
}

fn document(node: Node) -> Document {
    Document {
        id: "board".into(),
        roots: vec![node.id.clone()],
        nodes: [(node.id.clone(), node)].into(),
        ..Document::default()
    }
}

fn moving(mut node: Node, animations: Value) -> Document {
    node.design.motion = serde_json::from_value(animations).unwrap();
    for animation in node.design.motion.values() {
        animation
            .known()
            .expect("a known animation")
            .check()
            .unwrap();
    }
    document(node)
}

fn pixels(scene: &Scene) -> Vec<u8> {
    let view = Rect {
        x: 0.,
        y: 0.,
        width: 96.,
        height: 80.,
    };
    ink_scene::raster(&Document::default(), scene, view, 0.75).unwrap()
}

fn art(scene: &Scene) -> &ink_scene::Item {
    scene.get("art").unwrap()
}

/// Somewhere this property can go from where it is.
fn target(property: &Animated, rest: &KeyValue, share: f32, tint: [u8; 3]) -> KeyValue {
    match rest {
        KeyValue::Color(_) => {
            let [r, g, b] = tint;
            KeyValue::Color(format!("#{r:02X}{g:02X}{b:02X}"))
        }
        KeyValue::Number(rest) => KeyValue::Number(match property.kind() {
            AnimatedKind::Number { min, max } if max - min <= 8. => min + (max - min) * share,
            AnimatedKind::Number { min, max } => (rest + share * 12.).clamp(min, max),
            _ => share,
        }),
        // Only path layers have one, and `path_motion` checks those.
        KeyValue::Path(_) => rest.clone(),
    }
}

/// Saves a value at the path that the property names.
fn save(node: &Node, property: &Animated, value: &KeyValue) -> Node {
    let mut saved = serde_json::to_value(node).unwrap();
    let mut spot = &mut saved;
    for key in property.as_str().split('.') {
        spot = match key.parse::<usize>() {
            Ok(index) => &mut spot[index],
            Err(_) => &mut spot[key],
        };
    }
    *spot = match property.as_str() {
        "fill" => json!({ "type": "solid", "color": value }),
        _ => json!(value),
    };
    serde_json::from_value(saved).unwrap()
}

/// Every property that the timeline offers looks, partway, as if the value were saved.
#[tear_pbt::test]
fn moving_matches_saving(
    pick: u16,
    eighth: u8,
    share: u8,
    tint: [u8; 3],
    ellipse: bool,
    split: bool,
    radial: bool,
) {
    let kind = if ellipse {
        Kind::Ellipse
    } else {
        Kind::Rectangle
    };
    let node = rich(kind, split && !ellipse, radial);
    let rest = resolve(&document(node.clone()));
    let local = art(&rest).local;
    let mut offered = animatable(&node);
    // These have no single value to save: a factor, and parts that start as one value for all.
    offered.retain(|entry| {
        let path = entry.property.as_str();
        // So do the parts of a moment that no saved field holds, which `path_motion` checks.
        !path.starts_with("tilt.")
            && !path.starts_with("draw.")
            && path != "scale"
            && (split || !path.starts_with("shape.corners") && !path.contains(".sides."))
    });
    let property = &offered[usize::from(pick) % offered.len()].property;
    let own = node.animated_value(local, property).unwrap();
    let to = target(property, &own, f32::from(share) / 255., tint);
    let part = f32::from(eighth % 9) / 8.;
    let document_moving = moving(
        node.clone(),
        json!({ "go": { "ms": MS, "tracks": [{
            "property": property,
            "keys": [{ "at": 0, "value": own }, { "at": 1, "value": to }],
        }] } }),
    );
    let shown = resolve(&document_moving).at(f64::from(part * MS));
    let animation = document_moving.nodes["art"].design.motion["go"].known();
    let value = animation.unwrap().tracks[0].value(part, MS).unwrap();
    let saved = document(save(&node, property, &value));
    if saved.validate().is_ok() {
        prop_assert_eq!(pixels(&shown), pixels(&resolve(&saved)), "{}", property);
    } else {
        // Two ends that cross can't be saved. They still have to draw.
        pixels(&shown);
    }
    prop_assert_eq!(
        pixels(&resolve(&document_moving)),
        pixels(&rest),
        "playing changed {} at rest",
        property
    );
}

/// A layer without an effect can animate it from nothing, and nothing shows until it has strength.
#[tear_pbt::test]
fn missing_parts_start_clear(pick: u16, kind: u8, eighth: u8) {
    let kinds = [Kind::Rectangle, Kind::Ellipse, Kind::Frame];
    let node = plain(kinds[usize::from(kind) % kinds.len()].clone());
    let rest = resolve(&document(node.clone()));
    let offered = animatable(&node);
    let property = &offered[usize::from(pick) % offered.len()].property;
    let own = node.animated_value(art(&rest).local, property).unwrap();
    let held = moving(
        node,
        json!({ "hold": { "ms": MS, "tracks": [{
            "property": property,
            "keys": [{ "at": 0, "value": own }, { "at": 1, "value": own }],
        }] } }),
    );
    let shown = resolve(&held).at(f64::from(eighth % 9) * 100.);
    prop_assert_eq!(pixels(&shown), pixels(&rest), "{}", property);
}

/// A loose spring swings past its keys. What it draws is still something a layer can have.
#[tear_pbt::test]
fn springs_stay_in_range(pick: u16, at: u16, up: bool, split: bool) {
    let node = rich(Kind::Rectangle, split, false);
    let local = art(&resolve(&document(node.clone()))).local;
    let mut offered = animatable(&node);
    offered.retain(|entry| entry.property.as_str() != "scale");
    let property = &offered[usize::from(pick) % offered.len()].property;
    let own = node.animated_value(local, property).unwrap();
    let end = target(property, &own, f32::from(u8::from(up)), [255, 0, 128]);
    let spring = json!({ "spring": { "stiffness": 900., "damping": 2. } });
    let document = moving(
        node,
        json!({ "swing": { "ms": MS, "repeat": "forever", "direction": "alternate", "tracks": [{
            "property": property,
            "keys": [{ "at": 0, "value": own, "easing": spring }, { "at": 1, "value": end }],
        }] } }),
    );
    let shown = resolve(&document).at(f64::from(at));
    let item = art(&shown);
    prop_assert_eq!(item.node.appearance.validate(), Ok(()), "{}", property);
    prop_assert!(item.local.width >= 0. && item.local.height >= 0.);
    prop_assert!((0. ..=1.).contains(&item.node.opacity));
    pixels(&shown);
}

/// A size changes the outline of curves too, and leaves the layers inside where they are.
#[tear_pbt::test]
fn size_leaves_children_in_place(width: u8, height: u8) {
    let mut frame = plain(Kind::Frame);
    let mut child = plain(Kind::Ellipse);
    child.id = "child".into();
    (child.x, child.y, child.width, child.height) = (4., 4., 8., 8.);
    frame.children = vec!["child".into()];
    let [width, height] = [width, height].map(|side| f32::from(side) + 1.);
    let hold = |value: f32| json!([{ "at": 0, "value": value }, { "at": 1, "value": value }]);
    let mut document = moving(
        frame,
        json!({ "size": { "ms": MS, "tracks": [
            { "property": "width", "keys": hold(width) },
            { "property": "height", "keys": hold(height) },
        ] } }),
    );
    document.nodes.insert("child".into(), child);
    let rest = resolve(&document);
    let shown = rest.at(100.);
    let bounds = art(&shown).bounds;
    prop_assert_eq!([bounds.width, bounds.height], [width, height]);
    prop_assert_eq!(
        shown.get("child").unwrap().bounds,
        rest.get("child").unwrap().bounds
    );
}

/// Files from before the new properties read, play and save as they did.
#[tear_pbt::test]
fn older_files_are_unchanged(x: i8, share: u8) {
    let opacity = f32::from(share % 5) / 4.;
    let keys = |from: f32, to: f32| {
        json!([
            { "at": 0.0, "value": from, "easing": "ease_out" }, { "at": 1.0, "value": to },
        ])
    };
    let motion = json!({ "old": {
        "tracks": [
            { "property": "x", "relative": true, "keys": keys(0., f32::from(x)) },
            { "property": "y", "keys": keys(20., 20.) },
            { "property": "rotation", "relative": true, "keys": keys(0., 90.) },
            { "property": "scale", "keys": keys(1., 2.) },
            { "property": "opacity", "keys": keys(1., opacity) },
        ],
        "ms": 800.0,
    } });
    let document = moving(plain(Kind::Rectangle), motion.clone());
    let saved = serde_json::to_value(&document.nodes["art"].design.motion).unwrap();
    prop_assert_eq!(saved, motion);
    let shown = resolve(&document).at(800.);
    let item = art(&shown);
    prop_assert_eq!(item.local.x, 20. + f32::from(x));
    prop_assert_eq!(item.node.rotation, 90.);
    prop_assert_eq!(item.node.opacity, opacity);
}

/// A trigger can hold an animation back, start it later or scrub it, without the others.
#[tear_pbt::test]
fn clocks_are_separate(eighth: u8, other: u8, held: bool) {
    let [now, own] = [eighth, other].map(|part| f64::from(part % 9) * 100.);
    let track = |property: &str| {
        json!({ "ms": MS, "tracks": [{
            "property": property, "relative": true,
            "keys": [{ "at": 0, "value": 0 }, { "at": 1, "value": 80 }],
        }] })
    };
    let document = moving(
        plain(Kind::Rectangle),
        json!({ "across": track("x"), "down": track("y") }),
    );
    let rest = resolve(&document);
    let clock = |layer: &str, name: &str| {
        assert_eq!(layer, "art");
        if name == "across" {
            Some(now)
        } else {
            (!held).then_some(own)
        }
    };
    let shown = rest.at_clock(now, None, &clock);
    let local = art(&shown).local;
    let down = if held { 0. } else { own as f32 / 10. };
    prop_assert!((local.x - 20. - now as f32 / 10.).abs() < 1e-3);
    prop_assert!((local.y - 20. - down).abs() < 1e-3);
    let moves = now < f64::from(MS) || !held && own < f64::from(MS);
    prop_assert_eq!(rest.is_moving_by(&clock), moves);
}

/// What someone records is what shows at that place, whatever keys were there.
#[tear_pbt::test]
fn recorded_values_show(places: Vec<u8>, relative: bool) {
    let property = Animated::new("x").unwrap();
    let rest = KeyValue::Number(20.);
    let mut animation: Animation = serde_json::from_value(json!({ "ms": MS, "tracks": [{
        "property": "x", "relative": relative,
        "keys": [{ "at": 0, "value": 0 }, { "at": 1, "value": 0 }],
    }] }))
    .unwrap();
    let fresh = places.len() % 2 == 0;
    if fresh {
        animation.tracks.clear();
    }
    for place in places.iter().take(20) {
        let at = f32::from(place % 17) / 16.;
        let value = f32::from(*place);
        animation.record(&property, at, KeyValue::Number(value), rest.clone());
        prop_assert_eq!(animation.check(), Ok(()));
        let track = animation.track(&property).unwrap();
        let shown = track.value(at, MS).unwrap().number().unwrap();
        let own = if track.relative { 20. } else { 0. };
        prop_assert_eq!(shown + own, value);
    }
}

/// Colors reach both ends exactly and never leave the way between them.
#[tear_pbt::test]
fn colors_mix_like_prototypes(from: [u8; 4], to: [u8; 4], share: u8) {
    let code = |[r, g, b, a]: [u8; 4]| format!("#{r:02X}{g:02X}{b:02X}{a:02X}");
    let read = |code: &str| -> Vec<u8> {
        let digits = (1..code.len()).step_by(2);
        digits
            .map(|at| u8::from_str_radix(&code[at..at + 2], 16).unwrap())
            .collect()
    };
    let (first, last) = (code(from), code(to));
    prop_assert_eq!(mix_color(&first, &first, 0.5), first.clone());
    let mixed = read(&mix_color(&first, &last, f32::from(share) / 255.));
    for channel in 0..4 {
        let (low, high) = (
            from[channel].min(to[channel]),
            from[channel].max(to[channel]),
        );
        prop_assert!((low.saturating_sub(1)..=high.saturating_add(1)).contains(&mixed[channel]));
    }
}

/// Nobody can save a track that this version would not play.
#[tear_pbt::test]
fn wrong_tracks_are_refused(case: u8, number: u8) {
    let track = |property: &str, value: Value| {
        json!({ "property": property, "keys": [
            { "at": 0, "value": value }, { "at": 1, "value": value },
        ] })
    };
    let color = json!("#336699");
    let (good, wrong) = match case % 9 {
        0 => (track("fill", color), track("fill", json!(number))),
        1 => (
            track("stroke.width", json!(2)),
            track("stroke.width", color),
        ),
        2 => (
            track("appearance.adjust.warmth", json!(-1)),
            track("appearance.adjust.warmth", json!(-1.5)),
        ),
        3 => (
            track("fill.stops.1.color", color.clone()),
            track("fill.stops.01.color", color),
        ),
        4 => (
            track("shape.corners.3", json!(number)),
            track("shape.corners.4", json!(number)),
        ),
        5 => (
            track("fill", json!("tomato")),
            track("fill", json!("not a color")),
        ),
        6 => (track("width", json!(number)), track("text", json!(number))),
        7 => {
            let mut wrong = track("fill", color.clone());
            wrong["relative"] = json!(true);
            (track("fill", color), wrong)
        }
        _ => {
            let path = "appearance.effects.0.kind.pen.uniforms.amount";
            let mut wrong = track(path, json!(number));
            wrong["keys"][1]["value"] = color;
            (track(path, json!(number)), wrong)
        }
    };
    let board = document(plain(Kind::Rectangle));
    let write = |track: Value| {
        let patch = json!({ "design": { "motion": { "go": { "ms": MS, "tracks": [track] } } } });
        let command = Command::Update {
            id: "art".into(),
            patch: patch.as_object().unwrap().clone(),
        };
        check_command(&board, &command)?;
        let mut engine = ink_engine::Engine::new(board.clone()).unwrap();
        let batch = Batch {
            author: "a".into(),
            request_id: "go".into(),
            base_revision: board.revision,
            label: "Move".into(),
            commands: vec![command],
        };
        engine.apply(batch).unwrap();
        // What was written is known after it is saved and opened.
        let saved = serde_json::to_string(engine.document()).unwrap();
        let opened: Document = serde_json::from_str(&saved).unwrap();
        assert!(opened.nodes["art"].design.motion["go"].known().is_some());
        Ok::<_, String>(())
    };
    prop_assert_eq!(write(good), Ok(()));
    prop_assert!(write(wrong).is_err());
}
