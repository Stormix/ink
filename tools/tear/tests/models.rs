//! 3D models: files from anyone, and views of one model that change apart.

use ink_engine::Engine;
use ink_model::{
    Appearance, Asset, Batch, Command, DEFAULT_PAGE, Document, Kind, MODEL_MIME, ModelPose,
    ModelView, Node, Paint, Source,
};
use ink_scene::{model_clips, model_outline, open_model, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

/// A triangle with normals, a texture place and a parent. A clip lifts it.
fn parts() -> (Value, Vec<u8>) {
    let points: [f32; 24] = [
        0., 0., 0., 1., 0., 0., 0., 1., 0., // positions
        0., 0., 1., 0., 0., 1., 0., 0., 1., // normals
        0., 0., 1., 0., 0., 1., // texture
    ];
    let mut bin: Vec<u8> = points
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    bin.extend([0u16, 1, 2, 0].iter().flat_map(|index| index.to_le_bytes()));
    let lift: [f32; 8] = [
        0.5, 1.5, // times
        1., 2., 3., 1., 6., 3., // places
    ];
    bin.extend(lift.iter().flat_map(|value| value.to_le_bytes()));
    let accessor = |view: u32, count: u32, kind: &str, component: u32| json!({ "bufferView": view, "count": count, "type": kind, "componentType": component });
    let mut positions = accessor(0, 3, "VEC3", 5126);
    positions["min"] = json!([0, 0, 0]);
    positions["max"] = json!([1, 1, 0]);
    let mut times = accessor(4, 2, "SCALAR", 5126);
    times["min"] = json!([0.5]);
    times["max"] = json!([1.5]);
    let json = json!({
        "asset": { "version": "2.0" },
        "animations": [{
            "name": "Lift.001",
            "channels": [{ "sampler": 0, "target": { "node": 1, "path": "translation" } }],
            "samplers": [{ "input": 4, "output": 5 }],
        }],
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "children": [1] }, { "mesh": 0, "translation": [1, 2, 3] }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
            "indices": 3,
            "material": 0,
        }] }],
        "materials": [{
            "name": "Screen",
            "extras": { "ink_id": "screen" },
            "pbrMetallicRoughness": { "metallicFactor": 0.5 },
        }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 36, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 72, "byteLength": 24 },
            { "buffer": 0, "byteOffset": 96, "byteLength": 8 },
            { "buffer": 0, "byteOffset": 104, "byteLength": 8 },
            { "buffer": 0, "byteOffset": 112, "byteLength": 24 },
        ],
        "accessors": [
            positions,
            accessor(1, 3, "VEC3", 5126),
            accessor(2, 3, "VEC2", 5126),
            accessor(3, 3, "SCALAR", 5123),
            times,
            accessor(5, 2, "VEC3", 5126),
        ],
    });
    (json, bin)
}

fn pack(json: &Value, bin: &[u8]) -> Asset {
    let mut text = json.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut bin = bin.to_vec();
    bin.resize(bin.len().next_multiple_of(4), 0);
    let word = |value: usize| (value as u32).to_le_bytes();
    let whole = 28 + text.len() + bin.len();
    let data = [
        b"glTF\x02\0\0\0".as_slice(),
        &word(whole),
        &word(text.len()),
        b"JSON",
        &text,
        &word(bin.len()),
        b"BIN\0",
        &bin,
    ]
    .concat();
    Asset {
        mime: MODEL_MIME.into(),
        data: data.into(),
    }
}

/// Every number in the file, in a fixed order.
fn numbers(value: &mut Value) -> Vec<&mut Value> {
    match value {
        Value::Array(items) => items.iter_mut().flat_map(numbers).collect(),
        Value::Object(map) => map.values_mut().flat_map(numbers).collect(),
        Value::Number(_) => vec![value],
        _ => vec![],
    }
}

const ODD: [f64; 12] = [
    0.,
    1.,
    2.,
    3.,
    7.,
    5121.,
    5125.,
    5126.,
    1e6,
    4294967295.,
    -1.,
    1e39,
];

