//! A mask only shows what it covers of the layers over it, in pixels, clicks, exports and after
//! incremental edits, and a design without masks is stored as before.

use ink_engine::Engine;
use ink_model::{Batch, Blend, Command, Document, Fill, Kind, MaskMode, Node, Point, Rect};
use ink_scene::{Scene, raster, resolve, resolve_for_editor, svg, tile};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const SIDE: usize = 160;
const MODES: [&str; 3] = ["shape", "transparency", "brightness"];

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4], color: Option<&str>) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: color.map(|color| Fill::Solid {
            color: color.into(),
        }),
        ..Node::default()
    }
}

/// A group at 20, 20 with a mask at the back, a photo over it and a dot over that. Behind the
/// group is a backdrop.
fn board(mask: Node, photo: &str) -> Document {
    let mut doc = Document::default();
    let mut group = layer("group", Kind::Group, [20., 20., 120., 120.], None);
    group.children = ["mask", "photo", "dot"].map(String::from).into();
    let nodes = [
        layer(
            "back",
            Kind::Rectangle,
            [0., 0., 160., 160.],
            Some("#80A0C0"),
        ),
        group,
        mask,
        layer("photo", Kind::Rectangle, [0., 0., 120., 120.], Some(photo)),
        layer(
            "dot",
            Kind::Rectangle,
            [40., 40., 20., 20.],
            Some("#00FF00"),
        ),
    ];
    let page = doc.pages[0].id.clone();
    for mut node in nodes {
        node.page_id = page.clone();
        doc.nodes.insert(node.id.clone(), node);
    }
    doc.roots = ["back", "group"].map(String::from).into();
    doc.validate().unwrap();
    doc
}

fn apply(engine: &mut Engine, commands: Vec<Command>) -> Result<(), String> {
    let revision = engine.document().revision;
    let batch = Batch {
        author: "agent".into(),
        request_id: format!("request-{revision}"),
        base_revision: revision,
        label: "Edit".into(),
        commands,
    };
    engine.apply(batch).map(|_| ()).map_err(|e| e.to_string())
}

fn update(id: &str, patch: Value) -> Command {
    let Value::Object(patch) = patch else {
        unreachable!("a patch is an object");
    };
    Command::Update {
        id: id.into(),
        patch,
    }
}

fn with(doc: &Document, id: &str, patch: Value) -> Document {
    let mut engine = Engine::new(doc.clone()).unwrap();
    apply(&mut engine, vec![update(id, patch)]).unwrap();
    engine.document().clone()
}

fn masked(doc: &Document, mode: &str) -> Document {
    with(doc, "mask", json!({ "appearance": { "mask": mode } }))
}

fn picture(doc: &Document, scene: &Scene) -> Vec<u8> {
    let view = Rect {
        x: 0.,
        y: 0.,
        width: SIDE as f32,
        height: SIDE as f32,
    };
    raster(doc, scene, view, 1.).unwrap()
}

fn draw(doc: &Document) -> Vec<u8> {
    picture(doc, &resolve(doc))
}

fn at(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let start = (y * SIDE + x) * 4;
    pixels[start..start + 4].try_into().unwrap()
}

fn is_near(a: [u8; 4], b: [f32; 3], slack: f32) -> bool {
    a.iter()
        .zip(b)
        .all(|(a, b)| (f32::from(*a) - b).abs() <= slack)
}

/// A whole-pixel box in the group.
fn place(x: u8, y: u8, width: u8, height: u8) -> [f32; 4] {
    [x % 60, y % 60, 10 + width % 50, 10 + height % 50].map(f32::from)
}

/// A shape shows the layers over it as they are, and nothing else. Its own paint and opacity do
/// not matter, and it is never seen.
#[tear_pbt::test]
fn shape_cuts_to_the_outline(x: u8, y: u8, width: u8, height: u8, opacity: u8, painted: bool) {
    let area = place(x, y, width, height);
    let mut mask = layer("mask", Kind::Rectangle, area, painted.then_some("#FF00FF"));
    mask.opacity = f32::from(opacity) / 255.;
    let doc = board(mask, "#E4572E");
    let without = with(&doc, "mask", json!({ "visible": false }));
    let whole = draw(&without);
    let shown = draw(&masked(&doc, "shape"));
    let back = draw(&with(&doc, "group", json!({ "visible": false })));
    let [left, top] = [area[0] as usize + 20, area[1] as usize + 20];
    let [right, bottom] = [left + area[2] as usize, top + area[3] as usize];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
            let from = if inside { &whole } else { &back };
            prop_assert_eq!(at(&shown, x, y), at(from, x, y), "{} {}", x, y);
        }
    }
}

