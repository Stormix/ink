//! Files that move show what the canvas plays, and Lottie keeps the author's keys.

use std::{io::Cursor, process::Command, time::Duration};

use ink_model::{Document, Fill, Kind, Node};
use ink_scene::{
    film::{Cancel, Film, FilmError, FilmFormat, FilmLimits, FilmOptions, ffmpeg, film, film_plan},
    resolve,
};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn paint(color: &str) -> Option<Fill> {
    Some(serde_json::from_value(json!({"type": "solid", "color": color})).unwrap())
}

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: &str) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: paint(color),
        ..Node::default()
    }
}

/// A screen with a shape that has motion.
fn screen(motion: Value) -> Document {
    let mut screen = layer("screen", Kind::Frame, [30., 20., 64., 48.], "#FFFFFF");
    screen.clip = true;
    screen.children = vec!["dot".into()];
    let mut dot = layer("dot", Kind::Rectangle, [8., 8., 16., 16.], "#CC3300");
    dot.design.motion = serde_json::from_value(motion).unwrap();
    Document {
        id: "board".into(),
        roots: vec!["screen".into()],
        nodes: [screen, dot]
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn options(format: FilmFormat, fps: u32) -> FilmOptions {
    FilmOptions {
        format,
        fps,
        ..FilmOptions::default()
    }
}

fn export(document: &Document, options: &FilmOptions) -> Result<Film, FilmError> {
    let scene = resolve(document);
    let limits = FilmLimits::default();
    let cancel = Cancel::default();
    film(
        document,
        &scene,
        &["screen"],
        options,
        &limits,
        &cancel,
        &|_, _| {},
    )
}

fn lottie(document: &Document, options: &FilmOptions) -> (Value, Vec<String>) {
    let made = export(document, options).unwrap();
    let movie = serde_json::from_slice(&made.file.read().unwrap()).unwrap();
    (movie, made.warnings)
}

/// Every layer of a Lottie file by name, also those in its compositions.
fn named<'a>(movie: &'a Value, name: &str) -> Vec<&'a Value> {
    let inside = movie["assets"].as_array().unwrap().iter();
    let lists = inside.filter_map(|asset| asset["layers"].as_array());
    let all = lists.chain(movie["layers"].as_array()).flatten();
    all.filter(|layer| layer["nm"] == name).collect()
}