#[tear_pbt::test]
fn damaged_files_are_refused_or_read(changes: [(u16, u8); 3], cut: u8, flip: (u8, u8)) {
    let (mut json, mut bin) = parts();
    let whole = pack(&json, &bin);
    prop_assert_eq!(open_model(&whole).unwrap().bounds().max, [2., 3., 3.]);

    for (index, odd) in changes.into_iter().take(usize::from(cut % 4)) {
        let mut all = numbers(&mut json);
        let at = usize::from(index) % all.len();
        let odd = ODD[usize::from(odd) % ODD.len()];
        *all[at] = if odd.fract() == 0. && odd.abs() < 1e18 {
            json!(odd as i64)
        } else {
            json!(odd)
        };
    }
    let place = usize::from(flip.0) % bin.len();
    bin[place] ^= flip.1;
    if cut > 200 {
        bin.truncate(usize::from(cut - 200));
    }
    if let Ok(model) = open_model(&pack(&json, &bin)) {
        let bounds = model.bounds();
        prop_assert!(
            bounds
                .min
                .iter()
                .chain(&bounds.max)
                .all(|at| at.is_finite())
        );
    }
}

fn board() -> Document {
    let (json, bin) = parts();
    let mut doc = Document::default();
    doc.assets.insert("model".into(), pack(&json, &bin));
    for id in ["left", "right"] {
        let source = Source::Model {
            model: ModelView::new("model".into()),
        };
        let node = Node {
            id: id.into(),
            name: id.into(),
            kind: Kind::Rectangle,
            page_id: DEFAULT_PAGE.into(),
            x: if id == "left" { 0. } else { 500. },
            width: 400.,
            height: 300.,
            fill: None,
            appearance: Appearance {
                fills: vec![Paint {
                    source,
                    ..Paint::default()
                }],
                ..Appearance::default()
            },
            ..Node::default()
        };
        doc.roots.push(id.into());
        doc.nodes.insert(id.into(), node);
    }
    doc
}

#[tear_pbt::test]
fn views_of_one_model_change_apart(yaw: i16, pitch: i8, strength: u8, distance: Option<u8>) {
    let mut engine = Engine::new(board()).unwrap();
    let before = engine.document().clone();
    let mut paint = json!(before.nodes["left"].appearance.fills[0]);
    paint["source"]["model"]["camera"] = json!({
        "yaw": f32::from(yaw) / 100.,
        "pitch": f32::from(pitch) / 2.,
        "distance": distance.map(|far| f32::from(far) + 0.5),
    });
    paint["source"]["model"]["light"] = json!({ "strength": f32::from(strength) / 25.5 });
    let patch = json!({ "appearance": { "fills": [paint] } });
    let edit = Batch {
        author: "agent".into(),
        request_id: "turn".into(),
        base_revision: before.revision,
        label: "Turn".into(),
        commands: vec![Command::Update {
            id: "left".into(),
            patch: serde_json::from_value(patch).unwrap(),
        }],
    };
    engine.apply(edit).unwrap();
    let after = engine.document().clone();
    prop_assert_eq!(&after.nodes["right"], &before.nodes["right"]);
    prop_assert_eq!(after.assets.len(), 1);

    let saved: Document = serde_json::from_str(&serde_json::to_string(&after).unwrap()).unwrap();
    prop_assert!(saved.validate().is_ok());
    prop_assert_eq!(&saved.nodes, &after.nodes);

    // Only the view that changed is drawn again, and quickly while it still moves.
    let (old, new) = (resolve(&before), resolve(&after));
    let is_same = after.nodes["left"] == before.nodes["left"];
    prop_assert_eq!(new.shows_models_like(&old), is_same);
    let areas = new.damage(&old).unwrap();
    prop_assert!(areas.iter().all(|area| area.x + area.width <= 450.));
    prop_assert_eq!(areas.is_empty(), is_same);

    engine.undo("agent", "back", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &before.nodes);
}

