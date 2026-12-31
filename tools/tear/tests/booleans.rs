//! Boolean groups follow their shapes, and flattening one changes nothing but what can be edited.

use ink_engine::Engine;
use ink_model::{Batch, BooleanOp, Command, Document, Kind, Node, Patch, Point, Rect};
use ink_owner::Library;
use ink_scene::{Scene, resolve, resolve_for_editor};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const OPERATIONS: [BooleanOp; 4] = [
    BooleanOp::Union,
    BooleanOp::Subtract,
    BooleanOp::Intersect,
    BooleanOp::Xor,
];
const VIEW: Rect = Rect {
    x: -80.,
    y: -80.,
    width: 320.,
    height: 320.,
};

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Shape {
    #[arbitrary(with = gens::u8_range(0..=3))]
    kind: u8,
    #[arbitrary(with = gens::u8_range(0..=80))]
    x: u8,
    #[arbitrary(with = gens::u8_range(0..=80))]
    y: u8,
    #[arbitrary(with = gens::u8_range(8..=80))]
    width: u8,
    #[arbitrary(with = gens::u8_range(8..=80))]
    height: u8,
    #[arbitrary(with = gens::u8_range(0..=23))]
    turn: u8,
    flip: bool,
}

#[derive(Clone, Debug, Arbitrary)]
struct Shapes {
    #[arbitrary(with = gens::vec(Shape::arbitrary(), 2..=4))]
    list: Vec<Shape>,
}

impl Shape {
    fn node(self, id: &str) -> Node {
        let mut node = Node {
            id: id.into(),
            name: id.into(),
            kind: if self.kind == 1 {
                Kind::Ellipse
            } else {
                Kind::Rectangle
            },
            x: self.x.into(),
            y: self.y.into(),
            width: self.width.into(),
            height: self.height.into(),
            rotation: f32::from(self.turn) * 15.,
            flip_x: self.flip,
            fill: serde_json::from_value(json!({"type": "solid", "color": "#204080"})).unwrap(),
            ..Node::default()
        };
        match self.kind {
            2 => node.radius = 6.,
            3 => node.shape.polygon = Some(ink_model::Polygon { sides: 5 }),
            _ => {}
        }
        node
    }
}

fn operation(pick: u8) -> BooleanOp {
    OPERATIONS[usize::from(pick % 4)]
}

fn page(shapes: &[Shape]) -> (Document, Vec<String>) {
    let ids: Vec<String> = (0..shapes.len()).map(|index| format!("s{index}")).collect();
    let nodes = shapes.iter().zip(&ids);
    let nodes = nodes.map(|(shape, id)| (id.clone(), shape.node(id)));
    let document = Document {
        roots: ids.clone(),
        nodes: nodes.collect(),
        ..Document::default()
    };
    (document, ids)
}

fn apply(engine: &mut Engine, id: &str, commands: Vec<Command>) -> Result<(), String> {
    let batch = Batch {
        author: "agent".into(),
        request_id: id.into(),
        base_revision: engine.document().revision,
        label: id.into(),
        commands,
    };
    engine.apply(batch).map(|_| ()).map_err(|e| e.to_string())
}

fn update(id: &str, patch: Value) -> Command {
    Command::Update {
        id: id.into(),
        patch: patch.as_object().unwrap().clone(),
    }
}

fn grouped(shapes: &[Shape], operation: BooleanOp) -> (Engine, Vec<String>) {
    let (document, ids) = page(shapes);
    let mut engine = Engine::new(document).unwrap();
    let command = Command::BooleanGroup {
        ids: ids.clone(),
        operation,
        new_id: "group".into(),
    };
    apply(&mut engine, "group", vec![command]).unwrap();
    (engine, ids)
}

fn pixels(document: &Document) -> Vec<u8> {
    ink_scene::raster(document, &resolve(document), VIEW, 1.).unwrap()
}

/// Pixels where two pictures differ by more than the rounding of an edge.
fn differences(a: &[u8], b: &[u8]) -> usize {
    let pairs = a.chunks_exact(4).zip(b.chunks_exact(4));
    pairs.filter(|(a, b)| a[3].abs_diff(b[3]) > 24).count()
}

/// The coverage each pixel should have, away from every edge, from the shapes drawn one by one.
fn expected(shapes: &[Vec<u8>], operation: BooleanOp, pixel: usize) -> Option<bool> {
    let mut inside = Vec::with_capacity(shapes.len());
    for shape in shapes {
        match shape[pixel * 4 + 3] {
            0 => inside.push(false),
            255 => inside.push(true),
            _ => return None,
        }
    }
    Some(match operation {
        BooleanOp::Union => inside.iter().any(|on| *on),
        BooleanOp::Subtract => inside[0] && !inside[1..].iter().any(|on| *on),
        BooleanOp::Intersect => inside.iter().all(|on| *on),
        BooleanOp::Xor => inside.iter().filter(|on| **on).count() % 2 == 1,
    })
}

