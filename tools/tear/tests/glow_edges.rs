//! Glows stay on their side of an outline, a bevel follows its light and a soft edge fades one side.

use ink_engine::Engine;
use ink_model::{Batch, Command, Document, Fill, Kind, Node, Rect};
use ink_scene::{raster, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SIDE: usize = 160;
/// The box covers pixels 40 to 119 both ways.
const FIRST: usize = 40;
const LAST: usize = 119;
const MIDDLE: usize = 80;

fn board(color: &str) -> Document {
    let mut doc = Document::default();
    let node = Node {
        id: "box".into(),
        name: "Box".into(),
        kind: Kind::Rectangle,
        page_id: doc.pages[0].id.clone(),
        x: 40.,
        y: 40.,
        width: 80.,
        height: 80.,
        fill: Some(Fill::Solid {
            color: color.into(),
        }),
        ..Node::default()
    };
    doc.roots.push(node.id.clone());
    doc.nodes.insert(node.id.clone(), node);
    doc
}

fn update(engine: &mut Engine, id: &str, look: Value) -> Result<(), String> {
    let Value::Object(patch) = json!({ "appearance": look }) else {
        unreachable!("a patch is an object");
    };
    let batch = Batch {
        author: "agent".into(),
        request_id: id.into(),
        base_revision: engine.document().revision,
        label: id.into(),
        commands: vec![Command::Update {
            id: "box".into(),
            patch,
        }],
    };
    engine.apply(batch).map(|_| ()).map_err(|e| e.to_string())
}

fn with(doc: &Document, look: Value) -> Document {
    let mut engine = Engine::new(doc.clone()).unwrap();
    update(&mut engine, "look", look).unwrap();
    engine.document().clone()
}

struct Picture(Vec<u8>);

impl Picture {
    fn of(doc: &Document) -> Self {
        let view = Rect {
            x: 0.,
            y: 0.,
            width: SIDE as f32,
            height: SIDE as f32,
        };
        Self(raster(doc, &resolve(doc), view, 1.).unwrap())
    }

    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let start = (y * SIDE + x) * 4;
        self.0[start..start + 4].try_into().unwrap()
    }

    fn alpha(&self, x: usize, y: usize) -> u8 {
        self.at(x, y)[3]
    }
}

fn turned(side: usize, along: usize, across: usize) -> (usize, usize) {
    // Counts inwards from the top, right, bottom or left side.
    match side {
        0 => (across, FIRST + along),
        1 => (LAST - along, across),
        2 => (across, LAST - along),
        _ => (FIRST + along, across),
    }
}

/// Light around a see-through layer never shows through it, and gets weaker further out.
#[tear_pbt::test]
fn outer_glow_stays_outside(blur: u8, spread: u8, faint: bool) {
    let doc = board(if faint { "#3366CC40" } else { "#3366CC" });
    let glow = json!({
        "color": "#FF8800", "opacity": 1, "blur": 4 + blur % 24, "spread": spread % 6,
    });
    let lit = with(&doc, json!({ "outer_glow": glow }));
    let (before, after) = (Picture::of(&doc), Picture::of(&lit));
    for y in FIRST + 1..LAST {
        for x in FIRST + 1..LAST {
            prop_assert_eq!(before.at(x, y), after.at(x, y));
        }
    }
    prop_assert!(after.alpha(FIRST - 1, MIDDLE) > 60);
    for x in 1..FIRST {
        prop_assert!(after.alpha(x - 1, MIDDLE) <= after.alpha(x, MIDDLE).saturating_add(1));
    }
    let mut hidden = glow;
    hidden["visible"] = json!(false);
    let hidden = with(&doc, json!({ "outer_glow": hidden }));
    prop_assert!(Picture::of(&hidden).0 == before.0);
}

/// An inner glow lights the edge the same on every side and adds nothing outside.
#[tear_pbt::test]
fn inner_glow_stays_inside(blur: u8, along: u8) {
    let doc = board("#000000");
    let glow = json!({ "color": "#FFFFFF", "opacity": 1, "blur": 4 + blur % 24 });
    let lit = Picture::of(&with(&doc, json!({ "inner_glow": glow })));
    let across = MIDDLE - 20 + usize::from(along % 40);
    prop_assert!(lit.at(FIRST, across)[0] > lit.at(MIDDLE, MIDDLE)[0]);
    for (side, depth) in (0..4).flat_map(|side| (0..30).map(move |depth| (side, depth))) {
        let (x, y) = turned(side, depth, across);
        let (left, top) = turned(3, depth, across);
        prop_assert!(lit.at(x, y)[0].abs_diff(lit.at(left, top)[0]) <= 6);
    }
    for along in 0..SIDE {
        prop_assert_eq!(lit.alpha(FIRST - 1, along), 0);
        prop_assert_eq!(lit.alpha(along, LAST + 1), 0);
    }
}

