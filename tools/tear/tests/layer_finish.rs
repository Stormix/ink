//! Colour adjustments, fades and dissolves of a finished layer.

use ink_model::{Appearance, Document, Kind, Node, Rect};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SIDE: usize = 48;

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

fn document(nodes: Vec<Node>, roots: &[&str]) -> Document {
    Document {
        id: "board".into(),
        roots: roots.iter().map(|id| (*id).to_owned()).collect(),
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn look(value: Value) -> Appearance {
    serde_json::from_value(value).unwrap()
}

/// One square that fills the picture.
fn square(color: &str, appearance: Value) -> Document {
    let side = SIDE as f32;
    let mut square = layer("square", Kind::Rectangle, [0., 0., side, side], color);
    square.appearance = look(appearance);
    document(vec![square], &["square"])
}

fn pixels(document: &Document, scene: &Scene, [x, y]: [f32; 2], scale: f32) -> Vec<[u8; 4]> {
    let view = Rect {
        x,
        y,
        width: SIDE as f32,
        height: SIDE as f32,
    };
    let bytes = ink_scene::raster(document, scene, view, scale).unwrap();
    bytes
        .chunks_exact(4)
        .map(|pixel| pixel.try_into().unwrap())
        .collect()
}

fn draw(document: &Document) -> Vec<[u8; 4]> {
    pixels(document, &resolve(document), [0., 0.], 1.)
}

/// From -1 to 1.
fn signed(value: u8) -> f32 {
    (f32::from(value % 201) - 100.) / 100.
}

fn share(value: u8) -> f32 {
    f32::from(value % 101) / 100.
}

fn adjust([exposure, contrast, highlights, shadows, warmth, saturation]: [u8; 6]) -> Value {
    json!({
        "exposure": signed(exposure), "contrast": signed(contrast),
        "highlights": signed(highlights), "shadows": signed(shadows),
        "warmth": signed(warmth), "saturation": signed(saturation),
    })
}

/// Colour never changes what can be seen through, and settings that do nothing change nothing.
#[tear_pbt::test]
fn colour_keeps_transparency(color: [u8; 4], settings: [u8; 6]) {
    let [r, g, b, a] = color;
    let color = format!("#{r:02X}{g:02X}{b:02X}{a:02X}");
    let plain = draw(&square(&color, json!({})));
    let adjusted = draw(&square(&color, json!({"adjust": adjust(settings)})));
    for (plain, adjusted) in plain.iter().zip(&adjusted) {
        prop_assert_eq!(plain[3], adjusted[3]);
    }
    prop_assert_eq!(&plain, &draw(&square(&color, json!({"adjust": {}}))));
    let mut hidden = adjust(settings);
    hidden["visible"] = json!(false);
    prop_assert_eq!(&plain, &draw(&square(&color, json!({"adjust": hidden}))));

    let mut gray = adjust(settings);
    gray["saturation"] = json!(-1);
    let gray = draw(&square(
        &format!("#{r:02X}{g:02X}{b:02X}"),
        json!({"adjust": gray}),
    ))[0];
    prop_assert!(gray[0] == gray[1] && gray[1] == gray[2]);
}

/// A lighter gray never comes out darker than a darker one.
#[tear_pbt::test]
fn tones_stay_in_order(first: u8, second: u8, settings: [u8; 6]) {
    let tone = |value: u8| {
        let color = format!("#{value:02X}{value:02X}{value:02X}");
        draw(&square(&color, json!({"adjust": adjust(settings)})))[0]
    };
    let (dark, light) = (tone(first.min(second)), tone(first.max(second)));
    for channel in 0..3 {
        prop_assert!(dark[channel] <= light[channel]);
    }
}

/// A fade is whole before its start, only gets clearer and ends at its opacity.
#[tear_pbt::test]
fn fades_run_one_way(start: u8, end: u8, rest: u8) {
    let (start, end) = (share(start), share(end));
    let (start, end) = (start.min(end), start.max(end));
    let rest = share(rest);
    let fade = json!({"angle": 0, "start": start, "end": end, "opacity": rest});
    let drawn = draw(&square("#336699", json!({"fade": fade})));
    let row: Vec<u8> = drawn[..SIDE].iter().map(|pixel| pixel[3]).collect();
    prop_assert!(row.windows(2).all(|pair| pair[0] >= pair[1]));
    let left = (rest * 255.).round() as u8;
    for (x, alpha) in row.iter().enumerate() {
        let at = |side: f32| (x as f32 + side) / SIDE as f32;
        // The edge can be soft for a pixel around the range.
        if at(2.) < start {
            prop_assert_eq!(*alpha, 255);
        }
        if at(-1.) > end {
            prop_assert!(alpha.abs_diff(left) <= 1);
        }
    }
    for lower in drawn.chunks_exact(SIDE) {
        prop_assert_eq!(lower, &drawn[..SIDE]);
    }
}

/// More dissolve only takes more away, and the grains belong to the layer.
#[tear_pbt::test]
fn dissolves_keep_their_grains(first: u8, second: u8, size: u8, seed: u32, x: u8, y: u8) {
    let size = u32::from(size % 6) + 1;
    let with = |amount: f32| {
        let dissolve = json!({"amount": amount, "size": size, "seed": seed});
        square("#336699", json!({"dissolve": dissolve}))
    };
    let less = draw(&with(share(first).min(share(second))));
    let document = with(share(first).max(share(second)));
    let more = draw(&document);
    prop_assert!(
        less.iter()
            .zip(&more)
            .all(|(less, more)| less[3] >= more[3])
    );
    prop_assert!(draw(&with(1.)).iter().all(|pixel| pixel[3] == 0));
    prop_assert!(draw(&with(0.)).iter().all(|pixel| pixel[3] == 255));

    let mut moved = document.clone();
    let (x, y) = (f32::from(x), f32::from(y));
    let node = moved.nodes.get_mut("square").unwrap();
    (node.x, node.y) = (x, y);
    prop_assert_eq!(more, pixels(&moved, &resolve(&moved), [x, y], 1.));
}

/// Seen from far away, the grains even out to the share that is left.
#[tear_pbt::test]
fn small_grains_become_even(amount: u8, seed: u32) {
    let amount = share(amount);
    let dissolve = json!({"amount": amount, "size": 1, "seed": seed});
    let document = square("#336699", json!({"dissolve": dissolve}));
    let drawn = pixels(&document, &resolve(&document), [0., 0.], 0.125);
    let left = ((1. - amount) * 255.).round() as u8;
    prop_assert!(drawn.iter().all(|pixel| pixel[3].abs_diff(left) <= 1));
}

/// Blocks of the canvas join without a seam, also for turned layers with children.
#[tear_pbt::test]
fn tiles_match_the_whole(settings: [u8; 6], turn: u8, amount: u8, zoom: u8) {
    let mut card = layer("card", Kind::Frame, [10., 8., 28., 30.], "#E0A040");
    card.rotation = f32::from(turn);
    card.children = vec!["dot".into()];
    card.appearance = look(json!({
        "adjust": adjust(settings),
        "fade": {"angle": f32::from(turn) * 2., "start": 0.2, "end": 0.9},
        "dissolve": {"amount": share(amount), "size": 1.5},
    }));
    let dot = layer("dot", Kind::Ellipse, [12., 12., 24., 24.], "#2050C080");
    let document = document(vec![card, dot], &["card"]);
    let scene = resolve(&document);
    let scale = f32::from(zoom % 3 + 1) / 2.;
    let half = 32_usize;
    let cut = |at: [i32; 2], side: usize| {
        let drawn = ink_scene::tile(&scene, scale, at, [side as u32; 2]).unwrap();
        drawn.unwrap_or_else(|| vec![0; side * side * 4])
    };
    let whole = cut([0, 0], half * 2);
    for (left, top) in [(0, 0), (half, 0), (0, half), (half, half)] {
        let part = cut([left as i32, top as i32], half);
        for (y, row) in part.chunks_exact(half * 4).enumerate() {
            let from = ((top + y) * half * 2 + left) * 4;
            let pairs = row.chunks_exact(4).zip(whole[from..].chunks_exact(4));
            for (part, whole) in pairs {
                // Offsets round differently, which can move a value by one step.
                prop_assert!(part[3].abs_diff(whole[3]) <= 1);
            }
        }
    }
}

/// Where a layer has faded out, its background blur is gone too.
#[tear_pbt::test]
fn a_fade_cuts_the_backdrop(radius: u8, glass: bool) {
    let side = SIDE as f32;
    let left = layer(
        "left",
        Kind::Rectangle,
        [0., 0., side / 2., side],
        "#D02020",
    );
    let right = layer(
        "right",
        Kind::Rectangle,
        [side / 2., 0., side / 2., side],
        "#2020D0",
    );
    let mut pane = layer("pane", Kind::Rectangle, [0., 0., side, side], "#FFFFFF40");
    let kind = if glass {
        json!({"type": "glass"})
    } else {
        json!({"type": "backdrop_blur", "radius": u32::from(radius % 20) + 4})
    };
    pane.appearance = look(json!({
        "effects": [{"kind": kind}],
        "fade": {"angle": 90, "start": 0.2, "end": 0.5},
    }));
    let with = document(
        vec![left.clone(), right.clone(), pane],
        &["left", "right", "pane"],
    );
    let without = document(vec![left, right], &["left", "right"]);
    let (with, without) = (draw(&with), draw(&without));
    let lower = SIDE * (SIDE / 2 + 2);
    prop_assert_eq!(&with[lower..], &without[lower..]);
    prop_assert!(with[..SIDE] != without[..SIDE]);
}

/// Settings survive saving and scaling, wrong ones are refused, and plain layers store nothing new.
#[tear_pbt::test]
fn settings_are_kept(settings: [u8; 6], start: u8, end: u8, amount: u8, seed: u32) {
    let (start, end) = (share(start), share(end));
    let mut own = look(json!({
        "adjust": adjust(settings),
        "fade": {"angle": 45, "start": start.min(end), "end": start.max(end)},
        "dissolve": {"amount": share(amount), "size": 3, "seed": seed},
    }));
    prop_assert!(own.validate().is_ok());
    let saved = serde_json::to_string(&own).unwrap();
    prop_assert_eq!(&serde_json::from_str::<Appearance>(&saved).unwrap(), &own);
    let before = own.clone();
    own.scale(2.);
    prop_assert_eq!(own.dissolve.unwrap().size, 6.);
    prop_assert_eq!((own.adjust, own.fade), (before.adjust, before.fade));

    let plain = serde_json::to_value(Appearance::default()).unwrap();
    for key in ["adjust", "fade", "dissolve"] {
        prop_assert!(plain.get(key).is_none());
    }
    for wrong in [
        json!({"adjust": {"exposure": 1.01}}),
        json!({"fade": {"start": 0.6, "end": 0.5}}),
        json!({"fade": {"opacity": -0.1}}),
        json!({"dissolve": {"amount": 2}}),
        json!({"dissolve": {"size": 0}}),
    ] {
        prop_assert!(look(wrong).validate().is_err());
    }
}

/// SVG and HTML show the picture Ink draws, with the opacity in it once.
#[tear_pbt::test]
fn exports_become_pictures(settings: [u8; 6], amount: u8) {
    let mut document = square(
        "#336699",
        json!({
            "adjust": adjust(settings),
            "fade": {},
            "dissolve": {"amount": share(amount)},
        }),
    );
    document.nodes.get_mut("square").unwrap().opacity = 0.5;
    let scene = resolve(&document);
    let svg = ink_scene::svg(&document, &scene, None).unwrap();
    let html = ink_scene::html(&document, &scene, &[]).unwrap().markup;
    for markup in [svg, html] {
        prop_assert!(!markup.contains("opacity"));
        prop_assert!(amount % 101 == 100 || markup.contains("data:image/png;base64,"));
    }
}
