//! A screenshot of a running app is compared with the design at the same moment, pixel by pixel.

use std::io::Cursor;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{
    Batch, ColorSpace, DEFAULT_PAGE, Document, Kind, Node, Page, Term, Variable, VariableKind,
    set_design,
};
use ink_owner::{Library, Owner, Place, ready::Status};
use ink_review::handoff::{Target, report::Report};
use ink_scene::{
    ImageFormat, picture_on, resolve,
    screenshot::{Comparison, Patch, Problem, Settings, Shot, compare, compare_frozen, freeze},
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

#[tear_pbt::test]
fn frozen_and_live_comparisons_agree(ms: u16, double: bool, tolerance: u8, left: u8) {
    let document = screen(true);
    let scene = resolve(&document);
    let scale = if double { 2. } else { 1. };
    let left = u32::from(left % 12);
    let ms = ms % 800;
    let settings = Settings {
        scale: Some(scale),
        origin: Some([left, 3]),
        tolerance,
        ignore: vec![Patch {
            x: left,
            y: 3,
            width: 7,
            height: 5,
        }],
        ..at(ms)
    };
    let (reference, bytes) = freeze(&scene, "screen", &settings).unwrap();
    let later = pixels(&taken(&document, Some(f64::from(ms + 100)), scale));
    let mut phone = image::RgbaImage::new(left + later.width(), 3 + later.height());
    image::imageops::replace(&mut phone, &later, left.into(), 3);
    let shot = Shot::read(&png(&phone)).unwrap();
    let live = compare(&scene, "screen", &shot, &settings).unwrap();
    let frozen = compare_frozen(&reference, &bytes, &shot, &settings).unwrap();
    prop_assert_eq!(frozen.metrics.ignored_pixels, 35);
    prop_assert!(frozen.metrics.inexact_pixels > 0);
    prop_assert_eq!(frozen.metrics, live.metrics);
    prop_assert_eq!(frozen.regions, live.regions);
    prop_assert_eq!(frozen.heat, live.heat);
    prop_assert_eq!(frozen.design, live.design);
    prop_assert_eq!(frozen.app, live.app);
}

#[test]
fn a_proof_must_match_the_frozen_target_and_compare_pixels() {
    let mut document = screen(true);
    document
        .design
        .themes
        .insert("mode".into(), vec!["light".into(), "dark".into()]);
    document
        .nodes
        .get_mut("screen")
        .unwrap()
        .design
        .theme
        .insert("mode".into(), "dark".into());
    let settings = Settings {
        scale: Some(1.),
        ..at(250)
    };
    let (mut target, bytes) = Target::freeze(
        &document,
        &resolve(&document),
        DEFAULT_PAGE,
        "screen",
        "walk-v1".into(),
        settings,
    )
    .unwrap();
    let file = taken(&document, Some(250.), 1.);
    let made = check(&document, &file, &target.settings).unwrap();
    let report = Report::frozen(&target, &made);
    let report: Report = serde_json::from_slice(&serde_json::to_vec(&report).unwrap()).unwrap();
    let mut incomplete = serde_json::to_value(&report).unwrap();
    incomplete.as_object_mut().unwrap().remove("at_ms");
    assert!(serde_json::from_value::<Report>(incomplete).is_err());
    assert_eq!(report.version, 1);
    assert_eq!(report.theme["mode"], "dark");
    assert_eq!(report.at_ms, Some(250.));
    assert!(report.recompute(&target, &bytes, &file).unwrap().matches());
    assert!(report.recompute(&target, &[], &file).is_err());
    assert!(report.recompute(&target, &bytes, &[]).is_err());
    let rejected = |change: fn(&mut Report)| {
        let mut bad = report.clone();
        change(&mut bad);
        assert!(bad.recompute(&target, &bytes, &file).is_err());
    };
    rejected(|r| r.version += 1);
    rejected(|r| r.handoff_id = None);
    rejected(|r| r.handoff_id = Some("walk-v2".into()));
    rejected(|r| r.document.push('x'));
    rejected(|r| r.page.push('x'));
    rejected(|r| r.frame.push('x'));
    rejected(|r| r.revision += 1);
    rejected(|r| r.theme = [("mode".into(), "light".into())].into());
    rejected(|r| r.at_ms = Some(251.));
    rejected(|r| r.crop.x += 1.);
    rejected(|r| r.viewport = Some([61., 44.]));
    rejected(|r| r.space = Some(ColorSpace::DisplayP3));
    rejected(|r| r.partial = true);
    rejected(|r| r.scale = 2.);
    rejected(|r| r.metrics.compared_pixels = u64::MAX);
    rejected(|r| r.tolerance += 1);
    rejected(|r| r.background[0] = 0);
    rejected(|r| {
        r.ignore.push(Patch {
            width: 1,
            height: 1,
            ..Patch::default()
        })
    });

    target.settings.ignore = vec![Patch {
        x: 0,
        y: 0,
        width: SCREEN[0],
        height: SCREEN[1],
    }];
    // Even a report claiming a full match cannot verify a fully masked target.
    let skipped = Report::frozen(&target, &made);
    assert!(skipped.recompute(&target, &bytes, &file).is_err());
}

#[test]
fn only_the_current_handoff_can_verify_a_frame() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(&folder.path().join("library")).unwrap();
    let path = folder.path().join("walk.ink");
    let mut document = screen(false);
    let color = |hex: &str| Variable::new(VariableKind::Color, Term::Text(hex.into()));
    document
        .design
        .variables
        .insert("accent".into(), color("#C8553D"));
    let marker = document.nodes.get_mut("marker").unwrap();
    marker
        .design
        .bindings
        .insert("fill".into(), "accent".into());
    let owner = library.create(document.clone()).unwrap();
    owner.save_as(&path).unwrap();
    let mark = |owner: &Owner, revision| {
        owner.mark_ready(DEFAULT_PAGE, "screen", revision, Settings::default())
    };
    let first = mark(&owner, owner.revision()).unwrap();
    let id = &first.handoff_id;
    let status = |owner: &Owner| {
        let mut frames = owner.ready_frames(DEFAULT_PAGE).unwrap();
        assert_eq!(frames.len(), 1);
        frames.remove(0).status
    };
    assert_eq!(status(&owner), Status::Ready);
    let file = taken(&document, None, first.reference.scale);
    let matched = check(&document, &file, &first.settings).unwrap();
    assert!(matched.matches());
    let pass = Report::frozen(&first, &matched);
    assert!(owner.record_proof(&pass, &[]).is_err());
    assert!(owner.ready_proof(id).unwrap().is_none());

    // Send the passing report with a screenshot whose marker has the wrong inset.
    document.nodes.get_mut("marker").unwrap().x += 4.;
    let shifted = taken(&document, None, first.reference.scale);
    let failed = owner.record_proof(&pass, &shifted).unwrap();
    assert!(!failed.matches());
    assert!(failed.regions.iter().any(|r| r.node_id == "marker"));
    assert_eq!(status(&owner), Status::DifferencesFound);
    assert!(owner.record_proof(&pass, &file).unwrap().matches());
    drop(owner);

    let owner = library.open(&Place::File(path)).unwrap();
    assert_eq!(status(&owner), Status::Verified);
    assert!(owner.ready_proof(id).unwrap().unwrap().matches());
    owner
        .apply(Batch {
            author: "designer".into(),
            request_id: "change-accent".into(),
            label: "Change accent".into(),
            base_revision: owner.revision(),
            commands: vec![set_design(
                json!({"variables": {"accent": color("#314159")}}),
            )],
        })
        .unwrap();
    assert_eq!(status(&owner), Status::DesignChanged);
    assert!(mark(&owner, first.revision).is_err());
    let next = mark(&owner, owner.revision()).unwrap();
    assert_ne!(next.handoff_id, *id);
    assert!(owner.record_proof(&pass, &file).unwrap().matches());
    assert_eq!(status(&owner), Status::Ready);
    assert!(owner.ready_proof(&next.handoff_id).unwrap().is_none());
    let history = owner.ready_history(DEFAULT_PAGE, "screen").unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(&history[0].target.handoff_id, id);
    assert!(!history[0].active && history[1].active);
    assert_eq!(history[1].target.handoff_id, next.handoff_id);
}