/// The side towards the light is brighter, the one away from it darker, and pressing it in swaps
/// them. The flat part and the layer's coverage stay.
#[tear_pbt::test]
fn a_bevel_follows_its_light(toward: u8, depth: u8, sunken: bool) {
    let doc = board("#808080");
    let toward = usize::from(toward % 4);
    let depth = 4 + depth % 16;
    let bevel = json!({
        "angle": ([270, 0, 90, 180][toward]), "depth": depth, "light": 1, "sunken": sunken,
    });
    let (before, after) = (
        Picture::of(&doc),
        Picture::of(&with(&doc, json!({ "bevel": bevel }))),
    );
    let read = |side: usize| {
        let (x, y) = turned(side % 4, 1, MIDDLE);
        after.at(x, y)[0]
    };
    let (near, far) = (read(toward), read(toward + 2));
    let (bright, dark) = if sunken { (far, near) } else { (near, far) };
    prop_assert!(bright > 140 && dark < 116);
    prop_assert_eq!(after.at(MIDDLE, MIDDLE), before.at(MIDDLE, MIDDLE));
    for (old, new) in before.0.chunks_exact(4).zip(after.0.chunks_exact(4)) {
        prop_assert!(old[3].abs_diff(new[3]) <= 1);
    }
}

/// Only the chosen side fades. The layer is whole from the depth on.
#[tear_pbt::test]
fn one_side_fades(side: u8, depth: u8, across: u8) {
    let side = usize::from(side % 4);
    let depth = 4 + usize::from(depth % 60);
    let across = FIRST + 1 + usize::from(across % 78);
    let edge = json!({ "side": (["top", "right", "bottom", "left"][side]), "depth": depth });
    let soft = Picture::of(&with(&board("#3366CC"), json!({ "soft_edge": edge })));
    let alpha = |along: usize| {
        let (x, y) = turned(side, along, across);
        soft.alpha(x, y)
    };
    prop_assert!(alpha(0) < 16);
    for along in 1..=LAST - FIRST {
        prop_assert!(alpha(along - 1) <= alpha(along));
    }
    for along in depth..=LAST - FIRST {
        prop_assert_eq!(alpha(along), 255);
    }
}

/// Documents without these effects are stored as before, undo takes them off again, and values
/// that make no sense change nothing.
#[tear_pbt::test]
fn edits_round_trip(kind: u8, size: u8) {
    let doc = board("#3366CC");
    let plain = serde_json::to_value(&doc.nodes["box"].appearance).unwrap();
    let (key, value, wrong) = match kind % 4 {
        0 => ("outer_glow", json!({ "blur": size }), json!({ "blur": -1 })),
        1 => (
            "inner_glow",
            json!({ "spread": size }),
            json!({ "opacity": 2 }),
        ),
        2 => ("bevel", json!({ "depth": size }), json!({ "light": 2 })),
        _ => (
            "soft_edge",
            json!({ "depth": size }),
            json!({ "side": "middle" }),
        ),
    };
    prop_assert!(plain.get(key).is_none());
    let mut engine = Engine::new(doc.clone()).unwrap();
    prop_assert!(update(&mut engine, "wrong", json!({ (key): wrong })).is_err());
    prop_assert_eq!(&engine.document().nodes, &doc.nodes);

    update(&mut engine, "add", json!({ (key): value })).unwrap();
    let added = engine.document().clone();
    prop_assert!(added.nodes["box"].appearance != doc.nodes["box"].appearance);
    let saved = serde_json::to_string(&added).unwrap();
    let opened: Document = serde_json::from_str(&saved).unwrap();
    prop_assert_eq!(&opened.nodes, &added.nodes);

    update(&mut engine, "remove", json!({ (key): null })).unwrap();
    prop_assert_eq!(&engine.document().nodes, &doc.nodes);
    engine.undo("agent", "undo-1", None, true).unwrap();
    prop_assert_eq!(&engine.document().nodes, &added.nodes);
    engine.undo("agent", "undo-2", None, true).unwrap();
    prop_assert_eq!(&engine.document().nodes, &doc.nodes);
}

/// Markup can't draw these, so a layer that has one becomes a picture and says so.
#[tear_pbt::test]
fn exports_keep_the_look(kind: u8) {
    let look = match kind % 4 {
        0 => json!({ "outer_glow": {} }),
        1 => json!({ "inner_glow": {} }),
        2 => json!({ "bevel": {} }),
        _ => json!({ "soft_edge": {} }),
    };
    let doc = with(&board("#3366CC"), look);
    let scene = resolve(&doc);
    let svg = ink_scene::svg(&doc, &scene, None).unwrap();
    let html = ink_scene::html(&doc, &scene, &[]).unwrap();
    for markup in [&svg, &html.markup] {
        prop_assert!(markup.contains("data:image/png;base64,"));
    }
}
