//! Smoothed corners bend evenly, and everything that uses the outline of a box agrees on it.

use ink_engine::Engine;
use ink_model::{Anchor, Batch, Command, Document, Kind, Node, Point, Rect};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const VIEW: Rect = Rect {
    x: -16.,
    y: -16.,
    width: 192.,
    height: 192.,
};

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Card {
    #[arbitrary(with = gens::u8_range(24..=150))]
    width: u8,
    #[arbitrary(with = gens::u8_range(24..=150))]
    height: u8,
    #[arbitrary(with = gens::u8_range(4..=60))]
    radius: u8,
    /// Percent.
    #[arbitrary(with = gens::u8_range(1..=100))]
    smoothing: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Bend {
    #[arbitrary(with = gens::u8_range(20..=75))]
    radius: u8,
    #[arbitrary(with = gens::u8_range(20..=100))]
    smoothing: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Line {
    #[arbitrary(with = gens::u8_range(0..=2))]
    align: u8,
    #[arbitrary(with = gens::u8_range(1..=10))]
    width: u8,
}

impl Card {
    fn node(self, kind: Kind, id: &str) -> Node {
        let mut node = Node {
            id: id.into(),
            name: id.into(),
            kind,
            width: self.width.into(),
            height: self.height.into(),
            radius: self.radius.into(),
            fill: fill("#204080"),
            ..Node::default()
        };
        node.shape.smoothing = f32::from(self.smoothing) / 100.;
        node
    }
}

fn fill(color: &str) -> Option<ink_model::Fill> {
    serde_json::from_value(json!({"type": "solid", "color": color})).unwrap()
}

fn page(nodes: Vec<Node>) -> Document {
    Document {
        roots: vec![nodes[0].id.clone()],
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        ..Document::default()
    }
}

fn pixels(document: &Document, scene: &Scene) -> Vec<u8> {
    ink_scene::raster(document, scene, VIEW, 1.).unwrap()
}

/// The largest difference in coverage between two pictures.
fn difference(a: &[u8], b: &[u8]) -> u8 {
    let pairs = a.chunks_exact(4).zip(b.chunks_exact(4));
    pairs.map(|(a, b)| a[3].abs_diff(b[3])).max().unwrap()
}

/// The data of every path in a drawing.
fn curves(markup: &str) -> Vec<&str> {
    let parts = markup.split(" d=\"").skip(1);
    parts.filter_map(|part| part.split('"').next()).collect()
}

fn update(engine: &mut Engine, request: &str, patch: Value) {
    let batch = Batch {
        author: "agent".into(),
        request_id: request.into(),
        base_revision: engine.document().revision,
        label: request.into(),
        commands: vec![Command::Update {
            id: "card".into(),
            patch: patch.as_object().unwrap().clone(),
        }],
    };
    engine.apply(batch).unwrap();
}

/// Turning smoothing off, with zero or null, leaves the same bytes in the file and the same
/// picture and exports as a layer that never had it.
#[tear_pbt::test]
fn no_smoothing_changes_nothing(card: Card, null: bool) {
    let mut plain = card.node(Kind::Rectangle, "card");
    plain.shape.smoothing = 0.;
    let stored = serde_json::to_string(&plain).unwrap();
    prop_assert!(!stored.contains("smoothing"));
    let before = page(vec![plain]);

    let mut engine = Engine::new(before.clone()).unwrap();
    let smoothing = f32::from(card.smoothing) / 100.;
    update(
        &mut engine,
        "on",
        json!({"shape": {"smoothing": smoothing}}),
    );
    prop_assert_eq!(engine.document().nodes["card"].shape.smoothing, smoothing);
    let off = if null { Value::Null } else { json!(0) };
    update(&mut engine, "off", json!({"shape": {"smoothing": off}}));
    let after = engine.document();
    prop_assert_eq!(serde_json::to_string(&after.nodes["card"]).unwrap(), stored);

    let scenes = [resolve(&before), resolve(after)];
    prop_assert_eq!(pixels(&before, &scenes[0]), pixels(after, &scenes[1]));
    let svg = ink_scene::svg(&before, &scenes[0], None).unwrap();
    prop_assert!(svg.contains(" rx=\""));
    prop_assert_eq!(svg, ink_scene::svg(after, &scenes[1], None).unwrap());
    let html = ink_scene::html(&before, &scenes[0], &[]).unwrap().markup;
    prop_assert!(html.contains("border-radius:"));
    prop_assert_eq!(
        html,
        ink_scene::html(after, &scenes[1], &[]).unwrap().markup
    );
}

/// Curvature and position along the curve between two anchors.
fn bend(from: &Anchor, to: &Anchor, t: f64) -> (f64, [f64; 2]) {
    let ends = [from.position, to.position];
    let points = [
        ends[0],
        from.outgoing.unwrap_or(ends[0]),
        to.incoming.unwrap_or(ends[1]),
        ends[1],
    ]
    .map(|point| [f64::from(point.x), f64::from(point.y)]);
    let u = 1. - t;
    let along = |axis: usize| {
        let [a, b, c, d] = points.map(|point| point[axis]);
        let at = u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d;
        let speed = 3. * (u * u * (b - a) + 2. * u * t * (c - b) + t * t * (d - c));
        let turn = 6. * (u * (c - 2. * b + a) + t * (d - 2. * c + b));
        (at, speed, turn)
    };
    let (x, y) = (along(0), along(1));
    let bend = (x.1 * y.2 - y.1 * x.2) / x.1.hypot(y.1).powi(3);
    (bend, [x.0, y.0])
}

/// From the side to the middle of a corner, the curve bends more and more, without a jump where
/// the arc starts. Its middle is where the middle of a plain corner is.
#[tear_pbt::test]
fn corners_bend_evenly(corner: Bend) {
    const SIDE: f32 = 240.;
    let Bend { radius, smoothing } = corner;
    let mut node = Node {
        kind: Kind::Rectangle,
        width: SIDE,
        height: SIDE,
        radius: radius.into(),
        ..Node::default()
    };
    node.shape.smoothing = f32::from(smoothing) / 100.;
    let outline = ink_paths::outline(&node).unwrap();
    let anchors = &outline.contours[0].anchors;
    let radius = f64::from(radius);
    // The first anchor ends the top left corner, and the next one starts the top right corner.
    let curve = |t: f64| bend(&anchors[1], &anchors[2], t);
    let slack = 0.02 / radius;
    prop_assert!(curve(0.).0.abs() < slack);
    let bends: Vec<f64> = (0..=32)
        .map(|step| curve(f64::from(step) / 32.).0)
        .collect();
    for pair in bends.windows(2) {
        prop_assert!(pair[1] > pair[0] - slack, "{bends:?}");
    }
    let middle = if smoothing == 100 {
        curve(1.).1
    } else {
        bend(&anchors[2], &anchors[3], 0.5).1
    };
    // Very short arcs have too few digits to measure how much they bend.
    if smoothing <= 80 {
        let arc = bend(&anchors[2], &anchors[3], 0.).0;
        prop_assert!((arc / bends[32] - 1.).abs() < 0.03, "{arc} {bends:?}");
    }
    let depth = radius * (1. - std::f64::consts::FRAC_1_SQRT_2);
    let away = (middle[0] - (f64::from(SIDE) - depth)).hypot(middle[1] - depth);
    prop_assert!(away < 0.01, "{away}");
}

/// A click finds the layer where its fill or stroke is and misses where nothing is painted.
#[tear_pbt::test]
fn clicks_match_the_picture(card: Card, filled: bool, line: Line) {
    let mut node = card.node(Kind::Rectangle, "card");
    if !filled {
        node.fill = None;
    }
    node.stroke =
        serde_json::from_value(json!({"color": "#204080", "width": f32::from(line.width)}))
            .unwrap();
    let align = ["inside", "center", "outside"][usize::from(line.align)];
    node.appearance.stroke.align = serde_json::from_value(json!(align)).unwrap();
    let document = page(vec![node]);
    let scene = resolve(&document);
    let picture = pixels(&document, &scene);
    let across = VIEW.width as usize;
    for (index, pixel) in picture.chunks_exact(4).enumerate().step_by(5) {
        let expected = match pixel[3] {
            0 => false,
            255 => true,
            _ => continue,
        };
        let point = Point {
            x: VIEW.x + (index % across) as f32 + 0.5,
            y: VIEW.y + (index / across) as f32 + 0.5,
        };
        prop_assert_eq!(scene.hit(point).is_some(), expected, "{:?}", point);
    }
}

/// A frame clips to the outline that a rectangle fills, on the canvas, under the pointer and in
/// SVG and HTML. The outline as a path looks the same.
#[tear_pbt::test]
fn clips_exports_and_paths_share_the_outline(card: Card) {
    let shape = card.node(Kind::Rectangle, "card");
    let mut path = shape.clone();
    path.kind = Kind::Path;
    path.path = ink_paths::outline(&shape).unwrap();
    path.radius = 0.;
    path.shape = Default::default();

    let mut frame = card.node(Kind::Frame, "card");
    frame.fill = None;
    frame.clip = true;
    frame.children = vec!["photo".into()];
    let photo = Node {
        id: "photo".into(),
        name: "photo".into(),
        x: -8.,
        y: -8.,
        width: frame.width + 16.,
        height: frame.height + 16.,
        fill: fill("#204080"),
        ..Node::default()
    };

    let filled = page(vec![shape]);
    let scene = resolve(&filled);
    let picture = pixels(&filled, &scene);
    let traced = page(vec![path]);
    prop_assert!(difference(&picture, &pixels(&traced, &resolve(&traced))) <= 24);

    let clipped = page(vec![frame, photo]);
    let window = resolve(&clipped);
    let cut = pixels(&clipped, &window);
    prop_assert!(difference(&picture, &cut) <= 32);
    let across = VIEW.width as usize;
    for (index, pixel) in cut.chunks_exact(4).enumerate().step_by(5) {
        if !matches!(pixel[3], 0 | 255) {
            continue;
        }
        let point = Point {
            x: VIEW.x + (index % across) as f32 + 0.5,
            y: VIEW.y + (index / across) as f32 + 0.5,
        };
        let hit = window
            .hit(point)
            .is_some_and(|item| item.node.id == "photo");
        prop_assert_eq!(hit, pixel[3] == 255, "{:?}", point);
    }

    let drawn = ink_scene::svg(&filled, &scene, None).unwrap();
    let masked = ink_scene::svg(&clipped, &window, None).unwrap();
    prop_assert_eq!(curves(&drawn), curves(&masked));
    // A pill has no room for smoothing and stays a plain rounded rectangle.
    if let [curve] = curves(&drawn)[..] {
        for (document, scene) in [(&filled, &scene), (&clipped, &window)] {
            let html = ink_scene::html(document, scene, &[]).unwrap().markup;
            prop_assert!(html.contains(curve));
            prop_assert!(!html.contains("border-radius"));
        }
    } else {
        prop_assert!(drawn.contains(" rx=\""));
    }
}