#[test]
fn ready_order_and_history_belong_to_one_file_and_page() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(&folder.path().join("library")).unwrap();
    let path = folder.path().join("original.ink");
    let mut document = screen(false);
    document.pages.push(Page {
        id: "other".into(),
        name: "Other".into(),
    });
    for (id, page) in [("another", DEFAULT_PAGE), ("elsewhere", "other")] {
        let mut frame = layer(id, Kind::Frame, [120., 20., 60., 44.], "#FFFFFF");
        frame.page_id = page.into();
        document.roots.push(id.into());
        document.nodes.insert(id.into(), frame);
    }
    let owner = library.create(document).unwrap();
    owner.save_as(&path).unwrap();
    let mark = |page, frame| {
        owner
            .mark_ready(page, frame, owner.revision(), Settings::default())
            .unwrap()
    };
    let first = mark(DEFAULT_PAGE, "screen");
    mark("other", "elsewhere");
    mark(DEFAULT_PAGE, "another");
    let frames = |owner: &Owner| {
        owner
            .ready_frames(DEFAULT_PAGE)
            .unwrap()
            .into_iter()
            .map(|r| r.target.frame.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(frames(&owner), ["screen", "another"]);
    owner.unmark_ready(&first.handoff_id).unwrap();
    let copy = owner.save_copy(folder.path(), "copy").unwrap();
    owner.save_as(&folder.path().join("new.ink")).unwrap();
    let copy = library.open(&Place::File(copy.path)).unwrap();
    for independent in [&owner, &copy] {
        assert!(frames(independent).is_empty());
        assert!(
            independent
                .ready_history(DEFAULT_PAGE, "screen")
                .unwrap()
                .is_empty()
        );
    }
    let original = library.open(&Place::File(path)).unwrap();
    assert_eq!(frames(&original), ["another"]);
    let history = original.ready_history(DEFAULT_PAGE, "screen").unwrap();
    assert_eq!(history.len(), 1);
    assert!(!history[0].active);
    assert_eq!(history[0].target.handoff_id, first.handoff_id);
}
