//! Text that follows the path of its own layer.

use ink_model::{
    Anchor, Batch, Command, Contour, Document, Fill, Kind, Node, Patch, PathData, PathEdit, Point,
    Rect, TextAlign, TextPath,
};
use ink_owner::Owner;
use ink_scene::{Item, Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn at(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn line(length: f32) -> PathData {
    let anchor = |x| Anchor {
        position: at(x, 0.),
        ..Anchor::default()
    };
    PathData {
        contours: vec![Contour {
            anchors: vec![anchor(0.), anchor(length)],
            closed: false,
        }],
    }
}

/// Clockwise from the top, in a box that starts at zero.
fn circle(radius: f32) -> PathData {
    let handle = radius * 0.552_284_8;
    let turns: [(f32, f32); 4] = [(0., -1.), (1., 0.), (0., 1.), (-1., 0.)];
    let anchors = turns.map(|(x, y)| {
        let spot = at(radius + x * radius, radius + y * radius);
        // Clockwise on a page that counts down is a quarter turn from the spoke.
        let along = (-y * handle, x * handle);
        Anchor {
            position: spot,
            incoming: Some(at(spot.x - along.0, spot.y - along.1)),
            outgoing: Some(at(spot.x + along.0, spot.y + along.1)),
            smooth: true,
        }
    });
    PathData {
        contours: vec![Contour {
            anchors: anchors.into(),
            closed: true,
        }],
    }
}

fn layer(text: &str, path: PathData, style: Option<TextPath>) -> Node {
    let mut node = Node {
        id: "words".into(),
        name: "Words".into(),
        kind: Kind::Text,
        text: text.into(),
        font_size: 20.,
        fill: Some(Fill::Solid {
            color: "#112233".into(),
        }),
        path,
        ..Node::default()
    };
    node.shape.text_path = style;
    node
}

fn document(node: Node) -> Document {
    Document {
        roots: vec![node.id.clone()],
        nodes: [(node.id.clone(), node)].into(),
        ..Document::default()
    }
}

fn scene(node: Node) -> Scene {
    let document = document(node);
    document.validate().unwrap();
    resolve(&document)
}

fn words(scene: &Scene) -> &Item {
    scene.get("words").unwrap()
}

/// Every point of the drawn glyphs, in the layer's own space.
fn ink(item: &Item) -> Vec<Point> {
    let outline = item.text.as_ref().and_then(|text| text.outline.as_ref());
    let points = outline.iter().flat_map(|path| path.points());
    points.map(|point| at(point.x, point.y)).collect()
}

fn letters(seeds: &[u8]) -> String {
    let text: String = seeds
        .iter()
        .take(12)
        .map(|seed| char::from(b'a' + seed % 26))
        .collect();
    format!("n{text}")
}

/// A level path draws what the same text draws in a box, moved so that its baseline is the path.
#[tear_pbt::test]
fn a_level_path_keeps_the_shape_of_text(seeds: Vec<u8>, lift: i8, underline: bool) {
    let text = letters(&seeds);
    let mut plain = layer(&text, PathData::default(), None);
    plain.width = 1000.;
    plain.typography.underline = underline;
    let mut bent = plain.clone();
    let lift = f32::from(lift);
    bent.path = line(1000.);
    bent.shape.text_path = Some(TextPath {
        lift,
        ..TextPath::default()
    });
    let (plain, bent) = (scene(plain), scene(bent));
    let baseline = words(&plain).text.as_ref().unwrap().lines[0].baseline;
    let bounds = |scene: &Scene| {
        let points = ink(words(scene));
        let fold = |start: f32, pick: fn(f32, f32) -> f32, of: fn(&Point) -> f32| {
            points.iter().map(of).fold(start, pick)
        };
        [
            fold(f32::MAX, f32::min, |p| p.x),
            fold(f32::MAX, f32::min, |p| p.y),
            fold(f32::MIN, f32::max, |p| p.x),
            fold(f32::MIN, f32::max, |p| p.y),
        ]
    };
    let ([left, top, right, bottom], bent) = (bounds(&plain), bounds(&bent));
    let down = -baseline - lift;
    let expected = [left, top + down, right, bottom + down];
    for (got, wanted) in bent.into_iter().zip(expected) {
        prop_assert!((got - wanted).abs() < 0.05);
    }
}

/// Letters stand outside a clockwise circle and hang inside a flipped one. Where the text starts
/// only turns it, and drawing it again gives the same result.
#[tear_pbt::test]
fn a_circle_carries_text_on_either_side(seeds: Vec<u8>, step: u8, flip: bool, align: u8) {
    const RADIUS: f32 = 120.;
    let text: String = letters(&seeds)
        .chars()
        .map(|c| if "gjpqy".contains(c) { 'x' } else { c })
        .collect();
    let style = TextPath {
        offset: f32::from(step) / 255.,
        lift: 4.,
        flip,
    };
    let mut node = layer(&text, circle(RADIUS), Some(style));
    (node.width, node.height) = (RADIUS * 2., RADIUS * 2.);
    let aligns = [TextAlign::Left, TextAlign::Center, TextAlign::Right];
    node.typography.align = aligns[usize::from(align % 3)];
    let drawn = scene(node.clone());
    let points = ink(words(&drawn));
    prop_assert!(!points.is_empty());
    for point in &points {
        let away = (point.x - RADIUS).hypot(point.y - RADIUS);
        prop_assert!(if flip { away < RADIUS } else { away > RADIUS });
        prop_assert!((away - RADIUS).abs() < 30.);
    }
    prop_assert_eq!(&points, &ink(words(&scene(node.clone()))));

    node.shape.text_path = Some(TextPath {
        offset: 0.,
        ..style
    });
    let turned = ink(words(&scene(node)));
    prop_assert_eq!(turned.len(), points.len());
    let sign = if flip { -1. } else { 1. };
    let (sin, cos) = (style.offset * std::f32::consts::TAU * sign).sin_cos();
    for (from, to) in turned.iter().zip(&points) {
        let (x, y) = (from.x - RADIUS, from.y - RADIUS);
        let expected = at(RADIUS + x * cos - y * sin, RADIUS + x * sin + y * cos);
        // Four cubics are not quite a circle.
        prop_assert!((expected.x - to.x).hypot(expected.y - to.y) < 0.6);
    }
}

/// Text that is longer than its path loses its end and says so. Making room brings it back.
#[tear_pbt::test]
fn an_open_path_cuts_text_at_its_end(length: u8) {
    let length = f32::from(length) + 1.;
    let text = "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn";
    let style = Some(TextPath::default());
    let mut node = layer(text, line(length), style);
    (node.width, node.height) = (length, 0.);
    let short = scene(node.clone());
    let item = words(&short);
    let block = item.text.as_ref().unwrap();
    prop_assert!(block.width > item.local.width);
    prop_assert_eq!(&item.node.text, text);
    // A letter stays while its middle is on the path.
    prop_assert!(ink(item).iter().all(|point| point.x < length + 20.));

    (node.path, node.width) = (line(2000.), 2000.);
    let long = scene(node);
    let item = words(&long);
    prop_assert!(item.text.as_ref().unwrap().width <= item.local.width);
    prop_assert!(ink(item).len() > ink(words(&short)).len());
}

/// What is drawn can be clicked, and the empty middle of a circle cannot.
#[tear_pbt::test]
fn clicks_find_the_letters(x: i8, y: i8) {
    const RADIUS: f32 = 200.;
    let mut node = layer("nnnnnnnn", circle(RADIUS), Some(TextPath::default()));
    (node.x, node.y) = (f32::from(x), f32::from(y));
    (node.width, node.height) = (RADIUS * 2., RADIUS * 2.);
    let scene = scene(node);
    let item = words(&scene);
    for point in ink(item) {
        prop_assert!(scene.hit_within(item.to_world(point), 0.1).is_some());
    }
    let middle = item.to_world(at(RADIUS, RADIUS));
    prop_assert!(scene.hit(middle).is_none());
}

fn patch(value: Value) -> Patch {
    value.as_object().unwrap().clone()
}

fn apply(owner: &Owner, request: &str, commands: Vec<Command>) {
    owner
        .apply(Batch {
            author: "agent".into(),
            request_id: request.into(),
            base_revision: owner.revision(),
            label: request.into(),
            commands,
        })
        .unwrap();
}

/// Words, curve and settings stay editable through ordinary edits, undo and a saved file.
#[tear_pbt::test]
fn text_and_curve_survive_edits_and_reopening(seeds: Vec<u8>, step: i8, flip: bool, grow: bool) {
    let owner = Owner::new(Document::default()).unwrap();
    let node = layer("Before", circle(100.), Some(TextPath::default()));
    apply(
        &owner,
        "create",
        vec![Command::Create {
            node,
            parent: None,
            index: None,
        }],
    );
    let created = owner.snapshot().document.nodes["words"].clone();
    // The box fits the curve, as it does for a path.
    prop_assert!((created.width - 200.).abs() < 0.1 && (created.height - 200.).abs() < 0.1);

    let text = letters(&seeds);
    let offset = f32::from(step) / 128.;
    let update = |value| Command::Update {
        id: "words".into(),
        patch: patch(value),
    };
    apply(&owner, "type", vec![update(json!({ "text": text }))]);
    apply(
        &owner,
        "slide",
        vec![update(
            json!({ "shape": { "text_path": { "offset": offset, "flip": flip } } }),
        )],
    );
    let size = if grow { 300. } else { 150. };
    apply(
        &owner,
        "resize",
        vec![update(json!({ "width": size, "height": size }))],
    );
    let resized = owner.snapshot().document.nodes["words"].clone();
    let bounds = ink_paths::bounds(&resized.path).unwrap();
    prop_assert!((bounds.width - size).abs() < 0.1 && (bounds.height - size).abs() < 0.1);
    apply(
        &owner,
        "bend",
        vec![Command::EditPath {
            id: "words".into(),
            edit: PathEdit::Move {
                contour: 0,
                index: 0,
                position: at(size / 2., -40.),
            },
        }],
    );
    let before = owner.snapshot();
    let edited = &before.document.nodes["words"];
    prop_assert_eq!(&edited.text, &text);
    prop_assert!(edited.path != resized.path);
    prop_assert_eq!(
        edited.shape.text_path,
        Some(TextPath {
            offset,
            lift: 0.,
            flip
        })
    );

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("curve.ink");
    owner.save_as(&file).unwrap();
    drop(owner);
    let owner = Owner::open(&file).unwrap();
    let after = owner.snapshot();
    prop_assert_eq!(&after.document.nodes["words"], edited);
    prop_assert_eq!(ink(words(&after.scene)), ink(words(&before.scene)));

    // Without the setting it is ordinary text again, and the file no longer mentions it.
    apply(
        &owner,
        "straighten",
        vec![update(json!({ "shape": { "text_path": null } }))],
    );
    let plain = owner.snapshot().document.nodes["words"].clone();
    prop_assert_eq!(&plain.text, &text);
    prop_assert!(!json!(plain).to_string().contains("text_path"));
}

/// Exports show the glyphs where the canvas does instead of setting the text straight.
#[tear_pbt::test]
fn exports_keep_the_curve(step: u8) {
    let style = TextPath {
        offset: f32::from(step) / 255.,
        ..TextPath::default()
    };
    let mut node = layer("Round trip", circle(80.), Some(style));
    (node.width, node.height) = (160., 160.);
    let document = document(node);
    let scene = resolve(&document);
    let html = ink_scene::html(&document, &scene, &[]).unwrap();
    prop_assert!(!html.markup.contains("Round trip</div>"));
    prop_assert!(
        html.warnings
            .iter()
            .any(|warning| warning.contains("follow its path"))
    );
    let svg = ink_scene::svg(&document, &scene, None).unwrap();
    prop_assert!(svg.contains("<path"));
    let area = Rect {
        x: -40.,
        y: -40.,
        width: 240.,
        height: 240.,
    };
    let pixels = ink_scene::raster(&document, &scene, area, 1.).unwrap();
    prop_assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
}

/// The handle on the canvas reads back the distance of a place it was given.
#[tear_pbt::test]
fn places_on_a_track_know_their_distance(share: u8, flip: bool, closed: bool) {
    let path = if closed { circle(90.) } else { line(300.) };
    let track = ink_paths::Track::new(&path, flip).unwrap();
    let distance = f32::from(share) / 256. * track.length();
    let spot = track.at(distance).unwrap();
    let found = track.nearest(spot.point);
    let apart = (found - distance).abs();
    // The two ends of a closed track are one place.
    prop_assert!(apart < 0.1 || closed && track.length() - apart < 0.1);
}

/// A curve that only an instance has resizes with the text, and the component stays straight.
#[tear_pbt::test]
fn an_instance_resizes_its_own_curve(grow: bool) {
    let owner = Owner::new(Document::default()).unwrap();
    let frame = Node {
        id: "card".into(),
        name: "Card".into(),
        kind: Kind::Frame,
        width: 400.,
        height: 400.,
        ..Node::default()
    };
    let create = |node, parent: Option<&str>| Command::Create {
        node,
        parent: parent.map(str::to_owned),
        index: None,
    };
    let make = vec![
        create(frame, None),
        create(layer("Straight", PathData::default(), None), Some("card")),
        Command::MakeComponent { id: "card".into() },
        Command::Instantiate {
            master: "card".into(),
            id: "copy".into(),
            parent: None,
            x: 500.,
            y: 0.,
        },
    ];
    apply(&owner, "make", make);
    let set = |value| Command::Override {
        id: "copy".into(),
        target: "words".into(),
        patch: patch(value),
    };
    let bend = json!({ "path": circle(100.), "shape": { "text_path": {} } });
    apply(&owner, "bend", vec![set(bend)]);
    let size = if grow { 300. } else { 120. };
    apply(
        &owner,
        "resize",
        vec![set(json!({ "width": size, "height": size }))],
    );
    let snapshot = owner.snapshot();
    let item = snapshot.scene.get("copy/words").unwrap();
    let bounds = ink_paths::bounds(&item.node.path).unwrap();
    prop_assert!((bounds.width - size).abs() < 0.1);
    prop_assert!(!ink(item).is_empty());
    prop_assert!(snapshot.document.nodes["words"].text_path().is_none());
}

/// Letters on a curve stay text in a PDF.
#[tear_pbt::test]
fn a_pdf_keeps_curved_text_selectable(step: u8) {
    let style = TextPath {
        offset: f32::from(step) / 255.,
        ..TextPath::default()
    };
    let mut node = layer("Harbour", circle(80.), Some(style));
    (node.width, node.height) = (160., 160.);
    let document = document(node);
    let scene = resolve(&document);
    let pdf = ink_scene::deck::pdf(&document, &scene, &["words".into()], 1.).unwrap();
    let warned = pdf
        .warnings
        .iter()
        .any(|warning| warning.contains("selected"));
    prop_assert!(!warned);
}
