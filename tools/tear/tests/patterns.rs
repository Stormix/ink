//! Patterns repeat a layer where their numbers say, follow it wherever it is, and never repeat
//! themselves.

use ink_engine::Engine;
use ink_model::{
    Batch, Command, Document, Fill, Kind, Node, Page, Paint, Pattern, Point, Rect, Source, Tiling,
};
use ink_scene::{Scene, raster, resolve, resolve_for_editor, svg};
use serde_json::json;
use tear_pbt::prelude::*;

const AREA: Rect = Rect {
    x: 40.,
    y: 30.,
    width: 120.,
    height: 90.,
};
const UNDER: &str = "#102030";
const COPY: &str = "#E04020";

fn solid(color: &str) -> Option<Fill> {
    Some(Fill::Solid {
        color: color.into(),
    })
}

fn shape(id: &str, area: Rect, fill: Option<Fill>) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height,
        fill,
        ..Node::default()
    }
}

fn painted(id: &str, pattern: Pattern) -> Node {
    let mut node = shape(id, AREA, None);
    let source = Source::Solid {
        color: UNDER.into(),
    };
    let paint = Paint {
        source,
        ..Paint::default()
    };
    node.appearance.fills = vec![paint.with_pattern(pattern)];
    node
}

fn frame(id: &str, children: &[&str]) -> Node {
    let area = Rect {
        x: 400.,
        y: 0.,
        width: 200.,
        height: 200.,
    };
    Node {
        kind: Kind::Frame,
        children: children.iter().map(|id| (*id).to_owned()).collect(),
        ..shape(id, area, None)
    }
}

fn document(roots: &[&str], nodes: Vec<Node>) -> Document {
    let document = Document {
        roots: roots.iter().map(|id| (*id).to_owned()).collect(),
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    };
    document.validate().unwrap();
    document
}

fn pixels(document: &Document, scene: &Scene) -> Vec<u8> {
    raster(document, scene, AREA, 1.).unwrap()
}

fn is_only(rows: &[u8], color: [u8; 3]) -> bool {
    rows.chunks_exact(4)
        .all(|pixel| pixel[..3] == color && pixel[3] == 255)
}