fn alone(document: &Document, ids: &[String]) -> Vec<Vec<u8>> {
    let one = |id: &String| {
        let mut document = document.clone();
        let mut node = document.nodes[id].clone();
        if let Some(group) = document.nodes.get("group") {
            (node.x, node.y) = (node.x + group.x, node.y + group.y);
        }
        document.roots = vec![id.clone()];
        document.nodes = [(id.clone(), node)].into();
        pixels(&document)
    };
    ids.iter().map(one).collect()
}

/// How many pixels away from the edges are not what the operation says.
fn wrong(document: &Document, ids: &[String], operation: BooleanOp) -> usize {
    let shapes = alone(document, ids);
    let picture = pixels(document);
    (0..picture.len() / 4)
        .filter(|&pixel| {
            let alpha = picture[pixel * 4 + 3];
            expected(&shapes, operation, pixel).is_some_and(|on| (alpha > 127) != on)
        })
        .count()
}

/// Every operation covers what its shapes say, before and after a shape moves inside the group and
/// the operation changes. Undoing all of it brings the shapes back as they were.
#[tear_pbt::test]
fn the_outline_follows_the_shapes(shapes: Shapes, picks: [u8; 2], to: [u8; 2]) {
    let shapes = shapes.list;
    let [first, second] = picks.map(operation);
    let (before, _) = page(&shapes);
    let (mut engine, ids) = grouped(&shapes, first);
    prop_assert!(wrong(engine.document(), &ids, first) <= 4);
    for id in &ids {
        prop_assert_eq!(&engine.document().nodes[id].fill, &before.nodes[id].fill);
    }

    let last = ids.last().unwrap();
    let place = json!({"x": to[0] % 80, "y": to[1] % 80, "rotation": 0});
    apply(&mut engine, "move", vec![update(last, place)]).unwrap();
    let change = json!({"shape": {"boolean": second}});
    apply(&mut engine, "change", vec![update("group", change)]).unwrap();
    prop_assert!(wrong(engine.document(), &ids, second) <= 4);

    // Moving a shape to where it is or keeping the operation makes no edit to undo.
    let edits = engine.document().revision - before.revision;
    for step in 0..edits {
        engine
            .undo("agent", &format!("undo-{step}"), None, true)
            .unwrap();
    }
    prop_assert_eq!(&engine.document().nodes, &before.nodes);
    prop_assert_eq!(&engine.document().roots, &before.roots);
}

/// A point move on a primitive is one undo step, retaining the original layer and its siblings.
#[tear_pbt::test]
fn first_point_edit_keeps_the_layer(shapes: Shapes) {
    let (before, ids) = page(&shapes.list);
    let mut engine = Engine::new(before.clone()).unwrap();
    let id = ids[0].clone();
    let layer = &before.nodes[&id];
    let mut position = ink_paths::outline(layer).unwrap().contours[0].anchors[0].position;
    position.x += 3.;
    let edit = ink_model::PathEdit::Move {
        contour: 0,
        index: 0,
        position,
    };
    apply(
        &mut engine,
        "move point",
        vec![
            Command::Flatten { id: id.clone() },
            Command::EditPath {
                id: id.clone(),
                edit,
            },
        ],
    )
    .unwrap();
    let changed = engine.document();
    prop_assert_eq!(&changed.roots, &before.roots);
    prop_assert_eq!(changed.nodes[&id].kind, Kind::Path);
    prop_assert_eq!(&changed.nodes[&id].fill, &layer.fill);
    prop_assert_eq!(changed.revision, before.revision + 1);
    engine.undo("agent", "undo", None, true).unwrap();
    prop_assert_eq!(&engine.document().nodes, &before.nodes);
    prop_assert_eq!(&engine.document().roots, &before.roots);
}

/// Converting a shape keeps the corner that a variable gives it.
#[tear_pbt::test]
fn converting_keeps_a_variable_corner(own: u8, shared: u8) {
    let mut node = Node {
        id: "card".into(),
        name: "Card".into(),
        kind: Kind::Rectangle,
        width: 80.,
        height: 60.,
        radius: (own % 20 + 1).into(),
        ..Node::default()
    };
    node.design
        .bindings
        .insert("radius".into(), "corner".into());
    let mut drawn = node.clone();
    let shared = f32::from(shared % 20 + 1);
    drawn.radius = shared;
    let mut document = Document {
        roots: vec!["card".into()],
        nodes: [("card".into(), node)].into(),
        ..Document::default()
    };
    document.design.variables.insert(
        "corner".into(),
        ink_model::Variable::new(
            ink_model::VariableKind::Number,
            ink_model::Term::Number(shared.into()),
        ),
    );
    let mut engine = Engine::new(document).unwrap();
    apply(
        &mut engine,
        "convert",
        vec![Command::Flatten { id: "card".into() }],
    )
    .unwrap();
    let path = &engine.document().nodes["card"];
    prop_assert_eq!(&path.path, &ink_paths::outline(&drawn).unwrap());
    prop_assert!(path.design.bindings.is_empty());
}

