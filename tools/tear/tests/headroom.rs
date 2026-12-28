//! Light above white sits in a gain map beside a picture that stays as it was.

use ink_engine::Engine;
use ink_model::{Batch, Command, Document, Kind, MAX_HEADROOM, Node, headroom_level};
use ink_scene::{ImageFormat, gain_tile, picture, resolve, tile};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SIDE: u32 = 32;

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Light {
    /// Tenths of a stop.
    #[arbitrary(with = gens::u8_range(1..=30))]
    tenths: u8,
}

impl Light {
    fn stops(self) -> f32 {
        f32::from(self.tenths) / 10.
    }
}

fn code([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn layer(id: &str, color: &str, stops: Option<f32>) -> Node {
    let mut node = Node {
        id: id.into(),
        name: id.into(),
        kind: Kind::Frame,
        width: SIDE as f32,
        height: SIDE as f32,
        fill: serde_json::from_value(json!({"type": "solid", "color": color})).unwrap(),
        ..Node::default()
    };
    node.appearance.headroom = stops;
    node
}

/// Layers over each other, the last one in front.
fn page(layers: Vec<Node>) -> Document {
    Document {
        roots: layers.iter().map(|node| node.id.clone()).collect(),
        nodes: layers
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn sdr(document: &Document) -> Vec<u8> {
    tile(&resolve(document), 1., [0, 0], [SIDE; 2])
        .unwrap()
        .unwrap()
}

/// The gain in the middle, or nothing where no pixel is brighter than white.
fn gain(document: &Document) -> Option<u8> {
    let rows = gain_tile(&resolve(document), 1., [0, 0], [SIDE; 2]).unwrap()?;
    Some(rows[((SIDE / 2 * SIDE + SIDE / 2) * 4) as usize])
}

/// The ordinary picture never changes, whatever is in the gain map.
#[tear_pbt::test]
fn the_sdr_picture_stays(rgb: [u8; 3], light: Light) {
    let plain = page(vec![layer("box", &code(rgb), None)]);
    let bright = page(vec![layer("box", &code(rgb), Some(light.stops()))]);
    prop_assert_eq!(sdr(&plain), sdr(&bright));
    prop_assert_eq!(gain(&plain), None);
    prop_assert_eq!(gain(&bright), Some(headroom_level(light.stops())));
}

/// Children share the light of their parent, a cover hides it, and blending keeps it.
#[tear_pbt::test]
fn light_follows_the_layers(rgb: [u8; 3], light: Light, other: Light) {
    let level = headroom_level(light.stops());
    let mut parent = layer("parent", "#101010", Some(light.stops()));
    parent.children = vec!["child".into()];
    let child = layer("child", &code(rgb), Some(other.stops()));
    let mut nested = page(vec![parent]);
    nested.nodes.insert("child".into(), child);
    prop_assert_eq!(
        gain(&nested),
        Some(level.max(headroom_level(other.stops())))
    );

    let under = layer("under", "#FFFFFF", Some(light.stops()));
    let cover = layer("cover", &code(rgb), None);
    prop_assert_eq!(gain(&page(vec![under.clone(), cover.clone()])), None);

    let mut blended = cover.clone();
    blended.appearance.blend = ink_model::Blend::Multiply;
    prop_assert_eq!(gain(&page(vec![under.clone(), blended])), Some(level));

    let mut half = cover;
    half.opacity = 0.5;
    let mixed = gain(&page(vec![under, half])).unwrap_or(0);
    prop_assert!(mixed.abs_diff(level / 2) <= 2, "{mixed} of {level}");
}

fn decoded(jpeg: &[u8]) -> image::DynamicImage {
    image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).unwrap()
}

/// A bright JPEG starts with the picture it would be without the light, and its index says where
/// the gain map is. Other formats say that they leave the light out.
#[tear_pbt::test]
fn a_jpeg_holds_both_pictures(rgb: [u8; 3], light: Light) {
    let bright = resolve(&page(vec![layer("box", &code(rgb), Some(light.stops()))]));
    let plain = resolve(&page(vec![layer("box", &code(rgb), None)]));
    let file = picture(&bright, &[], ImageFormat::Jpeg, 1.).unwrap().bytes;
    let plain = picture(&plain, &[], ImageFormat::Jpeg, 1.).unwrap().bytes;
    prop_assert_eq!(decoded(&file).into_rgb8(), decoded(&plain).into_rgb8());
    prop_assert!(!plain.windows(4).any(|part| part == b"MPF\0"));

    let start = file.windows(4).position(|part| part == b"MPF\0").unwrap() + 4;
    let number = |at: usize| {
        let bytes = file[start + at..start + at + 4].try_into().unwrap();
        u32::from_be_bytes(bytes) as usize
    };
    // Two entries of 16 bytes, each a kind, a length and an offset from the byte order mark.
    let (first, length, second) = (number(54), number(70), start + number(74));
    prop_assert_eq!((first, first + length), (second, file.len()));
    prop_assert_eq!(&file[first - 2..first], &[0xFF, 0xD9]);
    prop_assert_eq!(&file[second..second + 2], &[0xFF, 0xD8]);
    let text = String::from_utf8_lossy(&file);
    let listed = format!("Item:Length=\"{length}\"");
    prop_assert!(text.contains(&listed));
    let map = decoded(&file[second..]).into_luma8();
    let middle = map.get_pixel(SIDE / 2, SIDE / 2).0[0];
    prop_assert!(middle.abs_diff(headroom_level(light.stops())) <= 3);

    let png = picture(&bright, &[], ImageFormat::Png, 1.).unwrap();
    prop_assert!(
        png.warnings
            .iter()
            .any(|warning| warning.contains("above white"))
    );
}

/// Stops outside the range are refused, and undo leaves no trace in the file.
#[tear_pbt::test]
fn light_can_be_undone(light: Light, past: Light) {
    let mut engine = Engine::new(page(vec![layer("box", "#FFFFFF", None)])).unwrap();
    let before = serde_json::to_value(&engine.document().nodes["box"]).unwrap();
    prop_assert!(before["appearance"].get("headroom").is_none());
    let mut set = |stops: Value| {
        let patch = json!({"appearance": {"headroom": stops}});
        let batch = Batch {
            author: "agent".into(),
            request_id: stops.to_string(),
            base_revision: engine.document().revision,
            label: "Change HDR brightness".into(),
            commands: vec![Command::Update {
                id: "box".into(),
                patch: patch.as_object().unwrap().clone(),
            }],
        };
        engine.apply(batch).is_ok()
    };
    prop_assert!(!set(json!(MAX_HEADROOM + past.stops())));
    prop_assert!(!set(json!(-past.stops())));
    prop_assert!(set(json!(light.stops())));
    engine.undo("agent", "undo", None, true).unwrap();
    let after = serde_json::to_value(&engine.document().nodes["box"]).unwrap();
    prop_assert_eq!(before, after);
}
