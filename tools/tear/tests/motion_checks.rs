//! Checks over time find what a scene is known to have, at the right moment and on the right layer,
//! and say what they left out.

use std::time::Duration;

use ink_model::{Document, Fill, Kind, Node};
use ink_owner::Owner;
use ink_scene::{
    film::{
        Cancel, FilmError,
        checks::{
            CheckLimits, CheckOptions, Issue, Level, Measured, Report, check_motion, contrast_ratio,
        },
    },
    resolve,
};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[path = "support/budget.rs"]
mod budget;
#[path = "motion_checks/repair.rs"]
mod repair;

const SCREEN: [f32; 4] = [40., 30., 640., 480.];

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

fn words(color: &str) -> Node {
    Node {
        text: "HELLO THERE".into(),
        font_size: 40.,
        ..layer("words", Kind::Text, [40., 40., 400., 60.], color)
    }
}

fn animate(node: &mut Node, motion: Value) {
    node.design.motion = serde_json::from_value(json!({ "play": motion })).unwrap();
}

/// A clipped screen with layers from back to front.
fn page(color: &str, layers: Vec<Node>) -> Document {
    let mut screen = layer("screen", Kind::Frame, SCREEN, color);
    screen.clip = true;
    screen.children = layers.iter().map(|node| node.id.clone()).collect();
    let nodes = layers.into_iter().chain([screen]);
    Document {
        id: "board".into(),
        roots: vec!["screen".into()],
        nodes: nodes.map(|node| (node.id.clone(), node)).collect(),
        ..Document::default()
    }
}

fn check(document: &Document, options: &CheckOptions) -> Report {
    check_with(
        document,
        options,
        &CheckLimits::default(),
        &Cancel::default(),
    )
    .unwrap()
}

fn check_with(
    document: &Document,
    options: &CheckOptions,
    limits: &CheckLimits,
    cancel: &Cancel,
) -> Result<Report, FilmError> {
    let scene = resolve(document);
    check_motion(document, &scene, &[], options, limits, cancel, &|_, _| {})
}

fn only(check: &str) -> CheckOptions {
    CheckOptions {
        contrast: check == "contrast",
        flashing: check == "flashing",
        reduced_motion: check == "reduced_motion",
        ..CheckOptions::default()
    }
}

fn rgb(color: &str) -> [u8; 3] {
    [1, 3, 5].map(|at| u8::from_str_radix(&color[at..at + 2], 16).unwrap())
}

fn gray(value: u8) -> String {
    format!("#{value:02X}{value:02X}{value:02X}")
}

/// On and off this many times a second, for good.
fn blink(per_second: u8) -> Value {
    json!({
        "tracks": [{ "property": "opacity", "keys": [
            { "at": 0, "value": 0 }, { "at": 0.5, "value": 0 },
            { "at": 0.5, "value": 1 }, { "at": 1, "value": 1 },
        ] }],
        "ms": 1000. / f64::from(per_second), "repeat": "forever",
    })
}

/// Text is compared with the background of the moment that is asked for.
#[tear_pbt::test]
fn contrast_follows_the_background(from: u8, to: u8, ink: u8, moment: u8) {
    let ms = f64::from(moment) * 4.;
    let mut document = page(&gray(from), vec![words(&gray(ink))]);
    animate(
        document.nodes.get_mut("screen").unwrap(),
        json!({ "ms": 1024, "tracks": [{ "property": "fill", "keys": [
            { "at": 0, "value": gray(from) }, { "at": 1, "value": gray(to) },
        ] }] }),
    );
    let now = resolve(&document).at(ms);
    let Some(Fill::Solid { color }) = &now.get("screen").unwrap().node.fill else {
        panic!("the background is not a color");
    };
    let expected = contrast_ratio(rgb(&gray(ink)), rgb(color));
    let options = CheckOptions {
        at_ms: vec![ms],
        level: Level::Aaa,
        ..only("contrast")
    };
    let report = check(&document, &options);
    prop_assert_eq!(&report.contrast_at, &vec![ms]);
    prop_assert_eq!(report.texts, 1);
    // Text this large needs 4.5 for AAA.
    assume!((expected - 4.5).abs() > 0.3);
    prop_assert_eq!(report.findings.len(), usize::from(expected < 4.5));
    for found in &report.findings {
        let Measured::Contrast { ratio, needed, .. } = found.measured else {
            panic!("{found:?}");
        };
        prop_assert!((ratio - expected).abs() < 0.25, "{ratio} is not {expected}");
        prop_assert_eq!(needed, 4.5);
        prop_assert_eq!(found.worst_ms, ms);
        prop_assert_eq!(&found.layers[0].id, "words");
        prop_assert!(found.layers.iter().any(|layer| layer.id == "screen"));
    }
}

