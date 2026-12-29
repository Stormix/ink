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

fn photo_png(alpha: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(16, 16, |x, _| {
        image::Rgba([214, 61, 43, if x < 8 { alpha } else { 255 }])
    })
    .write_to(&mut out, image::ImageFormat::Png)
    .unwrap();
    out.into_inner()
}

#[tear_pbt::test]
fn cutout_orients_pixels_and_keeps_soft_edges(edge: u8) {
    use ink_scene::cutout::{mask_png, prepare};
    let mut jpeg = Vec::new();
    let rgb = image::RgbImage::from_fn(32, 16, |x, _| {
        if x < 16 {
            image::Rgb([255, 0, 0])
        } else {
            image::Rgb([0, 0, 255])
        }
    });
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&rgb)
        .unwrap();
    // Exif orientation 6 rotates the left-hand red half to the top.
    jpeg.splice(2..2, *b"\xff\xe1\0\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
    let source = ink_model::Asset {
        mime: "image/jpeg".into(),
        data: jpeg.into(),
    };
    let input = prepare(&source).unwrap();
    prop_assert_eq!(input.size, (16, 32));
    prop_assert_eq!(input.rgb.len(), 320 * 320 * 3);
    prop_assert!(input.rgb[0] > 240 && input.rgb.last().copied().unwrap() > 240);
    let mut alpha = vec![0; 320 * 320];
    alpha[..320 * 160].fill(255);
    let adjust = (edge % 7) as i8 - 3;
    let bytes = mask_png((320, 320), &alpha, adjust).unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
    let boundary = (160 + i32::from(adjust)) as u32;
    prop_assert_eq!(decoded[(0, boundary - 1)][3], 255);
    prop_assert_eq!(decoded[(0, boundary)][3], 0);
    alpha[0] = edge;
    let bytes = mask_png((320, 320), &alpha, 0).unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
    prop_assert_eq!(decoded[(0, 0)][3], edge);
    prop_assert!(mask_png((16_384, 16_384), &alpha, 0).is_none());
    prop_assert!(mask_png(input.size, &alpha[1..], 0).is_none());
}

fn gallery(turn: u8, flip: bool) -> Document {
    use ink_model::{Asset, Direction, ImageCrop, ImageFit, Link, Paint, Sizing, Source};

    let mut doc = Document::default();
    doc.assets.insert(
        "shared".into(),
        Asset {
            mime: "image/png".into(),
            data: photo_png(255).into(),
        },
    );
    let mut grid = layer("grid", Kind::Frame, [0., 0., 152., 140.], None);
    grid.layout.direction = Direction::Grid;
    grid.layout.columns = Some(4);
    grid.layout.min_column = Some(32.);
    grid.children = ["before", "photo", "after"].map(String::from).into();
    let mut before = layer("before", Kind::Rectangle, [0., 0., 24., 24.], None);
    before.fill = Some(Fill::Image {
        asset: "shared".into(),
        fit: ImageFit::Cover,
    });
    let mut photo = layer("photo", Kind::Rectangle, [18., 23., 48., 48.], None);
    photo.width_mode = Sizing::Fill;
    photo.flow.column_span = 2;
    photo.flow.row_span = 2;
    photo.flow.max_width = Some(96.);
    photo.rotation = f32::from(turn % 45);
    photo.flip_x = flip;
    photo.appearance.fills.push(Paint {
        source: Source::Image {
            asset: "shared".into(),
            fit: ImageFit::Stretch,
            crop: Some(ImageCrop::Transform([0., 1.25, -1.25, 0., 1.125, -0.125])),
            link: Some(Link::File {
                path: "portrait.png".into(),
            }),
            poster: None,
        },
        ..Paint::default()
    });
    let after = layer(
        "after",
        Kind::Rectangle,
        [0., 0., 22., 32.],
        Some("#00FF00"),
    );
    doc.roots.push(grid.id.clone());
    for node in [grid, before, photo, after] {
        doc.nodes.insert(node.id.clone(), node);
    }
    doc
}

