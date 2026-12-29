//! Display P3 layers keep their colors on a wide canvas and in files, and sRGB ones never change.

use ink_engine::Engine;
use ink_model::{Asset, Batch, ColorSpace, Command, Document, Kind, Node, convert_code};
use ink_review::responsive::vision::Vision;
use ink_scene::{ImageFormat, picture, resolve, tile, tile_in};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const P3: Option<ColorSpace> = Some(ColorSpace::DisplayP3);
const SIDE: u32 = 32;

fn code([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn bytes(code: &str) -> [u8; 3] {
    [1, 3, 5].map(|at| u8::from_str_radix(&code[at..at + 2], 16).unwrap())
}

fn page(fill: Value, space: Option<ColorSpace>) -> Document {
    let mut node = Node {
        id: "box".into(),
        name: "box".into(),
        kind: Kind::Rectangle,
        width: SIDE as f32,
        height: SIDE as f32,
        fill: serde_json::from_value(fill).unwrap(),
        ..Node::default()
    };
    node.appearance.color_space = space;
    Document {
        roots: vec!["box".into()],
        nodes: [("box".into(), node)].into(),
        ..Document::default()
    }
}

fn solid(rgb: [u8; 3], space: Option<ColorSpace>) -> Document {
    page(json!({"type": "solid", "color": code(rgb)}), space)
}

fn drawn(document: &Document, canvas: Option<ColorSpace>) -> Vec<u8> {
    let tile = tile_in(&resolve(document), 1., [0, 0], [SIDE; 2], canvas);
    tile.unwrap().unwrap()
}

fn middle(rows: &[u8]) -> [u8; 3] {
    let at = ((SIDE / 2 * SIDE + SIDE / 2) * 4) as usize;
    [rows[at], rows[at + 1], rows[at + 2]]
}

fn is_near(a: [u8; 3], b: [u8; 3], most: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= most)
}

fn preview(document: &Document, view: Vision) -> Vec<u8> {
    let scene = resolve(document);
    view.raster(document, &scene, scene.get("box").unwrap().bounds, 1.)
        .unwrap()
}

/// Machado et al., severity 1.0. The primaries exercise every column and the
/// mixed sample distinguishes linear-light multiplication from encoded RGB.
#[tear_pbt::test(runs = 1)]
fn color_vision_reference_values(_once: u8) {
    for (rgb, protan, deutan, tritan) in [
        ([255, 0, 0], [109, 95, 0], [163, 144, 0], [255, 0, 15]),
        ([0, 255, 0], [255, 229, 0], [239, 214, 58], [0, 247, 217]),
        ([0, 0, 255], [0, 89, 255], [0, 61, 251], [0, 107, 150]),
        (
            [43, 117, 201],
            [75, 124, 204],
            [47, 109, 199],
            [0, 137, 149],
        ),
    ] {
        let doc = solid(rgb, None);
        for (view, expected) in [
            (Vision::Original, rgb),
            (Vision::Protanopia, protan),
            (Vision::Deuteranopia, deutan),
            (Vision::Tritanopia, tritan),
        ] {
            prop_assert_eq!(middle(&preview(&doc, view)), expected);
        }
    }
}

#[tear_pbt::test(runs = 24)]
fn preview_maps_p3_then_preserves_transparency(rgb: [u8; 3], opacity: u8) {
    let mut wide = solid(rgb, P3);
    let mut mapped = solid(bytes(&convert_code(&code(rgb), P3, None)), None);
    for doc in [&mut wide, &mut mapped] {
        doc.nodes.get_mut("box").unwrap().opacity = f32::from(opacity) / 255.;
    }
    let original = preview(&wide, Vision::Original);
    for view in [Vision::Protanopia, Vision::Deuteranopia, Vision::Tritanopia] {
        let pixels = preview(&wide, view);
        prop_assert_eq!(&pixels, &preview(&mapped, view));
        prop_assert!(
            pixels
                .iter()
                .skip(3)
                .step_by(4)
                .eq(original.iter().skip(3).step_by(4))
        );
    }
}

#[tear_pbt::test(runs = 1)]
fn simulation_follows_compositing(_once: u8) {
    let mut doc = solid([255, 0, 0], None);
    let mut blue = page(json!({"type": "solid", "color": "#0000FF80"}), None)
        .nodes
        .remove("box")
        .unwrap();
    blue.id = "blue".into();
    doc.roots.push(blue.id.clone());
    doc.nodes.insert(blue.id.clone(), blue);
    prop_assert_eq!(middle(&preview(&doc, Vision::Original)), [127, 0, 128]);
    prop_assert_eq!(middle(&preview(&doc, Vision::Deuteranopia)), [47, 75, 125]);
}

fn has(file: &[u8], text: &[u8]) -> bool {
    file.windows(text.len()).any(|part| part == text)
}

/// sRGB fits inside P3, so going there and back only rounds. Greys are the same code in both.
#[tear_pbt::test]
fn srgb_survives_a_trip_through_p3(rgb: [u8; 3], grey: u8) {
    let there = convert_code(&code(rgb), None, P3);
    let back = convert_code(&there, P3, None);
    prop_assert!(is_near(bytes(&back), rgb, 6), "{rgb:?} came back as {back}");
    for (from, to) in [(None, P3), (P3, None)] {
        let same = convert_code(&code([grey; 3]), from, to);
        prop_assert!(is_near(bytes(&same), [grey; 3], 1));
    }
}

/// A wide canvas gets the exact P3 code. An sRGB canvas gets the nearest color it has.
#[tear_pbt::test]
fn p3_is_not_clipped_before_a_wide_canvas(rgb: [u8; 3]) {
    let document = solid(rgb, P3);
    prop_assert_eq!(middle(&drawn(&document, P3)), rgb);
    let nearest = bytes(&convert_code(&code(rgb), P3, None));
    prop_assert_eq!(middle(&drawn(&document, None)), nearest);
}

/// A P3 layer changes no pixel of the sRGB layers beside it on an ordinary canvas, and on a wide
/// one they keep their color.
#[tear_pbt::test]
fn srgb_layers_stay_as_they_are(rgb: [u8; 3], other: [u8; 3]) {
    let plain = solid(rgb, None);
    let mut mixed = plain.clone();
    let mut wide = solid(other, P3).nodes.remove("box").unwrap();
    (wide.id, wide.x) = ("wide".into(), 100.);
    mixed.roots.push("wide".into());
    mixed.nodes.insert("wide".into(), wide);

    let before = tile(&resolve(&plain), 1., [0, 0], [SIDE; 2])
        .unwrap()
        .unwrap();
    prop_assert_eq!(&before, &drawn(&mixed, None));
    prop_assert_eq!(middle(&before), rgb);
    let expected = bytes(&convert_code(&code(rgb), None, P3));
    prop_assert_eq!(middle(&drawn(&mixed, P3)), expected);
    // Every tile is drawn in another space once the first P3 layer shows.
    prop_assert!(resolve(&mixed).damage(&resolve(&plain)).is_none());
}

/// Files say that they are P3 when they are, and a picture that says so keeps its colors on a P3
/// layer.
#[tear_pbt::test]
fn exports_carry_their_color_space(rgb: [u8; 3]) {
    let png = |document: &Document| {
        picture(&resolve(document), &[], ImageFormat::Png, 1.)
            .unwrap()
            .bytes
    };
    let plain = png(&solid(rgb, None));
    prop_assert!(!has(&plain, b"iCCP") && !has(&plain, b"cICP"));
    let wide = png(&solid(rgb, P3));
    prop_assert!(has(&wide, b"iCCP") && has(&wide, b"cICP\x0c\x0d\x00\x01"));
    let read = image::load_from_memory(&wide).unwrap().into_rgba8();
    prop_assert_eq!(middle(read.as_raw()), rgb);
    for format in [ImageFormat::Jpeg, ImageFormat::WebP] {
        let tagged = picture(&resolve(&solid(rgb, P3)), &[], format, 1.)
            .unwrap()
            .bytes;
        let plain = picture(&resolve(&solid(rgb, None)), &[], format, 1.)
            .unwrap()
            .bytes;
        prop_assert!(has(&tagged, b"mntrRGB XYZ ") && !has(&plain, b"mntrRGB XYZ "));
    }

    let fill = json!({"type": "image", "asset": "photo", "fit": "stretch"});
    let mut photo = page(fill, P3);
    let asset = Asset {
        mime: "image/png".into(),
        data: wide.into(),
    };
    photo.assets.insert("photo".into(), asset);
    prop_assert_eq!(middle(&drawn(&photo, P3)), rgb);
}

/// Setting the space is one undo step, survives being saved, and leaves no trace once it is gone.
#[tear_pbt::test]
fn the_space_can_be_undone_and_saved(rgb: [u8; 3]) {
    let mut engine = Engine::new(solid(rgb, None)).unwrap();
    let before = serde_json::to_value(engine.document().nodes["box"].clone()).unwrap();
    prop_assert!(before["appearance"].get("color_space").is_none());
    let mut set = |space: Value| {
        let patch = json!({"appearance": {"color_space": space}});
        let batch = Batch {
            author: "agent".into(),
            request_id: space.to_string(),
            base_revision: engine.document().revision,
            label: "Change colour space".into(),
            commands: vec![Command::Update {
                id: "box".into(),
                patch: patch.as_object().unwrap().clone(),
            }],
        };
        engine
            .apply(batch)
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    prop_assert!(set(json!("rec2100")).is_err());
    set(json!("display_p3")).unwrap();
    let saved = serde_json::to_string(engine.document()).unwrap();
    let opened: Document = serde_json::from_str(&saved).unwrap();
    prop_assert_eq!(opened.nodes["box"].appearance.color_space, P3);
    engine.undo("agent", "undo", None, true).unwrap();
    let after = serde_json::to_value(engine.document().nodes["box"].clone()).unwrap();
    prop_assert_eq!(before, after);
}