#[tear_pbt::test]
fn lint_uses_rendered_text_contrast(shade: u8) {
    let color = gray(shade);
    let doc = page(&color, vec![words(&color)]);
    let report = ink_review::lint::check(&doc, &["words".into()], &[]);
    let found = report
        .findings
        .iter()
        .find(|f| f.rule == "contrast.low")
        .unwrap();
    prop_assert_eq!(found.id.as_str(), "words");
    prop_assert!((found.magnitude - 2.).abs() < 0.1);
    prop_assert!(
        report
            .coverage
            .iter()
            .any(|c| c.check == "contrast.low" && c.skipped.is_none())
    );
}

/// Text in the color of its background is found, and text that something covers is not.
#[tear_pbt::test]
fn covered_text_is_not_low(shade: u8, covered: bool) {
    let color = gray(shade);
    let mut layers = vec![words(&color)];
    if covered {
        layers.push(layer(
            "cover",
            Kind::Rectangle,
            [0., 0., 640., 200.],
            "#3355AA",
        ));
    }
    let report = check(&page(&color, layers), &only("contrast"));
    prop_assert!(!report.moves);
    prop_assert_eq!(report.findings.len(), usize::from(!covered));
    if let Some(found) = report.findings.first() {
        prop_assert_eq!(found.issue, Issue::LowContrast);
        let Measured::Contrast { ratio, .. } = found.measured else {
            panic!("{found:?}");
        };
        prop_assert!(ratio < 1.05);
    }
}

/// Text on a card that tilts is compared with what it is on where the card shows, and only that is
/// named.
#[tear_pbt::test]
fn tilted_text_is_measured_where_it_shows(
    turns: (u8, u8),
    ink: u8,
    under: u8,
    on_band: bool,
    leans: bool,
) {
    let degrees = |turn: u8| f32::from(turn % 121) - 60.;
    let tilt = |x: f32, y: f32| {
        json!({ "ms": 1000, "tracks": [
            { "property": "tilt.x", "keys": [{ "at": 0, "value": x }, { "at": 1, "value": x }] },
            { "property": "tilt.y", "keys": [{ "at": 0, "value": -y }, { "at": 1, "value": y }] },
        ] })
    };
    // What the text is not on has its color, so reading the wrong place finds no contrast.
    let (card, band) = if on_band { (ink, under) } else { (under, ink) };
    let mut card = layer("card", Kind::Frame, [80., 60., 480., 320.], &gray(card));
    let band = layer("band", Kind::Rectangle, [0., 200., 480., 100.], &gray(band));
    let mut words = words(&gray(ink));
    words.y = if on_band { 220. } else { 40. };
    if leans {
        animate(&mut words, tilt(20., 15.));
    }
    animate(&mut card, tilt(degrees(turns.0), degrees(turns.1)));
    card.children = vec!["band".into(), "words".into()];
    let mut document = page(&gray(ink), vec![card]);
    for node in [band, words] {
        document.nodes.insert(node.id.clone(), node);
    }
    let expected = contrast_ratio(rgb(&gray(ink)), rgb(&gray(under)));
    assume!((expected - 3.).abs() > 0.3);
    let options = CheckOptions {
        at_ms: vec![0., 1000.],
        ..only("contrast")
    };
    let report = check(&document, &options);
    prop_assert_eq!(report.texts, 1);
    prop_assert_eq!(report.findings.len(), usize::from(expected < 3.));
    for found in &report.findings {
        let Measured::Contrast { ratio, .. } = found.measured else {
            panic!("{found:?}");
        };
        prop_assert!((ratio - expected).abs() < 0.25, "{ratio} is not {expected}");
        let names: Vec<_> = found.layers.iter().map(|layer| layer.id.as_str()).collect();
        let named = if on_band {
            vec!["words", "band", "card"]
        } else {
            vec!["words", "card"]
        };
        prop_assert_eq!(names, named);
    }
}

/// More than three flashes in a second count, by how much of the window they cover, and only the
/// layer that flashes is named.
#[tear_pbt::test]
fn flashes_are_counted() {
    budget::check(
        (
            u8::arbitrary(),
            u8::arbitrary(),
            u8::arbitrary(),
            bool::arbitrary(),
        ),
        check_flashes,
    );
}

