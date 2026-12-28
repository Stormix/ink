//! Blurs that change across a layer, and motion blur.

use ink_model::{
    BlurEffect, Document, Effect, EffectKind, Fill, Kind, MotionBlur, Node, ProgressiveBlur, Rect,
    Stop,
};
use serde_json::json;
use tear_pbt::prelude::*;

const SIDE: usize = 96;

fn add(doc: &mut Document, id: &str, fill: Option<Fill>) {
    let node = Node {
        id: id.into(),
        name: id.into(),
        kind: Kind::Rectangle,
        page_id: doc.pages[0].id.clone(),
        width: SIDE as f32,
        height: SIDE as f32,
        fill,
        ..Node::default()
    };
    doc.roots.push(node.id.clone());
    doc.nodes.insert(node.id.clone(), node);
}

/// Twelve hard stripes, blurred by the layer itself or by a clear one over it.
fn stripes(blur: Option<BlurEffect>, behind: bool) -> Document {
    let mut doc = Document::default();
    let stops = (0..12).flat_map(|index| {
        let color = if index % 2 == 0 { "#102040" } else { "#F0D0A0" };
        [index, index + 1].map(|edge| Stop {
            offset: edge as f32 / 12.,
            color: color.into(),
        })
    });
    let fill = Fill::Linear {
        angle: 30.,
        stops: stops.collect(),
    };
    add(&mut doc, "stripes", Some(fill));
    if behind {
        add(&mut doc, "over", None);
    }
    let id = if behind { "over" } else { "stripes" };
    let kind = blur.map(if behind {
        EffectKind::BackdropBlur
    } else {
        EffectKind::LayerBlur
    });
    doc.nodes.get_mut(id).unwrap().appearance.effects = kind
        .map(|kind| Effect {
            visible: true,
            kind,
        })
        .into_iter()
        .collect();
    doc
}

fn draw(doc: &Document, [x, y, width, height]: [f32; 4]) -> Vec<u8> {
    let area = Rect {
        x,
        y,
        width,
        height,
    };
    ink_scene::raster(doc, &ink_scene::resolve(doc), area, 1.).unwrap()
}

fn whole(doc: &Document) -> Vec<u8> {
    draw(doc, [0., 0., SIDE as f32, SIDE as f32])
}

/// Compares colors by how much of them shows, since a faint pixel's own color is mostly rounding.
fn close(a: &[u8], b: &[u8], slack: f32) -> bool {
    let shown = |pixel: &[u8]| -> [f32; 4] {
        let alpha = f32::from(pixel[3]);
        [0, 1, 2, 3].map(|part| match part {
            3 => alpha,
            _ => f32::from(pixel[part]) * alpha / 255.,
        })
    };
    let pairs = a.chunks_exact(4).zip(b.chunks_exact(4));
    a.len() == b.len()
        && pairs
            .flat_map(|(a, b)| shown(a).into_iter().zip(shown(b)))
            .all(|(a, b)| (a - b).abs() <= slack)
}

/// Before its range a progressive blur is the picture it started with. After it, it is the even
/// blur it ends with.
#[tear_pbt::test]
fn progressive_blurs_run_between_their_ends(radius: u8, quarter: u8, behind: bool) {
    let radius = f32::from(radius % 40) + 4.;
    let quarter = quarter % 4;
    let ramp = ProgressiveBlur {
        start: 0.,
        angle: f32::from(quarter) * 90.,
        from: 0.25,
        to: 0.75,
    };
    let blur = BlurEffect {
        progressive: Some(ramp),
        ..BlurEffect::even(radius)
    };
    let changing = stripes(Some(blur), behind);
    prop_assert!(changing.validate().is_ok());
    let seen = whole(&changing);
    let sharp = whole(&stripes(None, behind));
    let even = whole(&stripes(Some(BlurEffect::even(radius)), behind));
    for y in 0..SIDE {
        for x in 0..SIDE {
            let along = [x, y, SIDE - 1 - x, SIDE - 1 - y][usize::from(quarter)];
            let wanted = match along {
                0..23 => &sharp,
                73.. => &even,
                _ => continue,
            };
            let at = (y * SIDE + x) * 4;
            prop_assert!(close(&seen[at..at + 4], &wanted[at..at + 4], 1.5));
        }
    }
}

/// Files without the new fields save the same, and equal ends are the even blur to the last bit.
#[tear_pbt::test]
fn even_blurs_stay_as_they_were(radius: u8, angle: u16, behind: bool) {
    let radius = f32::from(radius % 48);
    let old = json!({ "radius": radius });
    let even: BlurEffect = serde_json::from_value(old.clone()).unwrap();
    prop_assert_eq!(even, BlurEffect::even(radius));
    prop_assert_eq!(serde_json::to_value(even).unwrap(), old);
    let plain = stripes(Some(even), behind);
    let look = serde_json::to_value(&plain.nodes["stripes"].appearance).unwrap();
    prop_assert!(look.get("motion_blur").is_none());

    let ramp = ProgressiveBlur {
        start: radius,
        angle: f32::from(angle % 360),
        ..ProgressiveBlur::default()
    };
    let level = BlurEffect {
        progressive: Some(ramp),
        ..even
    };
    prop_assert_eq!(whole(&stripes(Some(level), behind)), whole(&plain));
}