#[tear_pbt::test]
fn cutout_preserves_the_grid_and_original(turn: u8, flip: bool, width: u8) {
    use ink_engine::cutout::Snapshot;
    use ink_model::{Direction, Source};

    let original = gallery(turn, flip);
    let mut engine = Engine::new(original.clone()).unwrap();
    let snapshot = Snapshot::new(&original, "photo").unwrap();
    prop_assert_eq!(snapshot.visible, None);
    apply(
        &mut engine,
        snapshot.apply(&original, photo_png(0)).unwrap(),
    )
    .unwrap();
    let cut = engine.document().clone();
    prop_assert_eq!(engine.history().count(), 1);
    let group = &cut.nodes[&cut.nodes["grid"].children[1]];
    let mask = &cut.nodes[&group.children[0]];
    let photo = &cut.nodes["photo"];
    prop_assert_eq!(group.layout.direction, Direction::Free);
    prop_assert_eq!(&group.children[1], "photo");
    prop_assert_eq!(group.flow, original.nodes["photo"].flow);
    prop_assert_eq!(mask.appearance.mask, Some(MaskMode::Transparency));
    prop_assert_eq!(&photo.appearance, &original.nodes["photo"].appearance);
    prop_assert_eq!(&cut.nodes["before"], &original.nodes["before"]);
    prop_assert_eq!(&cut.assets["shared"], &original.assets["shared"]);
    let mut expected = photo.appearance.fills[0].clone();
    if let Source::Image { asset, link, .. } = &mut expected.source {
        *asset = mask.images().next().unwrap().into();
        *link = None;
    }
    prop_assert_eq!(&mask.appearance.fills[0], &expected);
    prop_assert_eq!(cut.assets.len(), 2);
    for room in [152., 80. + f32::from(width % 80)] {
        let resized = |doc: &Document| {
            let mut view = doc.clone();
            view.nodes.get_mut("grid").unwrap().width = room;
            resolve(&view)
        };
        let before = resized(&original);
        let after = resized(&cut);
        for id in ["before", "after", "photo"] {
            let previous = before.get(id).unwrap().corners();
            let next = after.get(id).unwrap().corners();
            for (p, q) in previous.into_iter().zip(next) {
                prop_assert!((p.x - q.x).abs() < 0.001 && (p.y - q.y).abs() < 0.001);
            }
        }
        prop_assert_eq!(
            after.get("photo").unwrap().local,
            after.get(&mask.id).unwrap().local
        );
    }
    let scene = resolve(&cut);
    prop_assert!(
        svg(&cut, &scene, None)
            .unwrap()
            .contains("mask-type=\"alpha\"")
    );
    let exported = ink_scene::png(&cut, &scene, Some(&group.id), 1.).unwrap();
    let pixels = image::load_from_memory(&exported).unwrap().to_rgba8();
    prop_assert!(pixels.pixels().any(|pixel| pixel[3] == 255));
    prop_assert!(pixels.pixels().any(|pixel| pixel[3] == 0));
    prop_assert!(draw(&cut) != draw(&original));

    engine.undo("agent", "undo-cut", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &original.nodes);
    prop_assert_eq!(&engine.document().assets, &original.assets);
    engine.redo("agent", "redo-cut", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &cut.nodes);
    prop_assert_eq!(&engine.document().assets, &cut.assets);

    let reopened: Document = serde_json::from_slice(&serde_json::to_vec(&cut).unwrap()).unwrap();
    let mut engine = Engine::new(reopened).unwrap();
    for (id, show) in [(&group.id, false), (&mask.id, true)] {
        let doc = engine.document();
        let snapshot = Snapshot::new(doc, id).unwrap();
        prop_assert_eq!(snapshot.visible, Some(!show));
        let commands = snapshot.set_visible(doc, show).unwrap();
        apply(&mut engine, commands).unwrap();
        prop_assert!(draw(engine.document()) == draw(if show { &cut } else { &original }));
    }
    let doc = engine.document();
    let snapshot = Snapshot::new(doc, "photo").unwrap();
    let refine = snapshot.apply(doc, photo_png(128)).unwrap();
    apply(&mut engine, refine).unwrap();
    let refined = engine.document().clone();
    prop_assert_eq!(refined.nodes.len(), cut.nodes.len());
    prop_assert_eq!(refined.assets.len(), 2);
    prop_assert!(draw(&refined) != draw(&cut));
    let discard = Snapshot::new(&refined, "photo")
        .unwrap()
        .discard(&refined)
        .unwrap();
    apply(&mut engine, discard).unwrap();
    prop_assert_eq!(&engine.document().nodes, &original.nodes);
    prop_assert_eq!(&engine.document().assets, &original.assets);
    engine.undo("agent", "undo-discard", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &refined.nodes);
    prop_assert_eq!(&engine.document().assets, &refined.assets);
    engine.redo("agent", "redo-discard", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &original.nodes);
    prop_assert_eq!(&engine.document().assets, &original.assets);
}