fn bend(curve: [f64; 4], x: f64) -> f64 {
    let [x1, y1, x2, y2] = curve;
    let along = |a: f64, b: f64, t: f64| {
        3. * (1. - t).powi(2) * t * a + 3. * (1. - t) * t * t * b + t.powi(3)
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..50 {
        let middle = (low + high) / 2.;
        if along(x1, x2, middle) < x {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(y1, y2, (low + high) / 2.)
}

/// What a player shows for one number of a property.
fn shown(property: &Value, frame: f64, axis: usize) -> f64 {
    let pick = |value: &Value| {
        let list = value.as_array().and_then(|all| all.get(axis));
        list.unwrap_or(value).as_f64().unwrap()
    };
    if property["a"] == 0 {
        return pick(&property["k"]);
    }
    let keys = property["k"].as_array().unwrap();
    let time = |key: &Value| key["t"].as_f64().unwrap();
    let next = keys.partition_point(|key| time(key) <= frame);
    if next == 0 || next == keys.len() {
        return pick(&keys[next.saturating_sub(1).min(keys.len() - 1)]["s"]);
    }
    let (from, to) = (&keys[next - 1], &keys[next]);
    let part = (frame - time(from)) / (time(to) - time(from));
    let curve = [
        pick(&from["o"]["x"]),
        pick(&from["o"]["y"]),
        pick(&from["i"]["x"]),
        pick(&from["i"]["y"]),
    ];
    let along = bend(curve, part);
    pick(&from["s"]) + (pick(&to["s"]) - pick(&from["s"])) * along
}

fn easing(kind: u8) -> Value {
    match kind % 6 {
        0 => json!("linear"),
        1 => json!("ease_in"),
        2 => json!("ease_out"),
        3 => json!("ease_in_out"),
        4 => json!({"bezier": [0.3, -0.4, 0.2, 1.5]}),
        _ => json!({"spring": {"stiffness": 180, "damping": 14}}),
    }
}

/// On every frame, a Lottie player has the layer where the canvas has it.
#[tear_pbt::test]
fn lottie_follows_the_canvas(
    to: i8,
    turn: i8,
    ease: u8,
    direction: u8,
    delay: i8,
    relative: bool,
    times: u8,
) {
    let direction = ["normal", "reverse", "alternate"][usize::from(direction % 3)];
    let repeat = match times % 4 {
        0 => json!("forever"),
        times => json!(times),
    };
    let document = screen(json!({"drift": {
        "tracks": [
            {"property": "x", "relative": relative, "keys": [
                {"at": 0, "value": 0, "easing": easing(ease)}, {"at": 0.6, "value": to}, {"at": 1, "value": 4},
            ]},
            {"property": "rotation", "keys": [
                {"at": 0.2, "value": 0, "easing": easing(ease / 6)}, {"at": 1, "value": turn},
            ]},
            {"property": "scale", "keys": [
                {"at": 0, "value": 0.5}, {"at": 1, "value": 2, "easing": "ease_in"},
            ]},
        ],
        "ms": 500, "delay_ms": i32::from(delay) * 4, "repeat": repeat, "direction": direction,
    }}));
    let mut options = options(FilmFormat::Lottie, 30);
    options.duration_ms = Some(1_600.);
    let (movie, warnings) = lottie(&document, &options);
    prop_assert_eq!(warnings, Vec::<String>::new());
    prop_assert_eq!(&movie["op"], &json!(48));
    let place = &named(&movie, "dot")[0]["ks"];
    let rest = resolve(&document);
    for frame in 0..48 {
        let now = rest.at(f64::from(frame) * 1000. / 30.);
        let item = now.get("dot").unwrap();
        let middle = f64::from(item.local.x + item.local.width / 2.);
        let is_split = place["p"]["s"] == true;
        let across = if is_split {
            &place["p"]["x"]
        } else {
            &place["p"]
        };
        let at = shown(across, frame.into(), 0);
        // A jump may fall on either side of the frame it is on.
        let before = shown(across, f64::from(frame) - 0.001, 0);
        prop_assert!(
            (at - middle).abs() < 0.03 || (before - middle).abs() < 0.03,
            "frame {frame}: {at} is not {middle}"
        );
        let turned = f64::from(item.node.rotation);
        let near = [0., 0.001]
            .map(|early| (shown(&place["r"], f64::from(frame) - early, 0) - turned).abs() < 0.03);
        prop_assert!(
            near.contains(&true),
            "frame {frame} is not turned by {turned}"
        );
    }
}

/// Simple keys stay as few as the author made them, for places, colors and sizes.
#[tear_pbt::test]
fn lottie_keeps_keys(to: u8, red: u8, wide: u8) {
    let color = format!("#{red:02X}8040");
    let document = screen(json!({"change": {
        "tracks": [
            {"property": "x", "keys": [
                {"at": 0, "value": 8, "easing": "ease_out"}, {"at": 1, "value": f32::from(to) + 9.},
            ]},
            {"property": "fill", "keys": [
                {"at": 0, "value": "#000000", "easing": {"bezier": [0.4, 0, 0.2, 1]}},
                {"at": 1, "value": color},
            ]},
            {"property": "width", "keys": [
                {"at": 0, "value": 16}, {"at": 1, "value": f32::from(wide) + 17.},
            ]},
        ],
        "ms": 2000,
    }}));
    let (movie, warnings) = lottie(&document, &options(FilmFormat::Lottie, 60));
    prop_assert_eq!(warnings, Vec::<String>::new());
    let dot = named(&movie, "dot")[0];
    prop_assert_eq!(&dot["ty"], &json!(4));
    let parts = dot["shapes"][0]["it"].as_array().unwrap();
    let of = |kind: &str| parts.iter().find(|part| part["ty"] == kind).unwrap();
    let keys = |property: &Value| property["k"].as_array().unwrap().len();
    prop_assert!(keys(&of("rc")["s"]) <= 3);
    prop_assert!(keys(&of("fl")["c"]) <= 3);
    let end = shown(&of("fl")["c"], 200., 0);
    prop_assert!((end - f64::from(red) / 255.).abs() < 0.005);
    // The type comes first, because some players skip what is before it.
    let made = export(&document, &options(FilmFormat::Lottie, 60)).unwrap();
    let text = String::from_utf8(made.file.read().unwrap()).unwrap();
    prop_assert!(text.contains("{\"ty\":\"rc\"") && text.contains("{\"ty\":\"fl\""));
}

/// What Lottie can't draw becomes one image that still moves by its keys.
#[test]
fn lottie_moves_pictures() {
    let slide = json!({"slide": {
        "tracks": [{"property": "x", "keys": [{"at": 0, "value": 0}, {"at": 1, "value": 30}]}],
        "ms": 1000, "repeat": "forever",
    }});
    let mut document = screen(slide);
    let dot = document.nodes.get_mut("dot").unwrap();
    dot.appearance = serde_json::from_value(json!({"effects": [
        {"visible": true, "kind": {"type": "layer_blur", "radius": 6}},
    ]}))
    .unwrap();
    let (movie, warnings) = lottie(&document, &options(FilmFormat::Lottie, 30));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let pictures = movie["assets"].as_array().unwrap().iter();
    assert_eq!(pictures.filter(|asset| asset.get("p").is_some()).count(), 1);
    let place = &named(&movie, "dot")[0]["ks"];
    assert!(place["p"]["x"]["k"].as_array().unwrap().len() <= 3);
    assert!((shown(&place["p"]["x"], 15., 0) - 23.).abs() < 0.03);

    // A blur that changes needs an image for each step.
    let grow = json!({"grow": {"tracks": [{"property": "appearance.effects.0.kind.radius", "keys": [
        {"at": 0, "value": 0}, {"at": 1, "value": 8},
    ]}], "ms": 400}});
    let dot = document.nodes.get_mut("dot").unwrap();
    dot.design.motion = serde_json::from_value(grow).unwrap();
    let (movie, _) = lottie(&document, &options(FilmFormat::Lottie, 30));
    let pictures = movie["assets"].as_array().unwrap().iter();
    assert!(pictures.filter(|asset| asset.get("p").is_some()).count() > 6);
}

/// A GIF takes as long as it should, and each frame looks like the canvas at that time.
#[tear_pbt::test]
fn gif_shows_each_moment(fps: u8, to: i8, clear: bool, fade: bool) {
    let fps = u32::from(fps % 50) + 1;
    let property = if fade { "opacity" } else { "x" };
    let to = if fade { 0. } else { f32::from(to) / 4. };
    let mut document = screen(json!({"move": {
        "tracks": [{"property": property, "keys": [
            {"at": 0, "value": 1, "easing": "ease_in"}, {"at": 1, "value": to},
        ]}],
        "ms": 1000, "repeat": "forever", "direction": "alternate",
    }}));
    if clear {
        document.nodes.get_mut("screen").unwrap().fill = None;
    }
    let made = export(&document, &options(FilmFormat::Gif, fps)).unwrap();
    prop_assert_eq!(made.plan.frames, fps * 2);
    let mut reader = gif::DecodeOptions::new();
    reader.set_color_output(gif::ColorOutput::RGBA);
    let bytes = made.file.read().unwrap();
    let mut reader = reader.read_info(Cursor::new(bytes)).unwrap();
    prop_assert_eq!([reader.width(), reader.height()], [64, 48]);

    let rest = resolve(&document);
    let mut canvas = vec![[0u8; 4]; 64 * 48];
    let mut time = 0u32;
    while let Some(frame) = reader.read_next_frame().unwrap() {
        let place = |at: usize| {
            let (x, y) = (at % usize::from(frame.width), at / usize::from(frame.width));
            (usize::from(frame.top) + y) * 64 + usize::from(frame.left) + x
        };
        for (at, pixel) in frame.buffer.chunks_exact(4).enumerate() {
            if pixel[3] > 0 {
                canvas[place(at)] = pixel.try_into().unwrap();
            }
        }
        let number = (time * fps + 50) / 100;
        let now = rest.at(f64::from(number) * 1000. / f64::from(fps));
        let area = now.get("screen").unwrap().bounds;
        let wanted = ink_scene::raster(&document, &now, area, 1.).unwrap();
        for (own, wanted) in canvas.iter().zip(wanted.chunks_exact(4)) {
            prop_assert_eq!(own[3] > 0, wanted[3] >= 128);
            if own[3] > 0 {
                let near = own
                    .iter()
                    .zip(wanted)
                    .take(3)
                    .all(|(a, b)| a.abs_diff(*b) <= 12);
                prop_assert!(near, "{own:?} is not {wanted:?} at {time}");
            }
        }
        time += u32::from(frame.delay);
        if frame.dispose == gif::DisposalMethod::Background {
            let count = usize::from(frame.width) * usize::from(frame.height);
            (0..count).for_each(|at| canvas[place(at)] = [0; 4]);
        }
    }
    prop_assert_eq!(time, 200);
}

/// Loops end where all of them begin again, and motion that ends shows its last key.
#[tear_pbt::test]
fn lengths_follow_the_motion(first: u8, second: u8, times: u8) {
    let [first, second] = [first, second].map(|ms| (u64::from(ms % 20) + 1) * 100);
    let times = u64::from(times % 5) + 1;
    let slide = |property: &str, ms: u64, repeat: Value| {
        json!({"ms": ms, "repeat": repeat, "tracks": [
            {"property": property, "keys": [{"at": 0, "value": 0}, {"at": 1, "value": 9}]},
        ]})
    };
    let frames = |motion: Value| {
        let document = screen(motion);
        let scene = resolve(&document);
        let options = options(FilmFormat::Gif, 10);
        let plan = film_plan(&scene, &["screen"], &options, &FilmLimits::default());
        u64::from(plan.unwrap().frames)
    };
    let both = frames(json!({
        "a": slide("x", first, json!("forever")), "b": slide("y", second, json!("forever")),
    }));
    prop_assert_eq!((both * 100 % first, both * 100 % second), (0, 0));
    prop_assert_eq!(
        frames(json!({"a": slide("x", first, json!(times))})),
        first * times / 100 + 1
    );
}

/// An export that is too much, still or stopped says so, and draws no more than it has to.
#[test]
fn exports_have_limits() {
    let document = screen(json!({"a": {"ms": 60_000, "repeat": "forever", "tracks": [
        {"property": "x", "keys": [{"at": 0, "value": 0}, {"at": 1, "value": 9}]},
    ]}}));
    let scene = resolve(&document);
    let run = |options: &FilmOptions, limits: &FilmLimits, stop: u32| {
        let cancel = Cancel::default();
        let watch = |done: u32, _: u32| {
            if done >= stop {
                cancel.cancel();
            }
        };
        film(
            &document,
            &scene,
            &["screen"],
            options,
            limits,
            &cancel,
            &watch,
        )
        .map(|_| ())
    };
    let gif = options(FilmFormat::Gif, 50);
    let limits = FilmLimits::default();
    assert_eq!(run(&gif, &limits, 20), Err(FilmError::Cancelled));
    let few = FilmLimits {
        frames: 100,
        ..limits
    };
    let small = FilmLimits {
        pixels: 10_000,
        ..limits
    };
    let short = FilmLimits {
        bytes: 2_000,
        ..limits
    };
    let quick = FilmLimits {
        time: Duration::ZERO,
        ..limits
    };
    for limits in [few, small, short, quick] {
        let result = run(&gif, &limits, u32::MAX);
        assert!(matches!(result, Err(FilmError::TooLarge(_))), "{result:?}");
    }
    let still = screen(json!({}));
    let result = export(&still, &gif).map(|_| ());
    assert!(matches!(result, Err(FilmError::Failed(_))), "{result:?}");
}

/// Videos have every frame, at an even size, and show the canvas. Skipped without ffmpeg.
#[test]
fn videos_show_each_moment() {
    let Some(tool) = ffmpeg() else {
        eprintln!("ffmpeg is not installed, so MP4 and WebM were not checked");
        return;
    };
    let mut document = screen(json!({"slide": {
        "tracks": [{"property": "x", "keys": [{"at": 0, "value": 0}, {"at": 1, "value": 40}]}],
        "ms": 1000, "repeat": "forever",
    }}));
    document.nodes.get_mut("screen").unwrap().width = 63.;
    let scene = resolve(&document);
    for format in [FilmFormat::Mp4, FilmFormat::WebM] {
        let made = export(&document, &options(format, 20)).unwrap();
        assert_eq!((made.plan.width, made.plan.frames), (63, 20));
        let mut decode = Command::new(&tool);
        decode.args(["-v", "error", "-i"]).arg(made.file.path());
        decode.args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
        let output = decode.output().unwrap();
        let words = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{words}");
        assert_eq!(output.stdout.len(), 64 * 48 * 3 * 20, "{}", format.name());
        for (frame, rows) in output.stdout.chunks_exact(64 * 48 * 3).enumerate() {
            let now = scene.at(frame as f64 * 50.);
            let dot = now.get("dot").unwrap().bounds;
            // The middle of the shape, on a page that begins at 30, 20.
            let x = (dot.x + dot.width / 2. - 30.) as usize;
            let y = (dot.y + dot.height / 2. - 20.) as usize;
            if x + 4 > 63 {
                continue;
            }
            let at = (y * 64 + x) * 3;
            let near = [0xCC, 0x33, 0x00].iter().zip(&rows[at..at + 3]);
            assert!(
                near.clone().all(|(a, b)| u8::abs_diff(*a, *b) <= 16),
                "{} frame {frame} has {near:?}",
                format.name()
            );
        }
    }
}