/// What a send from Blender does: the file changes under every view that still uses it.
#[tear_pbt::test]
fn a_new_file_reaches_every_linked_view(size: u8, yaw: i16) {
    let mut start = board();
    let copy = start.assets["model"].clone();
    start.assets.insert("copy".into(), copy.clone());
    let mut own = start.nodes["left"].clone();
    own.id = "own".into();
    own.x = 1000.;
    let Source::Model { model } = &mut own.appearance.fills[0].source else {
        unreachable!()
    };
    model.asset = "copy".into();
    model.camera.yaw = f32::from(yaw) / 200.;
    start.roots.push("own".into());
    start.nodes.insert("own".into(), own);
    let mut engine = Engine::new(start).unwrap();
    let before = engine.document().clone();

    let (mut json, bin) = parts();
    json["nodes"][1]["scale"] = json!([1. + f32::from(size), 1, 1]);
    let asset = pack(&json, &bin);
    let send = Batch {
        author: "human".into(),
        request_id: "send".into(),
        base_revision: before.revision,
        label: "Update from Blender".into(),
        commands: vec![Command::PutAsset {
            id: "model".into(),
            asset: asset.clone(),
        }],
    };
    engine.apply(send).unwrap();
    let after = engine.document().clone();
    prop_assert_eq!(&after.nodes, &before.nodes);
    prop_assert_eq!(&after.assets["model"], &asset);
    prop_assert_eq!(&after.assets["copy"], &copy);

    let areas = resolve(&after).damage(&resolve(&before)).unwrap();
    let is_drawn = |x: f32| {
        let covers = |area: &ink_model::Rect| area.x < x + 200. && area.x + area.width > x + 200.;
        areas.iter().any(covers)
    };
    let changed = asset != before.assets["model"];
    prop_assert_eq!(is_drawn(0.), changed);
    prop_assert_eq!(is_drawn(500.), changed);
    prop_assert!(!is_drawn(1000.));

    engine.undo("human", "back", None, false).unwrap();
    prop_assert_eq!(&engine.document().assets, &before.assets);
}

fn batch(document: &Document, label: &str, commands: Vec<Command>) -> Batch {
    Batch {
        author: "agent".into(),
        request_id: label.into(),
        base_revision: document.revision,
        label: label.into(),
        commands,
    }
}

fn update(id: &str, patch: Value) -> Command {
    Command::Update {
        id: id.into(),
        patch: serde_json::from_value(patch).unwrap(),
    }
}

fn cover(document: &Document, id: &str, layer: &str) -> Command {
    let mut fills = document.nodes[id].appearance.fills.clone();
    let Source::Model { model } = &mut fills[0].source else {
        unreachable!()
    };
    model.cover("screen", layer);
    update(id, json!({ "appearance": { "fills": fills } }))
}

/// `left` wears a frame on another page that holds a layer. `right` wears nothing.
fn dressed() -> Engine {
    let mut engine = Engine::new(board()).unwrap();
    let document = engine.document().clone();
    let node = |id: &str, kind, x| Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        width: 200.,
        height: 100.,
        ..Node::default()
    };
    let create = |node, parent: Option<&str>| Command::Create {
        node,
        parent: parent.map(str::to_owned),
        index: None,
    };
    let commands = vec![
        create(node("art", Kind::Frame, 2000.), None),
        create(node("dot", Kind::Rectangle, 20.), Some("art")),
        cover(&document, "left", "art"),
    ];
    engine.apply(batch(&document, "dress", commands)).unwrap();
    engine
}

/// The views to draw again after an edit, by where they are.
fn redrawn(after: &Document, before: &Document) -> [bool; 2] {
    let areas = resolve(after).damage(&resolve(before)).unwrap();
    [200., 700.].map(|x| {
        let covers = |area: &ink_model::Rect| area.x < x && area.x + area.width > x;
        areas.iter().any(covers)
    })
}