#[tear_pbt::test]
fn cutout_rejects_stale_or_unsupported_images(case: u8) {
    use ink_engine::cutout::Snapshot;

    let doc = gallery(15, true);
    let snapshot = Snapshot::new(&doc, "photo").unwrap();
    let mut changed = doc.clone();
    match case % 10 {
        0 => changed.nodes.get_mut("grid").unwrap().locked = true,
        1 => changed.nodes.get_mut("before").unwrap().appearance.mask = Some(MaskMode::Shape),
        2 => changed.nodes.get_mut("photo").unwrap().fill = doc.nodes["before"].fill.clone(),
        3 => changed.nodes.get_mut("photo").unwrap().locked = true,
        4 => {
            let mut png = photo_png(255);
            png.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\0\0\0\0");
            changed.assets.get_mut("shared").unwrap().data = png.into();
        }
        5 => changed.nodes.get_mut("photo").unwrap().rotation += 5.,
        6 => changed.assets.get_mut("shared").unwrap().data = photo_png(64).into(),
        7 => changed.id = "another".into(),
        8 => changed.revision += 1,
        _ => {
            let photo = changed.nodes.get_mut("photo").unwrap();
            if let ink_model::Source::Image { crop, .. } = &mut photo.appearance.fills[0].source {
                *crop = None;
            }
        }
    }
    if case % 10 < 5 {
        prop_assert!(Snapshot::new(&changed, "photo").is_err());
    }
    prop_assert!(snapshot.apply(&changed, photo_png(0)).is_err());
    prop_assert!(snapshot.apply(&doc, vec![]).is_err());

    let owner = ink_owner::Owner::new(doc.clone()).unwrap();
    let batch = |request: &str, commands| Batch {
        author: "editor".into(),
        request_id: request.into(),
        base_revision: snapshot.revision,
        label: request.into(),
        commands,
    };
    let pending = batch("cut", snapshot.apply(&doc, photo_png(0)).unwrap());
    let page = &doc.pages[0].id;
    owner
        .apply_on(
            page,
            batch("other", vec![update("after", json!({"name":"New"}))]),
        )
        .unwrap();
    let before = owner.snapshot();
    prop_assert!(owner.apply_current(page, pending, None).is_err());
    let after = owner.snapshot();
    prop_assert_eq!(&after.document, &before.document);
    prop_assert_eq!(after.history.len(), before.history.len());
}

#[tear_pbt::test]
fn cutout_only_releases_unused_masks(refine: bool, alpha: u8) {
    use ink_engine::cutout::Snapshot;

    let doc = gallery(30, false);
    let mut engine = Engine::new(doc.clone()).unwrap();
    let snapshot = Snapshot::new(&doc, "before").unwrap();
    let commands = snapshot.apply(&doc, photo_png(alpha)).unwrap();
    let mut broken = commands.clone();
    broken.push(Command::Delete {
        id: "absent".into(),
    });
    prop_assert!(apply(&mut engine, broken).is_err());
    prop_assert_eq!(engine.document(), &doc);
    prop_assert_eq!(engine.history().count(), 0);

    let mut engine = Engine::new(doc).unwrap();
    apply(&mut engine, commands).unwrap();
    let cut = engine.document();
    let group = &cut.nodes[&cut.nodes["grid"].children[0]];
    let mask = &cut.nodes[&group.children[0]];
    let asset = mask.images().next().unwrap().to_owned();
    let shared = update("after", json!({"fill": {"type":"image","asset":asset}}));
    apply(&mut engine, vec![shared]).unwrap();
    let cut = engine.document();
    let snapshot = Snapshot::new(cut, "before").unwrap();
    let commands = if refine {
        snapshot.apply(cut, photo_png(255 - alpha))
    } else {
        snapshot.discard(cut)
    };
    apply(&mut engine, commands.unwrap()).unwrap();
    let after = engine.document();
    let expected = photo_png(alpha);
    prop_assert_eq!(after.assets[&asset].data.as_ref(), expected.as_slice());
    prop_assert_eq!(after.assets.len(), if refine { 3 } else { 2 });
}

#[tear_pbt::test]
fn cutout_checks_the_remaining_asset_budget(alpha: u8) {
    use ink_engine::cutout::Snapshot;
    use ink_model::{Asset, MAX_ASSET_BYTES};

    let mut doc = gallery(0, false);
    let png = photo_png(alpha);
    let room = MAX_ASSET_BYTES - doc.assets["shared"].data.len() - png.len();
    let padding = |size| {
        let mut bytes = photo_png(255);
        bytes.resize(size, 0);
        Asset {
            mime: "image/png".into(),
            data: bytes.into(),
        }
    };
    let block = padding(1024 * 1024);
    for i in 0..room / block.data.len() {
        doc.assets.insert(format!("block-{i}"), block.clone());
    }
    let remainder = room % block.data.len();
    doc.assets.insert("last".into(), padding(remainder));
    let snapshot = Snapshot::new(&doc, "photo").unwrap();
    prop_assert!(snapshot.apply(&doc, png.clone()).is_ok());
    doc.assets.insert("last".into(), padding(remainder + 1));
    prop_assert!(snapshot.apply(&doc, png).is_err());
}