/// Shapes the clipping library crashed on, which drew nothing, and shapes it lost an area of.
#[tear_pbt::test(runs = 1)]
fn closely_fitting_shapes_keep_their_areas(_once: u8) {
    let shape = |kind, width, height, turn| Shape {
        kind,
        x: 0,
        y: 0,
        width,
        height,
        turn,
        flip: false,
    };
    let crashed = [shape(0, 8, 8, 0), shape(1, 8, 22, 21), shape(0, 8, 14, 6)];
    let bar = Shape {
        y: 32,
        flip: true,
        ..shape(0, 36, 8, 12)
    };
    let cut_short = [
        bar,
        Shape {
            y: 14,
            ..shape(1, 16, 49, 19)
        },
    ];
    for shapes in [&crashed[..], &cut_short] {
        let (engine, ids) = grouped(shapes, BooleanOp::Union);
        prop_assert!(wrong(engine.document(), &ids, BooleanOp::Union) <= 4);
    }

    let lost = [shape(0, 12, 36, 0), shape(1, 8, 46, 9), shape(0, 8, 8, 0)];
    let (mut engine, ids) = grouped(&lost, BooleanOp::Xor);
    let place = json!({"x": 12, "y": 7});
    apply(&mut engine, "move", vec![update(&ids[1], place)]).unwrap();
    prop_assert!(wrong(engine.document(), &ids, BooleanOp::Xor) <= 4);
}

/// Flattening draws the same picture, also with a gradient, which depends on the box.
#[tear_pbt::test]
fn flattening_keeps_the_picture(shapes: Shapes, pick: u8, is_gradient: bool, turn: u8) {
    let shapes = shapes.list;
    let (mut engine, ids) = grouped(&shapes, operation(pick));
    let mut patch = json!({"rotation": f32::from(turn % 24) * 15.});
    if is_gradient {
        patch["fill"] = json!({"type": "linear", "angle": 0, "stops": [
            {"offset": 0, "color": "#FF000000"}, {"offset": 1, "color": "#0000FFFF"}
        ]});
    }
    apply(&mut engine, "paint", vec![update("group", patch)]).unwrap();
    let group = engine.document().clone();
    let is_empty = pixels(&group).iter().all(|byte| *byte == 0);
    let flatten = Command::Flatten { id: "group".into() };
    let done = apply(&mut engine, "flatten", vec![flatten]);
    if done.is_err() {
        prop_assert!(is_empty);
        prop_assert_eq!(&engine.document().nodes, &group.nodes);
        return;
    }
    let path = &engine.document().nodes["group"];
    prop_assert_eq!(path.kind, Kind::Path);
    prop_assert!(path.children.is_empty());
    prop_assert!(
        ids.iter()
            .all(|id| !engine.document().nodes.contains_key(id))
    );
    prop_assert!(differences(&pixels(&group), &pixels(engine.document())) <= 4);

    engine.undo("agent", "undo", None, true).unwrap();
    prop_assert_eq!(&engine.document().nodes, &group.nodes);
}

/// A saved group opens with its shapes, and what they are set to still changes the outline.
#[tear_pbt::test(runs = 24)]
fn a_group_survives_save_and_reopen(shapes: Shapes, pick: u8) {
    let shapes = shapes.list;
    let operation = operation(pick);
    let (engine, ids) = grouped(&shapes, operation);
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let owner = library.create(engine.document().clone()).unwrap();
    let path = folder.path().join("shapes.ink");
    owner.save_as(&path).unwrap();
    drop(owner);

    let owner = ink_owner::Owner::open(&path).unwrap();
    let opened = (*owner.snapshot().document).clone();
    prop_assert_eq!(&opened.nodes, &engine.document().nodes);
    prop_assert_eq!(opened.nodes["group"].boolean(), Some(operation));
    let mut engine = Engine::new(opened).unwrap();
    let place = json!({"x": 12, "y": 7});
    apply(&mut engine, "move", vec![update(&ids[1], place)]).unwrap();
    prop_assert!(wrong(engine.document(), &ids, operation) <= 4);
}