/// How opaque or light the mask is decides how much of the photo is mixed in.
#[tear_pbt::test]
fn strength_follows_the_picture(gray: u8, alpha: u8, light: bool) {
    let color = format!("#{gray:02X}{gray:02X}{gray:02X}{alpha:02X}");
    let mask = layer("mask", Kind::Rectangle, [0., 0., 120., 120.], Some(&color));
    let doc = board(mask, "#FF0000");
    let shown = draw(&masked(
        &doc,
        if light { "brightness" } else { "transparency" },
    ));
    let mut share = f32::from(alpha) / 255.;
    if light {
        share *= f32::from(gray) / 255.;
    }
    let mix = |over: f32, under: f32| over * share + under * (1. - share);
    let want = [mix(255., 128.), mix(0., 160.), mix(0., 192.)];
    prop_assert!(
        is_near(at(&shown, 30, 30), want, 2.),
        "{:?} {:?}",
        at(&shown, 30, 30),
        want
    );
}

/// Where a mask is whole, blending with what is behind the group is the same as without it.
#[tear_pbt::test]
fn blending_reaches_through(blend: u8, mode: u8) {
    let blend = Blend::ALL[usize::from(blend) % Blend::ALL.len()];
    let mask = layer(
        "mask",
        Kind::Rectangle,
        [10., 10., 60., 60.],
        Some("#FFFFFF"),
    );
    let doc = board(mask, "#C08040");
    let doc = with(&doc, "photo", json!({ "appearance": { "blend": blend } }));
    let whole = draw(&with(&doc, "mask", json!({ "visible": false })));
    let shown = draw(&masked(&doc, MODES[usize::from(mode) % 3]));
    for (x, y) in [(31, 31), (50, 35), (65, 70), (88, 88)] {
        prop_assert_eq!(at(&shown, x, y), at(&whole, x, y));
    }
}

/// The canvas draws in tiles, which have to join up to the same picture.
#[tear_pbt::test]
fn tiles_match_the_whole(left: u8, top: u8, mode: u8, blur: u8, turn: u8, frosted: bool) {
    let mut mask = layer("mask", Kind::Ellipse, [15., 10., 80., 70.], Some("#C0C0C0"));
    mask.rotation = f32::from(turn);
    let doc = board(mask, "#E4572EC0");
    let blur = json!([{ "kind": { "type": "layer_blur", "radius": blur % 16 } }]);
    let doc = with(&doc, "mask", json!({ "appearance": { "effects": blur } }));
    let doc = if frosted {
        let effects = json!([{ "kind": { "type": "backdrop_blur", "radius": 8 } }]);
        with(
            &doc,
            "photo",
            json!({ "appearance": { "effects": effects } }),
        )
    } else {
        doc
    };
    let doc = masked(&doc, MODES[usize::from(mode) % 3]);
    let scene = resolve(&doc);
    let whole = picture(&doc, &scene);
    let [left, top] = [left % 120, top % 120].map(usize::from);
    let part = tile(&scene, 1., [left as i32, top as i32], [40, 40]).unwrap();
    let part = part.unwrap_or_else(|| vec![0; 40 * 40 * 4]);
    for y in 0..40 {
        for x in 0..40 {
            let start = (y * 40 + x) * 4;
            for (a, b) in part[start..start + 4]
                .iter()
                .zip(at(&whole, left + x, top + y))
            {
                prop_assert!(a.abs_diff(b) <= 2, "{} {}: {} {}", x, y, a, b);
            }
        }
    }
}

/// Clicks land on what shows. The mask and what it hides are only found while the group is open.
#[tear_pbt::test]
fn clicks_follow_the_mask(x: u8, y: u8, mode: u8, black: bool) {
    let color = if black { "#000000" } else { "#FFFFFF" };
    let mask = layer("mask", Kind::Ellipse, [20., 20., 60., 60.], Some(color));
    let mode = MODES[usize::from(mode) % 3];
    let scene = resolve(&masked(&board(mask, "#E4572E"), mode));
    // From the middle of the ellipse, which is at 70, 70 on the page.
    let point = Point {
        x: 21. + f32::from(x % 118),
        y: 21. + f32::from(y % 118),
    };
    let far = (point.x - 70.).hypot(point.y - 70.);
    // Pixels on the edge are partly covered.
    if (far - 30.).abs() <= 1.5 {
        return;
    }
    let hit = scene.hit(point).map(|item| item.node.id.as_str());
    if far < 30. && !(black && mode == "brightness") {
        prop_assert!(matches!(hit, Some("photo" | "dot")), "{:?}", hit);
    } else {
        prop_assert_eq!(hit, Some("back"));
    }
    let open = scene.hit_open(point, 0., &["group"]);
    prop_assert!(matches!(
        open.map(|item| item.node.id.as_str()),
        Some("photo" | "dot")
    ));
}