#[tear_pbt::test]
fn artwork_follows_its_layer(width: u8, x: i8, moves: bool) {
    let mut engine = dressed();
    let before = engine.document().clone();
    let (id, patch) = if moves {
        // Where the frame is on its page is no part of how it looks.
        ("art", json!({ "x": 2000. + f32::from(x) }))
    } else {
        ("dot", json!({ "width": f32::from(width) + 1. }))
    };
    let edit = batch(&before, "edit", vec![update(id, patch)]);
    engine.apply(edit).unwrap();
    let after = engine.document().clone();
    let is_changed = !moves && after.nodes["dot"] != before.nodes["dot"];
    prop_assert_eq!(redrawn(&after, &before), [is_changed, false]);
    prop_assert_eq!(
        resolve(&after).shows_models_like(&resolve(&before)),
        !is_changed
    );
    prop_assert_eq!(&after.nodes["left"], &before.nodes["left"]);

    // An edit that changes nothing is not a step to take back.
    if after.nodes != before.nodes {
        engine.undo("agent", "back", None, false).unwrap();
    }
    prop_assert_eq!(&engine.document().nodes, &before.nodes);
}

#[test]
fn artwork_outlives_its_layer() {
    let mut engine = dressed();
    let before = engine.document().clone();
    let delete = vec![Command::Delete { id: "art".into() }];
    engine.apply(batch(&before, "delete", delete)).unwrap();
    let after = engine.document().clone();
    // The link stays, so bringing the layer back restores the artwork.
    assert_eq!(after.nodes["left"], before.nodes["left"]);
    assert!(after.validate().is_ok());
    assert_eq!(redrawn(&after, &before), [true, false]);
    engine.undo("agent", "back", None, false).unwrap();
    assert_eq!(redrawn(engine.document(), &before), [false, false]);
}

#[test]
fn artwork_never_holds_its_own_model() {
    let mut engine = dressed();
    let before = engine.document().clone();
    let into = Command::Reparent {
        id: "left".into(),
        parent: Some("art".into()),
        index: None,
    };
    engine.apply(batch(&before, "inside", vec![into])).unwrap();
    let looped = engine.document().clone();
    assert!(looped.pattern_loops("left", "art"));
    // Two models that wear each other's frame go around the other way.
    assert!(!before.pattern_loops("right", "art"));
    let edit = vec![cover(&before, "right", "left")];
    let mut engine = dressed();
    engine.apply(batch(&before, "chain", edit)).unwrap();
    assert!(!engine.document().pattern_loops("right", "left"));
    let edit = vec![cover(engine.document(), "left", "right")];
    let base = engine.document().clone();
    engine.apply(batch(&base, "circle", edit)).unwrap();
    assert!(engine.document().pattern_loops("right", "left"));
    assert!(engine.document().pattern_loops("left", "right"));
    // Neither hangs nor fails.
    resolve(engine.document());
    resolve(&looped);
}

/// Two components, each a frame with a model in it, whose instances wear each other's frame.
#[test]
fn instances_never_wear_each_other() {
    let mut document = board();
    for (name, id) in [("one", "left"), ("two", "right")] {
        let mut model = document.nodes[id].clone();
        document.roots.retain(|root| root != id);
        document.nodes.remove(id);
        model.id = format!("{name}-model");
        let frame = Node {
            id: format!("{name}-frame"),
            name: name.into(),
            kind: Kind::Frame,
            width: 500.,
            height: 400.,
            component: true,
            children: vec![model.id.clone()],
            ..Node::default()
        };
        document.roots.push(frame.id.clone());
        document.nodes.insert(model.id.clone(), model);
        document.nodes.insert(frame.id.clone(), frame);
    }
    let mut engine = Engine::new(document).unwrap();
    let base = engine.document().clone();
    let place = |name: &str| Command::Instantiate {
        master: format!("{name}-frame"),
        id: name.into(),
        parent: None,
        x: 0.,
        y: 600.,
    };
    let commands = vec![place("one"), place("two")];
    engine.apply(batch(&base, "place", commands)).unwrap();
    for (name, other) in [("one", "two"), ("two", "one")] {
        let base = engine.document().clone();
        let mut fills = base.nodes[&format!("{name}-model")]
            .appearance
            .fills
            .clone();
        let Source::Model { model } = &mut fills[0].source else {
            unreachable!()
        };
        model.cover("screen", &format!("{other}/{other}-frame"));
        let patch = json!({ "appearance": { "fills": fills } });
        let wear = update(&format!("{name}/{name}-model"), patch);
        engine.apply(batch(&base, name, vec![wear])).unwrap();
    }
    let document = engine.document();
    assert!(document.pattern_loops("one/one-model", "two/two-frame"));
    assert!(document.pattern_loops("two/two-model", "one/one-frame"));
}