fn check_flashes((rate, wide, tall, bright): (u8, u8, u8, bool)) {
    let rate = rate % 10 + 1;
    let size = [f32::from(wide) + 100., f32::from(tall) + 60.];
    let share = size[0].min(341.) * size[1].min(256.) / (341. * 256.);
    assume!((share - 0.25).abs() > 0.04);
    let mut flash = layer(
        "flash",
        Kind::Rectangle,
        [60., 60., size[0], size[1]],
        "#FFFFFF",
    );
    animate(&mut flash, blink(rate));
    let mut drift = layer("drift", Kind::Rectangle, [70., 70., 30., 30.], "#777777");
    animate(
        &mut drift,
        json!({ "ms": 4000, "repeat": "forever", "direction": "alternate", "tracks": [
            { "property": "x", "keys": [{ "at": 0, "value": 70 }, { "at": 1, "value": 90 }] },
        ] }),
    );
    // Between white and nearly white, the darker side is too bright to count.
    let under = if bright { "#F2F2F2" } else { "#101010" };
    let mut options = only("flashing");
    options.duration_ms = Some(2_000.);
    let report = check(&page(under, vec![flash, drift]), &options);
    prop_assert_eq!(report.flash_fps, 60);
    prop_assert_eq!(report.findings.len(), usize::from(rate > 3 && !bright));
    for found in &report.findings {
        let Measured::Flashes {
            count, share: got, ..
        } = found.measured
        else {
            panic!("{found:?}");
        };
        prop_assert_eq!(found.issue, Issue::Flashes);
        prop_assert!(count.abs_diff(rate.into()) <= 1, "{count} is not {rate}");
        prop_assert!((got - share).abs() < 0.04, "{got} is not {share}");
        prop_assert_eq!(found.is_warning, share > 0.25);
        let names: Vec<_> = found.layers.iter().map(|layer| layer.id.as_str()).collect();
        prop_assert_eq!(names, vec!["flash"]);
        prop_assert!(found.from_ms <= found.worst_ms && found.worst_ms <= found.to_ms);
    }
}

/// Motion that runs for more than five seconds is found, and text that only motion brings in.
#[tear_pbt::test]
fn lasting_and_missing_layers_are_found(ms: u8, times: u8, forever: bool, faded: bool) {
    let ms = (u32::from(ms) + 1) * 20;
    let times = u32::from(times % 6) + 1;
    let mut words = words("#111111");
    words.opacity = if faded { 0. } else { 1. };
    animate(
        &mut words,
        json!({ "ms": 400, "tracks": [{ "property": "opacity", "keys": [
            { "at": 0, "value": 0 }, { "at": 1, "value": 1 },
        ] }] }),
    );
    let mut dot = layer("dot", Kind::Rectangle, [300., 300., 20., 20.], "#CC3300");
    let repeat = if forever {
        json!("forever")
    } else {
        json!(times)
    };
    animate(
        &mut dot,
        json!({ "ms": ms, "repeat": repeat, "tracks": [
            { "property": "x", "keys": [{ "at": 0, "value": 300 }, { "at": 1, "value": 320 }] },
        ] }),
    );
    let mut options = only("reduced_motion");
    options.duration_ms = Some(1_000.);
    let report = check(&page("#FFFFFF", vec![words, dot]), &options);
    let lasts = forever || ms * times > 5_000;
    let has = |issue: Issue, id: &str| {
        let mut all = report.findings.iter();
        all.any(|found| found.issue == issue && found.layers.iter().any(|layer| layer.id == id))
    };
    prop_assert_eq!(has(Issue::KeepsMoving, "dot"), lasts);
    prop_assert_eq!(has(Issue::HiddenAtRest, "words"), faded);
    prop_assert!(!has(Issue::KeepsMoving, "words"));
    prop_assert_eq!(
        report.findings.len(),
        usize::from(lasts) + usize::from(faded)
    );
}