/// Drawing only the areas that a change reports gives the same picture as drawing everything.
#[tear_pbt::test]
fn a_change_reports_every_pixel_it_touches(shapes: Shapes, pick: u8, to: [u8; 2]) {
    let shapes = shapes.list;
    let (mut engine, ids) = grouped(&shapes, operation(pick));
    let stroke = json!({
        "stroke": {"color": "#C02020", "width": 6},
        "appearance": {"stroke": {"align": "outside"}},
    });
    apply(&mut engine, "stroke", vec![update("group", stroke)]).unwrap();
    let old = resolve(engine.document());
    let before = ink_scene::raster(engine.document(), &old, VIEW, 1.).unwrap();
    let place = json!({"x": to[0] % 80, "y": to[1] % 80});
    apply(&mut engine, "move", vec![update(&ids[0], place)]).unwrap();
    let new = resolve(engine.document());
    let after = ink_scene::raster(engine.document(), &new, VIEW, 1.).unwrap();
    let Some(areas) = new.damage(&old) else {
        return;
    };
    let width = VIEW.width as usize;
    for (pixel, (a, b)) in before
        .chunks_exact(4)
        .zip(after.chunks_exact(4))
        .enumerate()
    {
        if a == b {
            continue;
        }
        let x = VIEW.x + (pixel % width) as f32;
        let y = VIEW.y + (pixel / width) as f32;
        prop_assert!(areas.iter().any(|area| {
            x + 1. >= area.x
                && y + 1. >= area.y
                && x <= area.x + area.width
                && y <= area.y + area.height
        }));
    }
}

fn tile(kind: Kind, id: &str, [x, y, width, height]: [f32; 4]) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: serde_json::from_value(json!({"type": "solid", "color": "#204080"})).unwrap(),
        ..Node::default()
    }
}

fn hit(scene: &Scene, x: f32, y: f32) -> Option<&str> {
    scene.hit(Point { x, y }).map(|item| item.node.id.as_str())
}

/// A click goes to a shape where the outline shows and through a hole to what is behind it. Only
/// layers with an outline can be inside, whichever way they get there.
#[tear_pbt::test(runs = 1)]
fn only_shapes_take_part_and_holes_let_clicks_through(_nothing: bool) {
    let mut document = Document::default();
    for node in [
        tile(Kind::Rectangle, "back", [0., 0., 100., 100.]),
        tile(Kind::Rectangle, "base", [0., 0., 100., 100.]),
        tile(Kind::Rectangle, "hole", [30., 30., 40., 40.]),
        tile(Kind::Text, "words", [0., 0., 20., 20.]),
        tile(Kind::Group, "loose", [0., 0., 20., 20.]),
    ] {
        document.roots.push(node.id.clone());
        document.nodes.insert(node.id.clone(), node);
    }
    let mut engine = Engine::new(document).unwrap();
    let command = Command::BooleanGroup {
        ids: vec!["base".into(), "hole".into()],
        operation: BooleanOp::Subtract,
        new_id: "group".into(),
    };
    apply(&mut engine, "group", vec![command]).unwrap();
    let scene = resolve_for_editor(engine.document());
    prop_assert_eq!(hit(&scene, 10., 50.), Some("base"));
    prop_assert_eq!(hit(&scene, 50., 50.), Some("back"));
    // While someone works in the group, its cut-away shape can be clicked too.
    let middle = Point { x: 50., y: 50. };
    let opened = scene.hit_open(middle, 0., &["group"]);
    prop_assert_eq!(opened.map(|item| item.node.id.as_str()), Some("hole"));

    let into = |id: &str, parent: &str| Command::Reparent {
        id: id.into(),
        parent: Some(parent.into()),
        index: None,
    };
    prop_assert!(apply(&mut engine, "text", vec![into("words", "group")]).is_err());
    // The group becomes a boolean one when it already holds text.
    apply(&mut engine, "loose", vec![into("words", "loose")]).unwrap();
    let union: Patch = serde_json::from_value(json!({"shape": {"boolean": "union"}})).unwrap();
    let change = Command::Update {
        id: "loose".into(),
        patch: union,
    };
    prop_assert!(apply(&mut engine, "change", vec![change]).is_err());
    let row = json!({"layout": {"direction": "row"}});
    prop_assert!(apply(&mut engine, "row", vec![update("group", row)]).is_err());

    // Without its operation, the group shows its shapes again.
    let plain = json!({"shape": {"boolean": null}});
    apply(&mut engine, "plain", vec![update("group", plain)]).unwrap();
    let scene = resolve(engine.document());
    prop_assert_eq!(hit(&scene, 50., 50.), Some("hole"));
}