#[test]
fn materials_with_one_name_are_told_apart() {
    let (mut json, bin) = parts();
    let mut second = json["materials"][0].clone();
    second["name"] = json!("Other");
    json["materials"].as_array_mut().unwrap().push(second);
    let mut surface = json["meshes"][0]["primitives"][0].clone();
    surface["material"] = json!(1);
    let surfaces = json["meshes"][0]["primitives"].as_array_mut().unwrap();
    surfaces.push(surface);
    let model = open_model(&pack(&json, &bin)).unwrap();
    let ids: Vec<_> = model.slots().map(|slot| &*slot.id).collect();
    assert_eq!(ids, ["screen", "screen 2"]);
}

#[test]
fn a_file_shorter_than_its_header_is_refused() {
    let (json, bin) = parts();
    let mut data = pack(&json, &bin).data.to_vec();
    data[8..12].copy_from_slice(&5u32.to_le_bytes());
    let asset = Asset {
        mime: MODEL_MIME.into(),
        data: data.into(),
    };
    assert!(open_model(&asset).is_err());
}

#[test]
fn artwork_keeps_to_its_material() {
    let model = open_model(&board().assets["model"]).unwrap();
    let slots: Vec<_> = model.slots().collect();
    assert_eq!(slots.len(), 1);
    assert_eq!((&*slots[0].id, &*slots[0].name), ("screen", "Screen"));
    assert!(slots[0].is_mapped);

    let mut view = ModelView::new("model".into());
    view.cover("screen", "a");
    view.cover("screen", "b");
    assert_eq!(view.artwork.len(), 1);
    assert_eq!(view.artwork[0].layer, "b");
}

/// The view of a layer, `ms` after its motion began.
fn seen(document: &Document, id: &str, ms: f64) -> ModelView {
    let scene = resolve(document).at(ms);
    let node = &scene.get(id).unwrap().node;
    let model = node.appearance.models().next();
    model.unwrap().clone()
}

#[tear_pbt::test]
fn motion_plays_clips_and_moves_the_camera(at: u16) {
    let mut start = board();
    let node = start.nodes.get_mut("left").unwrap();
    let Source::Model { model } = &mut node.appearance.fills[0].source else {
        unreachable!()
    };
    model.poses.push(ModelPose {
        clip: "Lift.001".into(),
        at: 0.25,
    });
    let mut engine = Engine::new(start).unwrap();
    let before = engine.document().clone();
    let path = "appearance.fills.0.source.model";
    let keys = |from: f32, to: f32| json!([{ "at": 0, "value": from }, { "at": 1, "value": to }]);
    let motion = json!({ "design": { "motion": { "show": { "ms": 1000, "tracks": [
        { "property": format!("{path}.poses.Lift.001.at"), "keys": keys(0., 1.) },
        { "property": format!("{path}.camera.yaw"), "keys": keys(0., 720.) },
        { "property": format!("{path}.camera.blur"), "keys": keys(0., 1.) },
    ] } } } });
    let edit = batch(&before, "animate", vec![update("left", motion)]);
    engine.apply(edit).unwrap();
    let after = engine.document().clone();

    let share = f32::from(at) / f32::from(u16::MAX);
    let view = seen(&after, "left", f64::from(share) * 1000.);
    prop_assert!((view.poses[0].at - share).abs() < 1e-3);
    prop_assert!((view.camera.yaw - share * 720.).abs() < 0.5);
    prop_assert!((view.camera.blur - share).abs() < 1e-3);
    prop_assert_eq!(seen(&after, "right", 500.), seen(&before, "right", 0.));
    // The layer keeps its pose for when nothing plays.
    prop_assert_eq!(
        &after.nodes["left"].appearance,
        &before.nodes["left"].appearance
    );
    let scene = resolve(&after);
    prop_assert!(!scene.at(500.).shows_models_like(&scene));
}

