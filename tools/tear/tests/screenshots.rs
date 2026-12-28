//! A screenshot of a running app is compared with the design at the same moment, pixel by pixel.

use std::io::Cursor;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{ColorSpace, Document, Kind, Node};
use ink_owner::Owner;
use ink_scene::{
    ImageFormat, picture_on, resolve,
    screenshot::{Comparison, Patch, Problem, Settings, Shot, compare},
};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SCREEN: [u32; 2] = [60, 44];

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: &str) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: Some(serde_json::from_value(json!({"type": "solid", "color": color})).unwrap()),
        ..Node::default()
    }
}

/// A screen off the origin with a shape that crosses it in a second.
fn screen(motion: bool) -> Document {
    let [width, height] = SCREEN.map(|side| side as f32);
    let mut screen = layer("screen", Kind::Frame, [30., 20., width, height], "#F4EFE6");
    screen.clip = true;
    screen.children = vec!["marker".into()];
    let mut marker = layer("marker", Kind::Ellipse, [4., 16., 12., 12.], "#C8553D");
    if motion {
        marker.design.motion = serde_json::from_value(json!({"walk": {"ms": 1000, "tracks": [
            {"property": "x", "keys": [{"at": 0, "value": 4}, {"at": 1, "value": 44}]},
        ]}}))
        .unwrap();
    }
    Document {
        id: "walk".into(),
        roots: vec!["screen".into()],
        nodes: [screen, marker]
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

/// What an app that draws exactly like Ink would show.
fn taken(document: &Document, at_ms: Option<f64>, scale: f32) -> Vec<u8> {
    let scene = resolve(document);
    let scene = at_ms.map_or(scene.clone(), |ms| scene.at(ms));
    let white = Some([255; 3]);
    picture_on(&scene, &["screen"], ImageFormat::Png, scale, white)
        .unwrap()
        .bytes
}

fn pixels(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory(png).unwrap().into_rgba8()
}

fn png(picture: &image::RgbaImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn check(document: &Document, file: &[u8], settings: &Settings) -> Result<Comparison, Problem> {
    let shot = Shot::read(file).unwrap();
    compare(&resolve(document), "screen", &shot, settings)
}

fn at(ms: u16) -> Settings {
    Settings {
        at_ms: Some(f64::from(ms)),
        ..Settings::default()
    }
}

/// The same moment and scale give no difference at all, and the same bytes every time.
#[tear_pbt::test]
fn the_same_moment_matches(ms: u16, step: u8) {
    let document = screen(true);
    let scale = 0.5 + f32::from(step % 23) * 0.125;
    let file = taken(&document, Some(ms.into()), scale);
    let settings = Settings {
        scale: Some(scale),
        ..at(ms)
    };
    let made = check(&document, &file, &settings).unwrap();
    prop_assert!(made.matches());
    prop_assert_eq!(made.metrics.inexact_pixels, 0);
    prop_assert_eq!((made.metrics.largest, made.metrics.mean), (0, 0.));
    prop_assert!(made.regions.is_empty() && made.heat.iter().all(|value| *value == 0));
    let again = check(&document, &file, &settings).unwrap();
    prop_assert_eq!((again.design, again.app), (made.design, made.app));
}

/// A phone's scale follows from the width of its screenshot.
#[tear_pbt::test]
fn the_scale_follows_the_width(double: bool, ms: u16) {
    let document = screen(true);
    let scale = if double { 2. } else { 3. };
    let file = taken(&document, Some(ms.into()), scale);
    let made = check(&document, &file, &at(ms)).unwrap();
    prop_assert_eq!(made.scale, scale);
    prop_assert!(made.matches());
}

/// Another moment is not close enough, and the shape that moved is named.
#[tear_pbt::test]
fn another_moment_differs(ms: u16, later: u8) {
    let document = screen(true);
    let ms = ms % 800;
    let later = ms + 50 + u16::from(later % 150);
    let file = taken(&document, Some(later.into()), 3.);
    let made = check(&document, &file, &at(ms)).unwrap();
    prop_assert!(!made.matches());
    let counted: u64 = made
        .regions
        .iter()
        .map(|region| region.different_pixels)
        .sum();
    prop_assert_eq!(counted, made.metrics.different_pixels);
    prop_assert!(made.regions.iter().any(|region| region.node_id == "marker"));
}

/// One pixel that is off is counted, placed and drawn, unless the tolerance allows it.
#[tear_pbt::test]
fn one_pixel_is_found(x: u8, y: u8, channel: u8, off: u8, tolerance: u8) {
    let document = screen(false);
    let mut picture = pixels(&taken(&document, None, 1.));
    let (x, y) = (u32::from(x) % SCREEN[0], u32::from(y) % SCREEN[1]);
    let pixel = picture.get_pixel_mut(x, y);
    let value = &mut pixel.0[usize::from(channel % 3)];
    let old = *value;
    *value = old.wrapping_add(off.max(1));
    let off = value.abs_diff(old);
    let settings = Settings {
        tolerance,
        ..Settings::default()
    };
    let made = check(&document, &png(&picture), &settings).unwrap();
    let metrics = made.metrics;
    prop_assert_eq!((metrics.inexact_pixels, metrics.largest), (1, off));
    prop_assert_eq!(made.matches(), off <= tolerance);
    let spot = Patch {
        x,
        y,
        width: 1,
        height: 1,
    };
    let found: Vec<_> = made.regions.iter().map(|region| region.area).collect();
    prop_assert_eq!(found, if off > tolerance { vec![spot] } else { vec![] });
    let index = (y * SCREEN[0] + x) as usize;
    for (at, heat) in made.heat.chunks_exact(4).enumerate() {
        prop_assert_eq!(heat[3] > 0, at == index);
    }
    let mean = f64::from(off) / f64::from(SCREEN[0] * SCREEN[1] * 3);
    prop_assert!((metrics.mean - mean).abs() < 1e-9);

    let hidden = Settings {
        ignore: vec![spot],
        ..Settings::default()
    };
    let made = check(&document, &png(&picture), &hidden).unwrap();
    prop_assert!(made.matches());
    prop_assert_eq!(made.metrics.ignored_pixels, 1);
}

/// A size that is off by a pixel is refused, not stretched. A place in a larger picture is not.
#[tear_pbt::test]
fn sizes_are_exact(left: u8, top: u8, right: u8, bottom: u8) {
    let document = screen(false);
    let own = pixels(&taken(&document, None, 2.));
    let [left, top, right, bottom] = [left, top, right, bottom].map(|side| u32::from(side % 40));
    let (width, height) = (own.width() + left + right, own.height() + top + bottom);
    let mut phone = image::RgbaImage::from_pixel(width, height, image::Rgba([9, 9, 9, 255]));
    image::imageops::replace(&mut phone, &own, left.into(), top.into());
    let phone = png(&phone);
    let whole = Settings {
        scale: Some(2.),
        ..Settings::default()
    };
    let result = check(&document, &phone, &whole);
    if left + right + top + bottom == 0 {
        prop_assert!(result.unwrap().matches());
    } else {
        let size = Problem::Size {
            screenshot: [width, height],
            design: [own.width(), own.height()],
            scale: 2.,
            origin: None,
        };
        prop_assert_eq!(result.unwrap_err(), size);
    }
    let placed = |x, y| Settings {
        origin: Some([x, y]),
        ..whole.clone()
    };
    prop_assert!(
        check(&document, &phone, &placed(left, top))
            .unwrap()
            .matches()
    );
    let outside = check(&document, &phone, &placed(left + right + 1, top));
    let is_refused = matches!(outside, Err(Problem::Size { .. }));
    prop_assert!(is_refused);
    let far = check(&document, &phone, &placed(u32::MAX, top));
    let is_refused = matches!(far, Err(Problem::Size { .. }));
    prop_assert!(is_refused);
}

/// Without a time, a layer that moves could be at any moment.
#[test]
fn motion_needs_a_moment() {
    let still = screen(false);
    let file = taken(&still, None, 1.);
    assert!(
        check(&still, &file, &Settings::default())
            .unwrap()
            .matches()
    );
    let result = check(&screen(true), &file, &Settings::default());
    assert_eq!(result.unwrap_err(), Problem::NoMoment);
    let placed = Settings {
        origin: Some([0, 0]),
        ..Settings::default()
    };
    assert!(matches!(
        check(&still, &file, &placed),
        Err(Problem::Other(_))
    ));
    assert!(Shot::read(b"not a picture").is_err());
}

/// Phones save Display P3. An sRGB design reads it back to within a rounding step, and a P3 design
/// is compared without leaving P3.
#[test]
fn display_p3_is_understood() {
    let mut wide = screen(false);
    for node in wide.nodes.values_mut() {
        node.appearance.color_space = Some(ColorSpace::DisplayP3);
    }
    let file = taken(&wide, None, 2.);
    let made = check(&wide, &file, &Settings::default()).unwrap();
    assert!(
        made.matches() && made.warnings.is_empty(),
        "{:?}",
        made.warnings
    );

    let mut grey = screen(false);
    let mut wide_grey = screen(false);
    for document in [&mut grey, &mut wide_grey] {
        for node in document.nodes.values_mut() {
            node.fill =
                Some(serde_json::from_value(json!({"type": "solid", "color": "#808080"})).unwrap());
        }
    }
    for node in wide_grey.nodes.values_mut() {
        node.appearance.color_space = Some(ColorSpace::DisplayP3);
    }
    let near = Settings {
        tolerance: 1,
        ..Settings::default()
    };
    let made = check(&grey, &taken(&wide_grey, None, 2.), &near).unwrap();
    assert!(made.matches(), "{:?}", made.metrics);
    assert_eq!(made.warnings.len(), 1);
}

/// Agents get numbers, and pictures only when they ask. A file name needs a shared folder.
#[test]
fn agents_compare_without_pictures() {
    let mut document = screen(true);
    document.id = Document::default().id;
    let id = document.id.clone();
    let group = format!("tear-shot-{}", std::process::id());
    let file = taken(&document, Some(500.), 3.);
    let owner = Owner::new(document).unwrap();
    let before = owner.revision();
    let _server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();
    let call = |fields: Value| {
        let mut arguments = json!({ "document_id": id, "node_id": "screen" });
        for (name, value) in fields.as_object().unwrap() {
            arguments[name] = value.clone();
        }
        agent.call("compare_screenshot", arguments)
    };
    let data = STANDARD.encode(&file);
    let made = call(json!({ "data": data, "at_ms": 500 })).unwrap();
    assert_eq!(made["matches"], true, "{made}");
    assert_eq!(made["at_ms"].as_f64(), Some(500.));
    assert_eq!(
        (&made["width"], &made["height"]),
        (&json!(180), &json!(132))
    );
    assert!(made.get("captures").is_none());

    let made = call(json!({ "data": data, "at_ms": 0, "pictures": true })).unwrap();
    assert_eq!(made["matches"], false);
    assert_eq!(made["captures"].as_array().unwrap().len(), 4);

    let code = |fields: Value| call(fields).unwrap_err()["code"].clone();
    assert_eq!(code(json!({ "data": data })), "time_required");
    assert_eq!(
        code(json!({ "data": data, "at_ms": 0, "scale": 2 })),
        "size_mismatch"
    );
    assert_eq!(code(json!({ "at_ms": 0 })), "invalid_params");
    assert_eq!(
        code(json!({ "file": "phone.png", "at_ms": 0 })),
        "not_allowed"
    );
    assert_eq!(owner.revision(), before);
}