fn apply(engine: &mut Engine, id: &str, commands: Vec<Command>) {
    let batch = Batch {
        author: "test".into(),
        request_id: id.into(),
        base_revision: engine.document().revision,
        label: id.into(),
        commands,
    };
    engine
        .apply_on(ink_model::DEFAULT_PAGE, batch)
        .map_err(|error| error.to_string())
        .unwrap();
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Layout {
    #[arbitrary(with = gens::u8_range(4..=30))]
    width: u8,
    #[arbitrary(with = gens::u8_range(4..=30))]
    height: u8,
    #[arbitrary(with = gens::u8_range(0..=20))]
    gap_x: u8,
    #[arbitrary(with = gens::u8_range(0..=20))]
    gap_y: u8,
    #[arbitrary(with = gens::u8_range(0..=80))]
    move_x: u8,
    #[arbitrary(with = gens::u8_range(0..=80))]
    move_y: u8,
    brick: bool,
    /// Far enough apart to be drawn in place instead of from one picture.
    far: bool,
}

#[tear_pbt::test]
fn copies_land_where_the_numbers_say(layout: Layout) {
    let [w, h, gap_x, gap_y, x, y] = [
        layout.width,
        layout.height,
        layout.gap_x,
        layout.gap_y,
        layout.move_x,
        layout.move_y,
    ]
    .map(i32::from);
    // Half a step has to be whole pixels for exact edges.
    let gap_x = gap_x + (w + gap_x) % 2 + if layout.far { 600 } else { 0 };
    let (move_x, move_y) = (x - 40, y - 40);
    let pattern = Pattern {
        tiling: if layout.brick {
            Tiling::Brick
        } else {
            Tiling::Grid
        },
        spacing: Point {
            x: gap_x as f32,
            y: gap_y as f32,
        },
        offset: Point {
            x: move_x as f32,
            y: move_y as f32,
        },
        ..Pattern::of("tile")
    };
    let size = Rect {
        x: 500.,
        y: 17.,
        width: w as f32,
        height: h as f32,
    };
    let tile = shape("tile", size, solid(COPY));
    let document = document(&["tile", "box"], vec![tile, painted("box", pattern)]);
    let rows = pixels(&document, &resolve(&document));
    let (across, down) = (w + gap_x, h + gap_y);
    for (index, pixel) in rows.chunks_exact(4).enumerate() {
        let (x, y) = ((index % 120) as i32 - move_x, (index / 120) as i32 - move_y);
        let odd = layout.brick && y.div_euclid(down).rem_euclid(2) == 1;
        let x = if odd { x - across / 2 } else { x };
        let covered = x.rem_euclid(across) < w && y.rem_euclid(down) < h;
        prop_assert!(pixel[3].abs_diff(if covered { 255 } else { 0 }) <= 2);
        if covered {
            let near = pixel[..3].iter().zip([0xE0u8, 0x40, 0x20]);
            prop_assert!(near.into_iter().all(|(a, b)| a.abs_diff(b) <= 2));
        }
    }
}

/// Where the repeated layer is.
#[derive(Clone, Copy, Debug, Arbitrary)]
struct Place {
    other_page: bool,
    hidden: bool,
    /// Another pattern is between the box and the layer.
    through: bool,
}

fn placed(place: Place) -> Document {
    let part = Rect {
        x: 5.,
        y: 5.,
        width: 10.,
        height: 10.,
    };
    let mut tile = frame("tile", &["part"]);
    (tile.width, tile.height) = (20., 20.);
    tile.visible = !place.hidden;
    let part = if place.through {
        let mut part = painted("part", Pattern::of("deep"));
        (part.x, part.y, part.width, part.height) = (5., 5., 10., 10.);
        part
    } else {
        shape("part", part, solid(COPY))
    };
    let deep = Rect {
        x: 700.,
        y: 0.,
        width: 5.,
        height: 5.,
    };
    let mut nodes = vec![
        tile,
        part,
        painted("box", Pattern::of("tile")),
        shape("deep", deep, solid(COPY)),
    ];
    let mut document = Document::default();
    if place.other_page {
        document.pages.push(Page {
            id: "library".into(),
            name: "Library".into(),
        });
        for node in &mut nodes {
            if node.id != "box" {
                node.page_id = "library".into();
            }
        }
    }
    document.roots = ["tile", "deep", "box"].map(str::to_owned).to_vec();
    document.nodes = nodes
        .into_iter()
        .map(|node| (node.id.clone(), node))
        .collect();
    document.validate().unwrap();
    document
}

#[tear_pbt::test]
fn edits_to_a_repeated_layer_reach_its_copies(place: Place, color: [u8; 3], by_page: bool) {
    let before = placed(place);
    let first = before.pages[0].id.clone();
    let mut after = before.clone();
    let [r, g, b] = color;
    let changed = if place.through { "deep" } else { "part" };
    after.nodes.get_mut(changed).unwrap().fill = solid(&format!("#{r:02X}{g:02X}{b:02X}"));

    let whole = resolve_for_editor(&before);
    let update = whole.update(&before, &after).unwrap();
    let (old, new, fresh) = if by_page {
        let old = whole.page(&before.page_view(&first).unwrap()).unwrap();
        let new = update.page(&after, &first).unwrap();
        let fresh = resolve_for_editor(&after.page_view(&first).unwrap());
        (old, new, fresh)
    } else {
        (
            whole.clone(),
            update.scene(&after).unwrap(),
            resolve_for_editor(&after),
        )
    };
    prop_assert_eq!(pixels(&after, &new), pixels(&after, &fresh));
    prop_assert!(pixels(&before, &old).iter().any(|byte| *byte != 0));
    if pixels(&before, &old) != pixels(&after, &new) {
        let areas = new.damage(&old);
        let covers = |area: &Rect| {
            area.x <= AREA.x
                && area.y <= AREA.y
                && area.x + area.width >= AREA.x + AREA.width
                && area.y + area.height >= AREA.y + AREA.height
        };
        prop_assert!(areas.is_none_or(|areas| areas.iter().any(covers)));
        prop_assert!(new.changed_items(&old).any(|item| item.node.id == "box"));
    }

    // Its place on the page is not part of the picture.
    let mut moved = after.clone();
    moved.nodes.get_mut("tile").unwrap().x += 33.3;
    let last = update.scene(&after).unwrap();
    let next = last.updated(&after, &moved).unwrap();
    prop_assert_eq!(pixels(&after, &last), pixels(&moved, &next));
    prop_assert!(!next.changed_items(&last).any(|item| item.node.id == "box"));
}

#[tear_pbt::test]
fn loops_end_and_show_the_paint_under_them(length: u8, back: u8) {
    // Each frame holds a box that repeats the next frame, and the last one goes back to another.
    let length = usize::from(length % 9) + 1;
    let back = usize::from(back) % length;
    let mut nodes = Vec::new();
    let frames: Vec<String> = (0..length).map(|index| format!("frame{index}")).collect();
    for index in 0..length {
        let next = if index + 1 == length { back } else { index + 1 };
        let id = format!("box{index}");
        nodes.push(frame(&frames[index], &[&id]));
        nodes.push(painted(&id, Pattern::of(&frames[next])));
    }
    nodes.push(painted("box", Pattern::of("box")));
    let mut roots: Vec<&str> = frames.iter().map(String::as_str).collect();
    roots.push("box");
    let document = document(&roots, nodes);
    for index in 0..length {
        let next = if index + 1 == length { back } else { index + 1 };
        let looped = document.pattern_loops(&format!("box{index}"), &frames[next]);
        prop_assert_eq!(looped, index >= back);
    }
    let scene = resolve_for_editor(&document);
    prop_assert!(is_only(&pixels(&document, &scene), [0x10, 0x20, 0x30]));
    let frame = scene.get(&frames[length - 1]).unwrap().bounds;
    let inside = Rect {
        x: frame.x + AREA.x,
        y: frame.y + AREA.y,
        ..AREA
    };
    let mut alone = document.clone();
    alone.roots = vec![frames[length - 1].clone()];
    let scene = resolve(&alone);
    prop_assert!(is_only(
        &raster(&alone, &scene, inside, 1.).unwrap(),
        [0x10, 0x20, 0x30]
    ));
}

#[tear_pbt::test]
fn patterns_survive_copies_files_and_exports(place: Place) {
    let document = placed(place);
    let look = pixels(&document, &resolve(&document));

    let saved: Document = serde_json::from_str(&serde_json::to_string(&document).unwrap()).unwrap();
    prop_assert_eq!(&saved, &document);

    let page = document.export_page(&document.pages[0].id).unwrap();
    prop_assert!(page.nodes.contains_key("tile"));
    prop_assert_eq!(&look, &pixels(&page, &resolve(&page)));

    let markup = svg(&document, &resolve(&document), Some("box")).unwrap();
    prop_assert!(markup.contains("<pattern "));
    prop_assert!(!markup.contains("id=\"tile\"") && !markup.contains("id=\"part\""));

    let mut engine = Engine::new(document.clone()).unwrap();
    apply(
        &mut engine,
        "delete",
        vec![
            Command::DocumentScope,
            Command::Delete { id: "tile".into() },
        ],
    );
    let gone = engine.document().clone();
    prop_assert!(is_only(&pixels(&gone, &resolve(&gone)), [0x10, 0x20, 0x30]));
}

#[test]
fn copies_of_both_layers_belong_together() {
    let mut inside = painted("inside", Pattern::of("tile"));
    inside.x = 50.;
    let size = Rect {
        width: 10.,
        height: 10.,
        ..Rect::default()
    };
    let nodes = vec![
        frame("card", &["tile", "inside"]),
        shape("tile", size, solid(COPY)),
        inside,
    ];
    let mut engine = Engine::new(document(&["card"], nodes)).unwrap();
    let copy = |id: &str, new_id: &str| Command::Duplicate {
        id: id.into(),
        new_id: new_id.into(),
        offset: Point::default(),
    };
    apply(
        &mut engine,
        "copy",
        vec![copy("card", "card2"), copy("inside", "alone")],
    );
    let layer = |id: &str| {
        let node = &engine.document().nodes[id];
        node.appearance.fills[0]
            .pattern
            .as_ref()
            .unwrap()
            .layer
            .clone()
    };
    let inner = engine.document().nodes["card2"].children.clone();
    assert_eq!(layer(&inner[1]), inner[0]);
    assert_eq!(layer("alone"), "tile");
}

#[test]
fn defaults_and_limits() {
    let read = |value| serde_json::from_value::<Paint>(value);
    let plain = json!({"source": {"type": "solid", "color": "#FFFFFF"}});
    let plain = read(plain).unwrap();
    assert!(
        serde_json::to_value(&plain)
            .unwrap()
            .get("pattern")
            .is_none()
    );
    let paint = read(json!({"pattern": {"layer": "a"}})).unwrap();
    assert_eq!(paint.pattern, Some(Pattern::of("a")));
    assert!(read(json!({"pattern": {"layer": "a", "angle": 4}})).is_err());
    for wrong in [
        json!({"layer": ""}),
        json!({"layer": "a", "scale": 0}),
        json!({"layer": "a", "spacing": {"x": 1e9, "y": 0}}),
    ] {
        let mut node = shape("a", AREA, None);
        node.appearance.fills = vec![read(json!({ "pattern": wrong })).unwrap()];
        assert!(node.appearance.validate().is_err());
    }
    // Hexagons as wide as √3/2 of their height interlock, and circles touch.
    let hexagon = Pattern {
        tiling: Tiling::Hexagon,
        ..Pattern::of("a")
    };
    let ([_, row], shift) = hexagon.steps(3f32.sqrt() * 50., 100.);
    assert!((row - 75.).abs() < 0.01 && (shift - 43.3).abs() < 0.01);
    let ([across, row], shift) = hexagon.steps(100., 100.);
    assert!((shift.hypot(row) - across).abs() < 0.01);
}
