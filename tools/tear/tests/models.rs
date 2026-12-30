//! 3D models: files from anyone, and views of one model that change apart.

use ink_engine::Engine;
use ink_model::{
    Appearance, Asset, Batch, Command, DEFAULT_PAGE, Document, Kind, MODEL_MIME, ModelView, Node,
    Paint, Source,
};
use ink_scene::{open_model, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

/// A triangle with normals, a texture place and a parent.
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
    let accessor = |view: u32, count: u32, kind: &str, component: u32| json!({ "bufferView": view, "count": count, "type": kind, "componentType": component });
    let mut positions = accessor(0, 3, "VEC3", 5126);
    positions["min"] = json!([0, 0, 0]);
    positions["max"] = json!([1, 1, 0]);
    let json = json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "children": [1] }, { "mesh": 0, "translation": [1, 2, 3] }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
            "indices": 3,
            "material": 0,
        }] }],
        "materials": [{ "pbrMetallicRoughness": { "metallicFactor": 0.5 } }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 36, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 72, "byteLength": 24 },
            { "buffer": 0, "byteOffset": 96, "byteLength": 8 },
        ],
        "accessors": [
            positions,
            accessor(1, 3, "VEC3", 5126),
            accessor(2, 3, "VEC2", 5126),
            accessor(3, 3, "SCALAR", 5123),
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