/// A layer smears along its line only, and keeps the coverage it had.
#[tear_pbt::test]
fn motion_blur_only_smears_along_its_line(length: u8, down: bool, turned: bool) {
    let length = f32::from(length % 60) + 2.;
    let mut doc = Document::default();
    add(
        &mut doc,
        "box",
        Some(Fill::Solid {
            color: "#3366CC".into(),
        }),
    );
    let node = doc.nodes.get_mut("box").unwrap();
    // A square looks the same after a quarter turn, but its motion blur turns with it.
    node.rotation = if turned { 90. } else { 0. };
    node.appearance.motion_blur = Some(MotionBlur {
        length,
        angle: if down != turned { 90. } else { 0. },
        ..MotionBlur::default()
    });
    prop_assert!(doc.validate().is_ok());
    let room = 40;
    let full = SIDE + room * 2;
    let edge = -(room as f32);
    let pixels = draw(&doc, [edge, edge, full as f32, full as f32]);
    let alpha = |along: usize, across: usize| {
        let (x, y) = if down {
            (across, along)
        } else {
            (along, across)
        };
        pixels[(y * full + x) * 4 + 3]
    };
    let half = (length / 2.).ceil() as usize;
    for along in 0..full {
        prop_assert!(alpha(along, room - 2) == 0 && alpha(along, room + SIDE + 1) == 0);
        let value = alpha(along, full / 2);
        if along + half + 2 < room || along > room + SIDE + half + 1 {
            prop_assert_eq!(value, 0);
        }
        if along > room + half + 1 && along + half + 2 < room + SIDE {
            prop_assert_eq!(value, 255);
        }
    }
    let total: f32 = (0..full).map(|at| f32::from(alpha(at, full / 2))).sum();
    prop_assert!((total / 255. - SIDE as f32).abs() < 1.5);

    let mut hidden = doc.clone();
    let blur = &mut hidden.nodes.get_mut("box").unwrap().appearance.motion_blur;
    blur.as_mut().unwrap().visible = false;
    let mut without = doc.clone();
    without.nodes.get_mut("box").unwrap().appearance.motion_blur = None;
    prop_assert_eq!(whole(&hidden), whole(&without));
}

/// The canvas draws tiles, so a part has to come out as it does in the whole picture.
#[tear_pbt::test]
fn directional_blurs_have_no_seams(radius: u8, angle: u16, length: u8, cut: u8, behind: bool) {
    let blur = BlurEffect {
        progressive: Some(ProgressiveBlur {
            angle: f32::from(angle % 360),
            ..ProgressiveBlur::default()
        }),
        // Wider blurs work on fewer pixels, whose grid follows the tile, as even blurs do.
        ..BlurEffect::even(f32::from(radius % 16) + 1.)
    };
    let mut doc = stripes(Some(blur), behind);
    doc.nodes.get_mut("stripes").unwrap().appearance.motion_blur = Some(MotionBlur {
        length: f32::from(length % 50),
        angle: f32::from(angle % 360) / 2.,
        ..MotionBlur::default()
    });
    let side = 56.;
    for node in doc.nodes.values_mut() {
        node.width = side;
        node.height = side;
    }
    let cut = usize::from(cut) % (side as usize - 2) + 1;
    let all = draw(&doc, [0., 0., side, side]);
    let top = draw(&doc, [0., 0., side, cut as f32]);
    let bottom = draw(&doc, [0., cut as f32, side, side - cut as f32]);
    prop_assert!(close(&[top, bottom].concat(), &all, 2.5));
}

#[tear_pbt::test]
fn directional_blurs_validate_patch_and_export(from: u8, to: u8, length: i16) {
    let (from, to) = (f32::from(from) / 255., f32::from(to) / 255.);
    let blur = BlurEffect {
        progressive: Some(ProgressiveBlur {
            from,
            to,
            ..ProgressiveBlur::default()
        }),
        ..BlurEffect::even(12.)
    };
    let doc = stripes(Some(blur), false);
    prop_assert_eq!(doc.validate().is_ok(), from <= to);

    let mut doc = stripes(Some(BlurEffect::even(12.)), false);
    let look = json!({ "motion_blur": { "length": length, "angle": 45 } });
    let patch = [("appearance".to_owned(), look)].into_iter().collect();
    let node = doc.nodes["stripes"].patched(&patch).unwrap();
    prop_assert_eq!(node.appearance.effects.len(), 1);
    let gone = [("appearance".to_owned(), json!({ "motion_blur": null }))];
    let plain = node.patched(&gone.into_iter().collect()).unwrap();
    prop_assert_eq!(&plain, &doc.nodes["stripes"]);
    doc.nodes.insert("stripes".into(), node);
    prop_assert_eq!(doc.validate().is_ok(), length >= 0);

    // Filters can't smear along a line, so only then does the layer become a picture.
    doc.nodes.get_mut("stripes").unwrap().appearance.motion_blur = Some(MotionBlur {
        length: f32::from(length.unsigned_abs() % 64),
        ..MotionBlur::default()
    });
    let stripes = doc.nodes.get_mut("stripes").unwrap();
    stripes.width = 24.;
    stripes.height = 24.;
    let scene = ink_scene::resolve(&doc);
    let svg = ink_scene::svg(&doc, &scene, None).unwrap();
    let html = ink_scene::html(&doc, &scene, &[]).unwrap();
    for markup in [&svg, &html.markup] {
        prop_assert_eq!(markup.contains("data:image/png;base64,"), length % 64 != 0);
    }
}