#[test]
fn clips_go_by_their_name() {
    let asset = &board().assets["model"];
    let model = open_model(asset).unwrap();
    let clips: Vec<_> = model.clips().cloned().collect();
    assert_eq!(clips.len(), 1);
    assert_eq!((&*clips[0].name, clips[0].ms), ("Lift.001", 1000.));
    // Scripts only get what the file says about itself.
    let outline = model_outline(&asset.data, usize::MAX).unwrap();
    assert!(outline.len() < asset.data.len());
    assert_eq!(model_clips(&outline).unwrap(), clips);

    for poses in [
        json!([{ "clip": "Lift.001", "at": 1.5 }]),
        json!([{ "clip": "" }]),
        json!([{ "clip": "a" }, { "clip": "a" }]),
    ] {
        let mut doc = board();
        let mut paint = json!(doc.nodes["left"].appearance.fills[0]);
        paint["source"]["model"]["poses"] = poses;
        let look = &mut doc.nodes.get_mut("left").unwrap().appearance;
        look.fills[0] = serde_json::from_value(paint).unwrap();
        assert!(doc.validate().is_err());
    }
}

/// Opens a file, and checks that scripts are told about the same clips.
fn clips_of(json: &Value, bin: &[u8]) -> Vec<String> {
    let asset = pack(json, bin);
    let model = open_model(&asset).unwrap();
    let clips: Vec<_> = model.clips().cloned().collect();
    let outline = model_outline(&asset.data, usize::MAX).unwrap();
    assert_eq!(model_clips(&outline).unwrap(), clips);
    clips.into_iter().map(|clip| clip.name).collect()
}

#[test]
fn clips_that_share_a_name_are_told_apart() {
    let (mut json, bin) = parts();
    let clip = json["animations"][0].clone();
    let named = |name: &str| {
        let mut clip = clip.clone();
        clip["name"] = json!(name);
        clip
    };
    let mut nameless = clip.clone();
    nameless.as_object_mut().unwrap().remove("name");
    json["animations"] = json!([named("A 2"), named("A"), named("A"), nameless]);
    assert_eq!(clips_of(&json, &bin), ["A 2", "A", "A 3", "Clip 4"]);
}

#[test]
fn only_clips_that_can_play_are_listed() {
    let (mut json, bin) = parts();
    let clip = json["animations"][0].clone();
    let mut bends = clip.clone();
    bends["name"] = json!("Bends");
    bends["channels"][0]["target"]["path"] = json!("weights");
    // An object that no scene has.
    let mut hidden = clip.clone();
    hidden["name"] = json!("Hidden");
    hidden["channels"][0]["target"]["node"] = json!(2);
    json["nodes"].as_array_mut().unwrap().push(json!({}));
    json["animations"] = json!([bends, hidden, clip]);
    assert_eq!(clips_of(&json, &bin), ["Lift.001"]);
}

#[test]
fn a_model_outlives_its_broken_clips() {
    let (whole, bin) = parts();
    let bounds = open_model(&pack(&whole, &bin)).unwrap().bounds();
    for (path, value) in [
        ("/animations/0/channels/0/sampler", json!(9)),
        ("/animations/0/channels/0/target/node", json!(9)),
        ("/animations/0/samplers/0/input", json!(99)),
        ("/accessors/4/count", json!(9000)),
        ("/accessors/5/count", json!(1)),
        ("/accessors/5/type", json!("VEC2")),
    ] {
        let mut json = whole.clone();
        *json.pointer_mut(path).unwrap() = value;
        let model = open_model(&pack(&json, &bin)).unwrap();
        assert_eq!(model.bounds(), bounds, "{path}");
        assert_eq!(model.clips().count(), 0, "{path}");
        assert!(model.missing().contains(&"some animations"), "{path}");
    }
}

#[test]
fn a_model_belongs_in_a_model_paint() {
    let mut doc = board();
    doc.nodes.get_mut("left").unwrap().appearance.fills[0].source =
        serde_json::from_value(json!({ "type": "image", "asset": "model" })).unwrap();
    assert!(doc.validate().is_err());

    let mut doc = board();
    doc.assets.get_mut("model").unwrap().mime = "image/png".into();
    assert!(doc.validate().is_err());
}