/// A check that runs out of room or time answers with what it has, and says so.
#[tear_pbt::test]
fn limits_are_told(texts: u8, no_time: bool) {
    let count = usize::from(texts % 4) + 1;
    let layers = (0..count).map(|index| Node {
        id: format!("words-{index}"),
        y: 60. * index as f32,
        ..words("#FFFFFF")
    });
    let mut layers: Vec<_> = layers.collect();
    let mut flash = layer("flash", Kind::Rectangle, [0., 300., 640., 180.], "#000000");
    animate(&mut flash, blink(8));
    layers.push(flash);
    let document = page("#FFFFFF", layers);
    let limits = CheckLimits {
        texts: 2,
        time: Duration::from_secs(if no_time { 0 } else { 120 }),
        ..CheckLimits::default()
    };
    let options = CheckOptions::default();
    let report = check_with(&document, &options, &limits, &Cancel::default()).unwrap();
    if no_time {
        prop_assert!(report.texts == 0 && report.flash_frames == 0);
        prop_assert!(report.skipped.len() >= 2, "{:?}", report.skipped);
    } else {
        prop_assert_eq!(report.texts, count.min(2));
        prop_assert_eq!(report.skipped.len(), usize::from(count > 2));
        prop_assert!(
            report
                .findings
                .iter()
                .any(|found| found.issue == Issue::Flashes)
        );
    }
    let cancel = Cancel::default();
    cancel.cancel();
    let stopped = check_with(&document, &options, &limits, &cancel);
    prop_assert_eq!(stopped.unwrap_err(), FilmError::Cancelled);
    for wrong in [
        CheckOptions {
            fps: Some(5),
            ..options.clone()
        },
        CheckOptions {
            at_ms: vec![-1.],
            ..options.clone()
        },
        CheckOptions {
            duration_ms: Some(0.),
            ..options.clone()
        },
    ] {
        let refused = check_with(&document, &wrong, &limits, &Cancel::default());
        prop_assert!(matches!(refused, Err(FilmError::Failed(_))));
    }
}

/// An agent gets the same findings without changing the design.
#[tear_pbt::test(runs = 6)]
fn agents_can_check() {
    budget::check(u8::arbitrary(), check_agent_report);
}

fn check_agent_report(rate: u8) {
    let rate = rate % 6 + 1;
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let group = format!(
        "tear-checks-{}-{}",
        std::process::id(),
        name.trim_start_matches('.')
    );
    let mut flash = layer("flash", Kind::Rectangle, [0., 0., 640., 480.], "#FFFFFF");
    animate(&mut flash, blink(rate));
    let owner = Owner::new(page("#000000", vec![flash])).unwrap();
    let server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();
    let before = owner.revision();
    let ask = |extra: Value| {
        let mut request = json!({ "document_id": "board", "node_ids": ["screen"] });
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        agent.call("check_motion", request)
    };
    let report = ask(json!({ "checks": ["flashing"], "duration_ms": 1500 })).unwrap();
    let findings = report["findings"].as_array().unwrap();
    prop_assert_eq!(findings.len(), usize::from(rate > 3));
    for found in findings {
        prop_assert_eq!(&found["severity"], &json!("warning"));
        prop_assert_eq!(&found["layers"][0]["id"], &json!("flash"));
        prop_assert!(found["worst_ms"].is_number());
    }
    prop_assert!(report["about"].as_str().unwrap().contains("can miss"));
    prop_assert!(ask(json!({ "fps": 5 })).is_err());
    prop_assert!(ask(json!({ "node_ids": ["nothing"] })).is_err());
    prop_assert_eq!(owner.revision(), before);
    drop(agent);
    drop(server);
}

#[tear_pbt::test]
fn numbered_motion_uses_the_shared_crop(at: u8, doubled: bool) {
    use ink_review::capture::{marks, pick};
    let mut target = layer("button", Kind::Rectangle, [10., 20., 32., 24.], "#0066FF");
    animate(
        &mut target,
        json!({"ms":1000,"tracks":[
            {"property":"x","keys":[{"at":0,"value":10},{"at":1,"value":210}]}
        ]}),
    );
    let doc = page("#FFFFFF", vec![target]);
    let rest = resolve(&doc);
    let crop = rest.get("screen").unwrap().bounds;
    let moment = rest.at(f64::from(at) * 3.);
    let scale = if doubled { 2. } else { 1. };
    let legend = marks(&moment, Some("screen"), crop, scale);
    let button = &legend.marks[1];
    prop_assert_eq!(button.id.as_str(), "button");
    let world = moment.get("button").unwrap().bounds;
    prop_assert!((button.bounds.x - (world.x - crop.x) * scale).abs() < 0.001);
    let pixel = ink_model::Point {
        x: button.bounds.x + 5.,
        y: button.bounds.y + 5.,
    };
    let top = pick(&moment, Some("screen"), crop, scale, pixel)
        .unwrap()
        .next()
        .unwrap();
    prop_assert_eq!(top.node.id.as_str(), "button");
    prop_assert_eq!(rest.get("button").unwrap().local.x, 10.);
}