/// After any edit, taking over the old layout gives the picture of a new one, and only the areas
/// reported as damaged look different.
#[tear_pbt::test]
fn edits_only_damage_what_changes(edits: Vec<(u8, u8)>) {
    let mask = layer(
        "mask",
        Kind::Ellipse,
        [10., 10., 50., 50.],
        Some("#FFFFFF80"),
    );
    let mut engine = Engine::new(board(mask, "#E4572E")).unwrap();
    let mut scene = resolve_for_editor(engine.document());
    for (edit, value) in edits.into_iter().take(6) {
        let before = engine.document().clone();
        let id = ["mask", "photo", "dot"][usize::from(value) % 3];
        let command = match edit % 7 {
            0 => update(
                "mask",
                json!({ "appearance": { "mask": MODES[usize::from(value) % 3] } }),
            ),
            1 => update("mask", json!({ "appearance": { "mask": null } })),
            2 => update(id, json!({ "visible": value % 2 == 0 })),
            3 => update(id, json!({ "x": value % 90, "y": value / 3 })),
            4 => update(
                "dot",
                json!({ "appearance": { "mask": MODES[usize::from(value) % 3] } }),
            ),
            5 => update("dot", json!({ "appearance": { "mask": null } })),
            _ => Command::Reorder {
                id: id.into(),
                index: usize::from(value) % 3,
            },
        };
        // An edit that changes nothing can be refused.
        if apply(&mut engine, vec![command]).is_err() {
            continue;
        }
        let after = engine.document().clone();
        let fresh = resolve_for_editor(&after);
        let next = scene
            .updated(&before, &after)
            .unwrap_or_else(|| fresh.clone());
        let (old, new) = (picture(&before, &scene), picture(&after, &next));
        prop_assert!(new == picture(&after, &fresh));
        if let Some(areas) = next.damage(&scene) {
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let is_damaged = areas.iter().any(|area| {
                        let (x, y) = (x as f32, y as f32);
                        x + 1. >= area.x.floor()
                            && y + 1. >= area.y.floor()
                            && x <= (area.x + area.width).ceil()
                            && y <= (area.y + area.height).ceil()
                    });
                    prop_assert!(
                        is_damaged || at(&old, x, y) == at(&new, x, y),
                        "{} {}",
                        x,
                        y
                    );
                }
            }
        }
        scene = next;
    }
}

/// A mask covers layers up to the next one, and does nothing directly on a page.
#[tear_pbt::test]
fn a_mask_ends_at_the_next(mode: u8, next: u8) {
    let mask = layer(
        "mask",
        Kind::Rectangle,
        [0., 0., 30., 120.],
        Some("#FFFFFF"),
    );
    let doc = board(mask, "#E4572E");
    let plain = draw(&doc);
    let on_page = json!({ "appearance": { "mask": MODES[usize::from(mode) % 3] } });
    prop_assert!(draw(&with(&doc, "back", on_page)) == plain);
    let doc = masked(&doc, MODES[usize::from(mode) % 3]);
    // The photo is the next mask and shows the dot, which the first one would hide.
    let next = json!({ "appearance": { "mask": MODES[usize::from(next) % 2] } });
    let shown = draw(&with(&doc, "photo", next));
    prop_assert_eq!(at(&shown, 70, 70), [0, 255, 0, 255]);
    prop_assert_eq!(at(&shown, 30, 30), [0x80, 0xA0, 0xC0, 255]);
}

/// Files only name masks that are set, keep them, and refuse others.
#[tear_pbt::test]
fn files_keep_masks(mode: u8) {
    let mask = layer("mask", Kind::Ellipse, [10., 10., 50., 50.], Some("#FFFFFF"));
    let doc = board(mask, "#E4572E");
    let plain = serde_json::to_value(&doc).unwrap();
    prop_assert!(plain["nodes"]["mask"]["appearance"].get("mask").is_none());
    let mode = usize::from(mode) % 3;
    let set = masked(&doc, MODES[mode]);
    let stored = serde_json::to_string(&set).unwrap();
    let opened: Document = serde_json::from_str(&stored).unwrap();
    opened.validate().unwrap();
    prop_assert_eq!(
        opened.nodes["mask"].appearance.mask,
        Some(MaskMode::ALL[mode])
    );
    prop_assert!(draw(&opened) == draw(&set));
    let cleared = with(&set, "mask", json!({ "appearance": { "mask": null } }));
    let mut engine = Engine::new(doc).unwrap();
    prop_assert_eq!(&cleared.nodes, &engine.document().nodes);
    let wrong = update("mask", json!({ "appearance": { "mask": "alpha" } }));
    prop_assert!(apply(&mut engine, vec![wrong]).is_err());
}

/// SVG keeps masked layers as shapes, and turns into an image when they blend past the mask.
#[tear_pbt::test]
fn svg_keeps_shapes(mode: u8, blends: bool) {
    let mask = layer("mask", Kind::Ellipse, [10., 10., 50., 50.], Some("#FFFFFF"));
    let mode = usize::from(mode) % 3;
    let mut doc = masked(&board(mask, "#E4572E"), MODES[mode]);
    if blends {
        doc = with(
            &doc,
            "photo",
            json!({ "appearance": { "blend": "multiply" } }),
        );
    }
    let markup = svg(&doc, &resolve(&doc), None).unwrap();
    prop_assert_eq!(markup.contains("<image"), blends);
    let kind = if mode == 2 { "luminance" } else { "alpha" };
    prop_assert_eq!(markup.contains(&format!("mask-type=\"{kind}\"")), !blends);
}
