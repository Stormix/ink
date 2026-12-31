use ink_engine::Engine;
use ink_model::{
    Batch, Command, Direction, Document, Doing, Ending, Fill, IN, Interaction, Kind, Looks, Node,
    Open, Point, Recorded, Recording, Rect, STATE_FIELDS, Scalar, State, Transition, check_command,
};
use ink_review::lint::{Report, prototype as prototype_lint};
use ink_scene::deck::{Picture, Slide};
use ink_scene::play::{
    self, Input, Miss, Morph, PairedBy, Problem, Session, Stage, Step, Verdict, View,
};
use ink_scene::{Scene, resolve, resolve_posed};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tear_pbt::prelude::*;

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4]) -> Node {
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        ..Node::default()
    }
}

fn paint(color: &str) -> Option<Fill> {
    serde_json::from_value(json!({"type": "solid", "color": color})).unwrap()
}

fn solid(id: &str, area: [f32; 4], color: &str) -> Node {
    let mut node = layer(id, Kind::Rectangle, area);
    node.fill = paint(color);
    node
}

fn frame(id: &str, area: [f32; 4], children: &[&str]) -> Node {
    let mut node = layer(id, Kind::Frame, area);
    node.children = children.iter().map(|id| (*id).to_owned()).collect();
    node
}

fn instance(id: &str, of: &str, area: [f32; 4]) -> Node {
    let mut node = layer(id, Kind::Instance, area);
    node.master = Some(of.into());
    node
}

fn document(nodes: Vec<Node>, roots: &[&str]) -> Document {
    let nodes = nodes.into_iter().map(|mut node| {
        node.normalize_colors();
        (node.id.clone(), node)
    });
    Document {
        id: "board".into(),
        roots: roots.iter().map(|id| (*id).to_owned()).collect(),
        nodes: nodes.collect(),
        ..Document::default()
    }
}

fn prototype(doc: &mut Document, id: &str, settings: Value) {
    let settings = serde_json::from_value::<BTreeMap<String, Value>>(settings).unwrap();
    let node = doc.nodes.get_mut(id).unwrap();
    node.design.prototype.extend(settings);
}

fn set(doc: &mut Document, id: &str, trigger: &str, actions: Value) {
    let entry = serde_json::from_value(json!({"actions": actions})).unwrap();
    let design = &mut doc.nodes.get_mut(id).unwrap().design;
    design.interactions.insert(trigger.into(), entry);
}

fn change_in(doc: &mut Document, id: &str, state: &str, patch: Value) {
    prototype(doc, id, json!({format!("{IN}{state}"): patch}));
}

fn applied(document: Document, commands: Vec<Command>) -> Document {
    let mut engine = Engine::new(document).unwrap();
    let base_revision = engine.document().revision;
    let batch = Batch {
        author: "agent".into(),
        request_id: "edit".into(),
        base_revision,
        label: String::new(),
        commands,
    };
    engine.apply(batch).unwrap();
    engine.document().clone()
}

fn update(id: &str, patch: Value) -> Command {
    Command::Update {
        id: id.into(),
        patch: patch.as_object().unwrap().clone(),
    }
}

/// Someone who plays the way a window does it.
struct Hand<'a> {
    document: &'a Document,
    scene: &'a Scene,
    session: Session,
    view: Arc<View>,
}

impl<'a> Hand<'a> {
    fn new(document: &'a Document, scene: &'a Scene, screen: &str) -> Self {
        let session = Session::new(screen);
        let view = View::new(document, scene, session.shot()).unwrap().into();
        Self {
            document,
            scene,
            session,
            view,
        }
    }

    /// Does something until the screen settles. Gives what went wrong first.
    fn act(&mut self, event: impl FnOnce(&mut Session, &Stage) -> Step) -> Option<Problem> {
        let stage = Stage {
            document: self.document,
            scene: self.scene,
            view: &self.view,
        };
        let mut problem = event(&mut self.session, &stage).problem;
        while self.session.shot() != *self.view.shot() {
            let view = View::new(self.document, self.scene, self.session.shot());
            self.view = view.unwrap().into();
            let stage = Stage {
                document: self.document,
                scene: self.scene,
                view: &self.view,
            };
            let settled = self.session.settle(&stage).problem;
            if settled == Some(Problem::Restless) {
                return settled;
            }
            problem = problem.or(settled);
        }
        problem
    }

    fn point(&mut self, at: Option<Point>) -> Option<Problem> {
        self.act(|session, stage| session.point(stage, at))
    }

    fn press(&mut self, at: Point) -> Option<Problem> {
        let problem = self.point(Some(at));
        problem.or(self.act(|session, stage| session.press(stage, at)))
    }

    fn release(&mut self, at: Point) -> Option<Problem> {
        self.act(|session, stage| session.release(stage, at))
    }

    fn key(&mut self, key: &str) -> Option<Problem> {
        self.act(|session, stage| session.key(stage, key))
    }

    /// Every layer on the screen as it shows now.
    fn nodes(&self) -> BTreeMap<String, Node> {
        let screen = self.session.screen();
        let ids = self.document.staged(screen, &Looks::new()).unwrap().nodes;
        let ids = ids.into_keys();
        ids.map(|id| (id.clone(), self.view.node(&id).unwrap().clone()))
            .collect()
    }
}

/// A place in an area, never on its edge.
fn inside(area: Rect, [x, y]: [u8; 2]) -> Point {
    let along = |at: u8| (f32::from(at) + 1.) / 257.;
    Point {
        x: area.x + area.width * along(x),
        y: area.y + area.height * along(y),
    }
}

/// The layers of a button, which has states.
const PARTS: [&str; 4] = ["button", "label", "box", "dot"];
/// The button in a plain screen, in an instance, and in an instance inside another one.
const OWNERS: [&str; 3] = ["button", "used", "first/inner"];

fn path(owner: &str, part: &str) -> String {
    match (owner, part) {
        ("button", part) => part.into(),
        (owner, "button") => owner.into(),
        (owner, "dot") => format!("{owner}/box/dot"),
        _ => format!("{owner}/{part}"),
    }
}

/// A screen with a button, or with a component of it used twice. The keys 1 and 2 switch its values.
fn buttons(component: bool) -> Document {
    let mut button = frame("button", [20., 20., 120., 60.], &["label", "box"]);
    button.fill = paint("#223344");
    let mut label = layer("label", Kind::Text, [10., 10., 60., 20.]);
    label.text = "Save".into();
    let mut inner = frame("box", [80., 10., 30., 30.], &["dot"]);
    inner.fill = paint("#445566");
    let dot = solid("dot", [5., 5., 10., 10.], "#778899");
    let mut home = frame("home", [0., 0., 300., 300.], &["button"]);
    let mut nodes = vec![label, inner, dot];
    let mut roots = vec!["home"];
    if component {
        home.children = ["used", "first"].map(String::from).to_vec();
        (button.component, button.x) = (true, 900.);
        let mut card = frame("card", [900., 200., 150., 90.], &["inner"]);
        card.component = true;
        nodes.extend([
            card,
            instance("inner", "button", [10., 10., 120., 60.]),
            instance("used", "button", [20., 20., 120., 60.]),
            instance("first", "card", [20., 150., 150., 90.]),
        ]);
        roots.extend(["button", "card"]);
    }
    nodes.extend([button, home]);
    let mut doc = document(nodes, &roots);
    prototype(
        &mut doc,
        "home",
        json!({"values": {"one": false, "two": false}}),
    );
    for (key, value) in [("key:1", "one"), ("key:2", "two")] {
        let flip = json!([{"type": "set", "value": value, "flip": true}]);
        set(&mut doc, "home", key, flip);
    }
    doc
}

fn when(value: &str) -> Value {
    json!({"tests": [{"value": value, "is": "equal", "than": true}]})
}

/// Something a state can change without moving the layer.
fn look(pick: u8) -> Value {
    match pick % 8 {
        0 => json!({"opacity": 0.5}),
        1 => json!({"fill": {"type": "solid", "color": "#aa0000"}}),
        2 => json!({"radius": 7., "clip": true}),
        3 => json!({"text": "Saved", "font_size": 11.}),
        4 => json!({"fill": null}),
        5 => json!({"shadow": {"x": 0., "y": 2., "blur": 4., "spread": 0., "color": "#000000"}}),
        6 => json!({"stroke": {"color": "#00aa00", "width": 2.}, "opacity": 0.75}),
        _ => json!({"layout": {"direction": "row", "gap": 3., "padding": [1., 2., 3., 4.],
            "justify": "start", "align": "center"}}),
    }
}

/// Gives layers of the button their looks in a state.
fn dress(doc: &mut Document, state: &str, looks: [Option<u8>; 4]) {
    for (part, pick) in PARTS.into_iter().zip(looks) {
        if let Some(pick) = pick {
            change_in(doc, part, state, look(pick));
        }
    }
}

/// Properties in which two layers differ.
fn differences(one: &Node, other: &Node) -> BTreeSet<String> {
    let [one, other] = [one, other].map(|node| serde_json::to_value(node).unwrap());
    let fields = one.as_object().unwrap().iter();
    let changed = fields.filter(|(field, value)| other[field.as_str()] != **value);
    changed.map(|(field, _)| field.clone()).collect()
}

/// A state changes what it says about its layer and the layers inside, and nothing stays of it.
#[tear_pbt::test]
fn a_state_changes_what_it_says(place: u8, moment: u8, looks: [Option<u8>; 4], at: [u8; 2]) {
    let owner = OWNERS[usize::from(place % 3)];
    let mut doc = buttons(owner != "button");
    let by_value = moment % 3 == 0;
    let state = match moment % 3 {
        0 => when("one"),
        1 => json!({"on": "hover"}),
        _ => json!({"on": "press"}),
    };
    prototype(&mut doc, "button", json!({"states": {"Busy": state}}));
    dress(&mut doc, "Busy", looks);
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let rest = hand.nodes();
    let point = inside(hand.view.bounds(owner).unwrap(), at);
    let problem = match moment % 3 {
        0 => hand.key("1"),
        1 => hand.point(Some(point)),
        _ => hand.press(point),
    };
    prop_assert_eq!(problem, None);
    // A value is the same for every button, and the pointer is on one of them.
    let owners: Vec<&str> = match (by_value, owner) {
        (true, "used" | "first/inner") => vec!["used", "first/inner"],
        _ => vec![owner],
    };
    let shown = hand.nodes();
    for (id, node) in &rest {
        let mut parts = owners
            .iter()
            .flat_map(|owner| PARTS.map(|part| path(owner, part)));
        let patch = node.design.changes_in("Busy").unwrap_or_default();
        let posed = parts.any(|part| part == *id);
        let wanted = node.in_state("Busy").filter(|_| posed);
        prop_assert_eq!(&shown[id], wanted.as_ref().unwrap_or(node));
        let changed = differences(node, &shown[id]);
        prop_assert!(changed.iter().all(|field| patch.contains_key(field)));
    }
    let problem = match moment % 3 {
        0 => hand.key("1"),
        1 => None,
        _ => hand.release(point),
    };
    prop_assert_ne!(problem, Some(Problem::Restless));
    prop_assert_eq!(hand.point(None), None);
    prop_assert_eq!(hand.nodes(), rest);
    prop_assert!(hand.view.shot().states.is_empty());
}

/// A layer to move: one of its own, an instance, and layers in instances.
const MOVED: [&str; 7] = [
    "button",
    "label",
    "used",
    "used/label",
    "first/inner",
    "first/inner/label",
    "first/inner/box/dot",
];

/// Changes a layer wherever that is stored.
fn change(path: &str, patch: Value) -> Command {
    match path.split_once('/') {
        None => update(path, patch),
        Some((id, target)) => Command::Override {
            id: id.into(),
            target: target.into(),
            patch: patch.as_object().unwrap().clone(),
        },
    }
}

/// A button whose layers are in other places in the state Over, and at another height in Down.
/// Instances can say so themselves instead of leaving it to the component.
fn moving(to: [i8; 2], own: bool) -> Document {
    let mut doc = buttons(true);
    let states = json!({"Over": {"on": "hover"}, "Down": {"on": "press"}});
    prototype(&mut doc, "button", json!({"states": states}));
    let [x, y] = to.map(f32::from);
    for part in PARTS {
        let over = json!({"x": x, "y": y, "radius": 3.});
        change_in(&mut doc, part, "Over", over);
        change_in(&mut doc, part, "Down", json!({"y": -y}));
    }
    doc.validate().unwrap();
    if !own {
        return doc;
    }
    let says = json!({"in:Over": {"x": y, "y": x, "opacity": 0.5}});
    let says = json!({"design": {"prototype": says}});
    let owns = MOVED.into_iter().skip(2);
    applied(doc, owns.map(|path| change(path, says.clone())).collect())
}

/// How a layer is drawn at rest.
fn drawn(doc: &Document, path: &str) -> Node {
    doc.expanded().unwrap().nodes[path].clone()
}

/// What a layer says about a state after it moved.
fn shifted(node: &Node, state: &str, by: [f32; 2]) -> Value {
    let mut changes = json!(node.design.changes_in(state).unwrap());
    for (key, by) in ["x", "y"].into_iter().zip(by) {
        if let Some(was) = changes[key].as_f64() {
            changes[key] = json!(was as f32 + by);
        }
    }
    changes
}

/// Moving a layer moves it in its states, as one edit that can be undone and repeated.
#[tear_pbt::test]
fn states_move_along(which: u8, to: [i8; 2], by: [i8; 2], own: bool, only: Option<bool>) {
    let path = MOVED[usize::from(which) % MOVED.len()];
    let doc = moving(to, own);
    let before = drawn(&doc, path);
    let mut by = by.map(f32::from);
    let mut place = json!({"x": before.x + by[0], "y": before.y + by[1]});
    if let Some(across) = only {
        let (key, still) = if across { ("y", 1) } else { ("x", 0) };
        place.as_object_mut().unwrap().remove(key);
        by[still] = 0.;
    }
    let mut engine = Engine::new(doc).unwrap();
    let start = engine.document().clone();
    let batch = Batch {
        author: "agent".into(),
        request_id: "move".into(),
        base_revision: start.revision,
        label: String::new(),
        commands: vec![change(path, place)],
    };
    engine.apply(batch).unwrap();
    let moved = engine.document().clone();
    let after = drawn(&moved, path);
    prop_assert_eq!([after.x, after.y], [before.x + by[0], before.y + by[1]]);
    for state in ["Over", "Down"] {
        let changes = after.design.changes_in(state).unwrap();
        prop_assert_eq!(json!(changes), shifted(&before, state, by));
    }
    if by == [0., 0.] {
        return;
    }
    engine.undo("agent", "undo", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &start.nodes);
    engine.redo("agent", "redo", None, false).unwrap();
    prop_assert_eq!(&engine.document().nodes, &moved.nodes);
}

/// What a command says about a state itself holds. Other states still move along.
#[tear_pbt::test]
fn a_written_state_stays_as_written(
    which: u8,
    to: [i8; 2],
    by: [i8; 2],
    own: bool,
    says: Option<[i8; 2]>,
) {
    let path = MOVED[usize::from(which) % MOVED.len()];
    let doc = moving(to, own);
    let before = drawn(&doc, path);
    let by = by.map(f32::from);
    let says = says.map_or(json!({"radius": 5.}), |says| {
        let [x, y] = says.map(f32::from);
        json!({"x": x, "y": y})
    });
    let patch = json!({
        "x": before.x + by[0],
        "y": before.y + by[1],
        "design": {"prototype": {"in:Over": says}},
    });
    let after = drawn(&applied(doc, vec![change(path, patch)]), path);
    prop_assert_eq!(json!(after.design.changes_in("Over").unwrap()), says);
    let down = after.design.changes_in("Down").unwrap();
    prop_assert_eq!(json!(down), shifted(&before, "Down", by));
}

/// A copy is as far from its states as the original, which stays where it was.
#[tear_pbt::test]
fn a_copy_keeps_its_states_beside(which: u8, to: [i8; 2], offset: [i8; 2], own: bool) {
    let path = MOVED[usize::from(which % 3)];
    let doc = moving(to, own);
    let before = drawn(&doc, path);
    let by = offset.map(f32::from);
    let copy = Command::Duplicate {
        id: path.into(),
        new_id: "copy".into(),
        offset: Point { x: by[0], y: by[1] },
    };
    let after = applied(doc, vec![copy]);
    prop_assert_eq!(&drawn(&after, path), &before);
    let copy = drawn(&after, "copy");
    prop_assert_eq!([copy.x, copy.y], [before.x + by[0], before.y + by[1]]);
    for state in ["Over", "Down"] {
        let changes = copy.design.changes_in(state).unwrap();
        prop_assert_eq!(json!(changes), shifted(&before, state, by));
    }
}

/// Scaling moves states away from the point that stays, even when that leaves some where they are.
#[tear_pbt::test]
fn scaling_keeps_states_in_proportion(which: u8, to: [i8; 2], pivot: [i8; 2], on_state: bool) {
    let path = MOVED[usize::from(which % 2)];
    let doc = moving(to, false);
    let [x, y] = if on_state { to } else { pivot }.map(f32::from);
    let commands = doc.scale(&[(path.into(), Point { x, y })], 2.).unwrap();
    let after = drawn(&applied(doc, commands), path);
    let changes = after.design.changes_in("Over").unwrap();
    let [wide, tall] = to.map(f32::from);
    prop_assert_eq!(&changes["x"], &json!(x + (wide - x) * 2.));
    prop_assert_eq!(&changes["y"], &json!(y + (tall - y) * 2.));
}

/// The nearest layer outwards that has a state decides whether it shows.
#[tear_pbt::test]
fn the_nearest_layer_with_a_state_decides(nested: bool, own: bool, hover: bool, on: [bool; 2]) {
    let mut doc = buttons(nested);
    let (outer, around, owner) = if nested {
        ("card", "first", "first/inner")
    } else {
        ("home", "home", "button")
    };
    let states = if hover {
        [json!({"on": "hover"}), json!({"on": "hover"})]
    } else {
        [when("one"), when("two")]
    };
    let [outside, within] = states;
    prototype(&mut doc, outer, json!({"states": {"Busy": outside}}));
    if own {
        prototype(&mut doc, "button", json!({"states": {"Busy": within}}));
    }
    change_in(&mut doc, outer, "Busy", json!({"opacity": 0.5}));
    change_in(&mut doc, "button", "Busy", json!({"radius": 9.}));
    change_in(&mut doc, "label", "Busy", json!({"text": "Busy"}));
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let [mut outer_on, inner_on] = on;
    if hover {
        // Whoever is on the button is on what it is in as well.
        let area = hand.view.bounds(if inner_on { owner } else { around });
        let at = if inner_on { [128; 2] } else { [250; 2] };
        if inner_on || outer_on {
            let point = inside(area.unwrap(), at);
            prop_assert_eq!(hand.point(Some(point)), None);
        }
        outer_on |= inner_on;
    } else {
        for (key, on) in ["1", "2"].into_iter().zip(on) {
            if on {
                prop_assert_eq!(hand.key(key), None);
            }
        }
    }
    let node = |id: &str| hand.view.node(id).unwrap();
    let busy = if own { inner_on } else { outer_on };
    prop_assert_eq!(node(around).opacity, if outer_on { 0.5 } else { 1. });
    prop_assert_eq!(node(owner).radius, if busy { 9. } else { 0. });
    let text = |busy: bool| if busy { "Busy" } else { "Save" };
    let label = path(owner, "label");
    prop_assert_eq!(node(&label).text.as_str(), text(busy));
    if nested {
        // The other button is not in the card, and nothing else says when the state shows.
        let busy = own && inner_on && !hover;
        prop_assert_eq!(node("used/label").text.as_str(), text(busy));
    }
}

/// Press covers hover, hover covers tests, and of those the last name wins, for each property.
#[tear_pbt::test]
fn later_states_win(on: [bool; 2], held: u8, names: u8, says: [[bool; 3]; 4]) {
    let mut doc = buttons(false);
    let mut names_of = ["A", "B", "C", "D"];
    names_of.rotate_left(usize::from(names % 4));
    let whens = [
        when("one"),
        when("two"),
        json!({"on": "hover"}),
        json!({"on": "press"}),
    ];
    let states: BTreeMap<_, _> = names_of.into_iter().zip(whens).collect();
    prototype(&mut doc, "button", json!({"states": states}));
    let values = |place: usize| {
        let step = place as f32 + 1.;
        [step / 8., step, step * 2.]
    };
    for (place, (name, says)) in names_of.into_iter().zip(says).enumerate() {
        let fields = ["opacity", "radius", "font_size"];
        let patch = fields.into_iter().zip(values(place)).zip(says);
        let patch = patch.filter(|(_, says)| *says).map(|(pair, _)| pair);
        let patch: BTreeMap<_, _> = patch.collect();
        change_in(&mut doc, "label", name, json!(patch));
    }
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let mut order: Vec<usize> = [0, 1].into_iter().filter(|place| on[*place]).collect();
    order.sort_by_key(|place| names_of[*place]);
    for place in &order {
        prop_assert_eq!(hand.key(["1", "2"][*place]), None);
    }
    let point = inside(hand.view.bounds("button").unwrap(), [100, 200]);
    let held = held % 3;
    if held > 0 {
        prop_assert_eq!(hand.point(Some(point)), None);
        order.push(2);
    }
    if held > 1 {
        prop_assert_eq!(hand.press(point), None);
        order.push(3);
    }
    let mut wanted = [1., 0., 16.];
    for place in order {
        for (field, value) in values(place).into_iter().enumerate() {
            if says[place][field] {
                wanted[field] = value;
            }
        }
    }
    let label = hand.view.node("label").unwrap();
    prop_assert_eq!([label.opacity, label.radius, label.font_size], wanted);
}

/// A layer that shrinks or moves away by its own hover or press keeps it where it was at rest.
#[tear_pbt::test]
fn a_state_does_not_flicker(
    column: bool,
    held: bool,
    to: [i8; 2],
    size: [u8; 2],
    places: Vec<[u8; 2]>,
) {
    let mut doc = buttons(false);
    let mut next = solid("next", [20., 200., 120., 60.], "#334455");
    next.design.prototype = serde_json::from_value(
        json!({"states": {"Over": {"on": "hover"}}, "in:Over": {"opacity": 0.5}}),
    )
    .unwrap();
    doc.nodes.insert("next".into(), next);
    let other = layer("other", Kind::Frame, [400., 0., 300., 300.]);
    doc.nodes.insert("other".into(), other);
    doc.roots.push("other".into());
    let home = doc.nodes.get_mut("home").unwrap();
    home.children.push("next".into());
    if column {
        home.layout.direction = Direction::Column;
    }
    let on = if held { "press" } else { "hover" };
    prototype(&mut doc, "button", json!({"states": {"Busy": {"on": on}}}));
    let [x, y] = to.map(f32::from);
    let [width, height] = size.map(|side| f32::from(side) + 1.);
    let patch = json!({"x": x, "y": y, "width": width, "height": height});
    change_in(&mut doc, "button", "Busy", patch);
    set(
        &mut doc,
        "button",
        "click",
        json!([{"type": "go", "to": "other"}]),
    );
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let rest = hand.nodes();
    let area = hand.view.bounds("button").unwrap();
    let mut point = inside(area, [128; 2]);
    let problem = if held {
        hand.press(point)
    } else {
        hand.point(Some(point))
    };
    prop_assert_eq!(problem, None);
    let wanted = rest["button"].in_state("Busy").unwrap();
    for place in places.into_iter().take(8) {
        point = inside(area, place);
        prop_assert_eq!(hand.point(Some(point)), None);
        prop_assert_eq!(hand.view.node("button").unwrap(), &wanted);
        prop_assert_eq!(hand.view.node("next").unwrap(), &rest["next"]);
    }
    if held {
        prop_assert_eq!(hand.release(point), None);
        prop_assert_eq!(hand.session.screen(), "other");
    } else {
        prop_assert_eq!(hand.point(None), None);
        prop_assert_eq!(hand.nodes(), rest);
    }
}

/// A card with two layers in the same place. Its hover hides the first and shows the second, which
/// both react to the pointer themselves.
fn swapping() -> Document {
    let area = [20., 20., 100., 60.];
    let mut second = solid("second", area, "#aa3344");
    second.visible = false;
    let mut card = frame("card", [40., 40., 200., 160.], &["first", "second"]);
    card.fill = paint("#eeeeee");
    let nodes = vec![
        frame("home", [0., 0., 400., 400.], &["card"]),
        card,
        solid("first", area, "#3344aa"),
        second,
    ];
    let mut doc = document(nodes, &["home"]);
    let on_hover = |name: &str| json!({"states": {name: {"on": "hover"}}});
    prototype(&mut doc, "card", on_hover("Open"));
    change_in(&mut doc, "first", "Open", json!({"visible": false}));
    change_in(&mut doc, "second", "Open", json!({"visible": true}));
    for id in ["first", "second"] {
        prototype(&mut doc, id, on_hover("Lit"));
        change_in(&mut doc, id, "Lit", json!({"opacity": 0.5}));
    }
    doc
}

/// What a hovered card shows in place of another layer reacts at once, however that one changed
/// itself, and keeps doing so.
#[tear_pbt::test]
fn a_layer_shown_by_a_hover_reacts_at_once(places: Vec<[u8; 2]>, size: [u8; 2], enters: bool) {
    let mut doc = swapping();
    let [width, height] = size.map(|side| f32::from(side) + 1.);
    let lit = json!({"opacity": 0.5, "width": width, "height": height});
    change_in(&mut doc, "first", "Lit", lit);
    prototype(&mut doc, "home", json!({"values": {"came": 0, "went": 0}}));
    if enters {
        let count = |name: &str| json!([{"type": "set", "value": name, "add": 1}]);
        set(&mut doc, "second", "enter", count("came"));
        set(&mut doc, "first", "leave", count("went"));
    }
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let area = hand.view.bounds("first").unwrap();
    let rest = hand.nodes();
    for place in std::iter::once([128; 2]).chain(places.into_iter().take(8)) {
        prop_assert_eq!(hand.point(Some(inside(area, place))), None);
        prop_assert!(!hand.view.node("first").unwrap().visible);
        let second = hand.view.node("second").unwrap();
        prop_assert!(second.visible && second.opacity == 0.5);
        let shown = |layer: &str, name: &str| (layer.to_owned(), name.to_owned());
        let wanted = BTreeSet::from([shown("card", "Open"), shown("second", "Lit")]);
        prop_assert_eq!(hand.session.shot().states, wanted);
    }
    let values = hand.session.values(&doc, &hand.view);
    let once = Scalar::Number(f64::from(u8::from(enters)));
    for name in ["came", "went"] {
        prop_assert_eq!(&values["home"][name], &once);
    }
    prop_assert_eq!(hand.point(None), None);
    prop_assert_eq!(hand.nodes(), rest);
}

/// The card around a button stays hovered on the menu that the button opened, whose rows react.
#[tear_pbt::test]
fn a_card_stays_hovered_on_its_menu(way: Vec<[u8; 2]>, beside: bool, nested: bool) {
    let mut card = frame("card", [20., 20., 120., 100.], &["more"]);
    card.fill = paint("#eeeeee");
    let mut menu = frame("menu", [600., 0., 100., 80.], &["row"]);
    menu.fill = paint("#ffffff");
    let mut more = frame("more", [10., 60., 60., 30.], &["icon"]);
    more.fill = paint("#112233");
    let nodes = vec![
        frame("home", [0., 0., 400., 400.], &["card"]),
        card,
        more,
        solid("icon", [5., 5., 50., 20.], "#ddeeff"),
        menu,
        solid("row", [10., 10., 80., 30.], "#445566"),
    ];
    let mut doc = document(nodes, &["home", "menu"]);
    for (id, name) in [("card", "Over"), ("row", "Lit")] {
        prototype(&mut doc, id, json!({"states": {name: {"on": "hover"}}}));
        change_in(&mut doc, id, name, json!({"opacity": 0.5}));
    }
    let place = if beside {
        json!({"beside": {"side": "bottom", "align": "start", "gap": 6}})
    } else {
        json!("bottom_right")
    };
    let opener = if nested { "icon" } else { "more" };
    let open = json!([{"type": "open", "to": "menu", "place": place}]);
    set(&mut doc, opener, "hover", open);
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let rest = hand.nodes();
    let button = hand.view.bounds(opener).unwrap();
    prop_assert_eq!(hand.point(Some(inside(button, [128; 2]))), None);
    let menu = hand.view.bounds("menu").unwrap();
    let row = hand.view.bounds("row").unwrap();
    for place in way.into_iter().take(8) {
        prop_assert_eq!(hand.point(Some(inside(menu, place))), None);
        prop_assert_eq!(hand.view.node("card").unwrap().opacity, 0.5);
        prop_assert!(hand.view.node("menu").is_some());
    }
    prop_assert_eq!(hand.point(Some(inside(row, [128; 2]))), None);
    for id in ["card", "row"] {
        prop_assert_eq!(hand.view.node(id).unwrap().opacity, 0.5);
    }
    prop_assert_eq!(hand.point(None), None);
    prop_assert!(hand.view.node("menu").is_none());
    prop_assert_eq!(hand.nodes(), rest);
}

fn is_near(one: Rect, other: Rect) -> bool {
    let sides = |area: Rect| [area.x, area.y, area.width, area.height];
    let pairs = sides(one).into_iter().zip(sides(other));
    pairs.into_iter().all(|(a, b)| (a - b).abs() < 0.01)
}

fn is_same(one: &Picture, other: &Picture) -> bool {
    (one.width, one.height) == (other.width, other.height) && one.rgba == other.rgba
}

/// Drawing a state on the canvas gives the picture that playing it shows.
#[tear_pbt::test]
fn a_posed_layout_is_what_plays(place: u8, looks: [Option<u8>; 4], size: [u8; 2], column: bool) {
    let owner = OWNERS[usize::from(place % 3)];
    let mut doc = buttons(owner != "button");
    if column {
        let layout = &mut doc.nodes.get_mut("button").unwrap().layout;
        layout.direction = Direction::Column;
    }
    prototype(
        &mut doc,
        "button",
        json!({"states": {"Over": {"on": "hover"}}}),
    );
    dress(&mut doc, "Over", looks);
    let [width, height] = size.map(|side| f32::from(side) + 1.);
    let mut patch = look(looks[2].unwrap_or(0));
    patch["width"] = json!(width);
    patch["height"] = json!(height);
    change_in(&mut doc, "box", "Over", patch);
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let point = inside(hand.view.bounds(owner).unwrap(), [128; 2]);
    prop_assert_eq!(hand.point(Some(point)), None);
    let mut expanded = doc.expanded().unwrap();
    expanded.pose(owner, "Over");
    let posed = resolve_posed(&doc, owner, "Over");
    prop_assert_eq!(&posed.expanded().unwrap().nodes, &expanded.nodes);
    for (id, node) in hand.nodes() {
        let item = posed.get(&id).unwrap();
        prop_assert_eq!(&*item.node, &node);
        prop_assert!(is_near(item.bounds, hand.view.bounds(&id).unwrap()));
    }
    let slide = Slide::new(&posed, "home").unwrap();
    let drawn = slide.picture(&doc, 1.).unwrap();
    prop_assert!(is_same(&drawn, &hand.view.picture(&doc, 1.).unwrap()));
}

/// Writes a design on the button the way an agent does, saves the file and opens it.
fn written(design: Value) -> Result<Node, String> {
    let doc = buttons(false);
    let command = update("button", json!({"design": design}));
    check_command(&doc, &command)?;
    let after = applied(doc, vec![command]);
    let text = serde_json::to_string(&after).unwrap();
    let mut read: Document = serde_json::from_str(&text).unwrap();
    prop_assert_eq!(&read, &after);
    Ok(read.nodes.remove("button").unwrap())
}

fn motion(kind: u8, from: u8, easing: u8, ms: u16) -> Transition {
    let kinds = ["instant", "dissolve", "push", "slide", "morph", "ink"];
    let sides = ["left", "right", "top", "bottom"];
    let easings = ["linear", "ease_in", "ease_out", "ease_in_out"];
    serde_json::from_value(json!({
        "kind": kinds[usize::from(kind) % kinds.len()],
        "from": sides[usize::from(from) % sides.len()],
        "easing": easings[usize::from(easing) % easings.len()],
        "ms": ms % 10_001,
    }))
    .unwrap()
}

/// Every state that an author can write passes and is the same after saving.
#[tear_pbt::test]
fn states_read_back(moments: Vec<(u8, u8, bool)>, moves: Option<(u8, u8, u8, u16)>) {
    // The screen stays, so nothing can push or slide.
    let stays = |kind: u8| [0, 1, 4][usize::from(kind % 3)];
    let transition = moves.map(|(kind, from, easing, ms)| motion(stays(kind), from, easing, ms));
    let mut states: BTreeMap<String, State> = BTreeMap::new();
    for (at, (moment, count, any)) in moments.into_iter().take(6).enumerate() {
        let mut state = match moment % 3 {
            0 => json!({"on": "hover"}),
            1 => json!({"on": "press"}),
            _ => {
                let test = json!({"value": "one", "is": "at_least", "than": count, "length": any});
                json!({"tests": vec![test; usize::from(count % 20) + 1], "any": any})
            }
        };
        if let Some(transition) = &transition {
            state["transition"] = json!(transition);
        }
        states.insert(
            format!("State {at}"),
            serde_json::from_value(state).unwrap(),
        );
    }
    let read = written(json!({"prototype": {"states": states}})).unwrap();
    prop_assert_eq!(read.design.states(), states);
}

/// A state can change each of its fields, and none of the others.
#[tear_pbt::test]
fn a_state_changes_only_its_fields(picks: Vec<(u8, u8)>, name: u8) {
    let all = serde_json::to_value(Node::default()).unwrap();
    let name = format!("State {name}");
    let mut patch = BTreeMap::new();
    for (field, pick) in picks {
        let field = STATE_FIELDS[usize::from(field) % STATE_FIELDS.len()];
        prop_assert!(all.get(field).is_some(), "A layer has no {field}");
        patch.insert(field, all[field].clone());
        let more = look(pick);
        let more = more.as_object().unwrap();
        patch.extend(more.get(field).map(|value| (field, value.clone())));
    }
    let read = written(json!({"prototype": {format!("{IN}{name}"): patch}})).unwrap();
    let stored = read.design.changes_in(&name).unwrap();
    prop_assert_eq!(json!(stored), json!(patch));
    prop_assert!(read.in_state(&name).is_some());
    for (field, value) in all.as_object().unwrap() {
        if !STATE_FIELDS.contains(&field.as_str()) {
            let mut patch = json!(patch);
            patch[field.as_str()] = value.clone();
            let design = json!({"prototype": {format!("{IN}{name}"): patch}});
            prop_assert!(written(design).is_err(), "{field} passes");
        }
    }
}

fn recorded(doing: Doing, to: Option<&str>) -> Recorded {
    Recorded {
        doing,
        to: to.map(str::to_owned),
        text: None,
        key: None,
        ms: None,
        by: None,
    }
}

fn filled(to: &str, text: &str) -> Recorded {
    Recorded {
        text: Some(text.into()),
        ..recorded(Doing::Fill, Some(to))
    }
}

fn typed(key: &str) -> Recorded {
    Recorded {
        key: Some(key.into()),
        ..recorded(Doing::Key, None)
    }
}

fn waited(ms: f32) -> Recorded {
    Recorded {
        ms: Some(ms),
        ..recorded(Doing::Wait, None)
    }
}

/// Every recording passes and is the same after saving, whatever was typed.
#[tear_pbt::test]
fn recordings_read_back(first: u8, more: Vec<u8>, text: String, number: i32, flag: bool) {
    let step = |pick: u8| match pick % 10 {
        0 => recorded(Doing::Click, Some("first/inner")),
        1 => recorded(Doing::Hover, Some("button")),
        2 => recorded(Doing::Press, Some("label")),
        3 => recorded(Doing::Leave, None),
        4 => recorded(Doing::Release, None),
        5 => recorded(Doing::Back, None),
        6 => filled("label", &text),
        7 => typed("Enter"),
        8 => recorded(Doing::Outside, None),
        _ => waited(f32::from(pick)),
    };
    let values = [
        ("text", Scalar::Text(text.clone())),
        ("number", Scalar::Number(f64::from(number))),
        ("flag", Scalar::Flag(flag)),
    ];
    let test = Recording {
        steps: std::iter::once(first)
            .chain(more)
            .take(500)
            .map(step)
            .collect(),
        ends: Ending {
            to: "home".into(),
            values: values.map(|(name, value)| (name.into(), value)).into(),
        },
    };
    let tests: BTreeMap<_, _> = [("Sign in".to_owned(), test)].into();
    let read = written(json!({"prototype": {"tests": tests}})).unwrap();
    prop_assert_eq!(read.design.recordings(), tests);
}

/// A pair and a transition that moves layers read back on everything that can have one.
#[tear_pbt::test]
fn moving_layers_reads_back(word: u8, from: u8, easing: u8, ms: u16) {
    let transition = motion(4, from, easing, ms);
    let pair = format!("Word {word}");
    for action in [
        json!({"type": "go", "to": "home", "transition": transition}),
        json!({"type": "change", "to": "button", "transition": transition}),
    ] {
        let click = json!({"actions": [action]});
        let design = json!({"interactions": {"click": click}, "prototype": {"pair": pair}});
        let read = written(design).unwrap().design;
        prop_assert_eq!(read.pair().as_ref(), Some(&pair));
        let entry = read.interactions["click"].known();
        let wanted: Interaction = serde_json::from_value(click).unwrap();
        prop_assert_eq!(entry, Some(&wanted));
        let known = wanted.actions[0].known().unwrap().transition();
        prop_assert_eq!(known.and_then(Open::known), Some(&transition));
    }
    // Without a transition a change is written as it always was.
    let change = serde_json::to_value(Interaction::change("button")).unwrap();
    prop_assert_eq!(
        change,
        json!({"actions": [{"type": "change", "to": "button"}]})
    );
}

#[tear_pbt::test]
fn ink_only_changes_screens(from: u8, easing: u8, ms: u16) {
    let transition = motion(5, from, easing, ms);
    let action = |kind: &str| {
        let action = json!({"type": kind, "to": "home", "transition": transition});
        written(json!({"interactions": {"click": {"actions": [action]}}}))
    };
    let read = action("go").unwrap();
    let click = read.design.interactions["click"].known().unwrap();
    let actual = click.actions[0].known().unwrap().transition();
    prop_assert_eq!(actual.and_then(Open::known), Some(&transition));
    for kind in ["change", "open", "toggle"] {
        prop_assert!(action(kind).is_err());
    }
    let state = json!({"on": "hover", "transition": transition});
    let design = json!({"prototype": {"states": {"S": state}}});
    prop_assert!(written(design).is_err());
}

/// What an author gets wrong is refused, and what a newer Ink wrote in its place is kept.
#[tear_pbt::test]
fn mistakes_are_refused_and_newer_data_is_kept(word: u8, number: i32, which: u8) {
    let odd = format!("later-{word}");
    let value = json!({"type": odd, "amount": number});
    let test = json!({"value": "one", "is": "filled"});
    let ends = json!({"to": "home"});
    let steps = |step: Value| json!({"tests": {"T": {"steps": [step], "ends": ends}}});
    let state = |state: Value| json!({"states": {"S": state}});
    let changes = |patch: Value| json!({"in:S": patch});
    let settings = [
        state(json!({"on": "hover", odd.as_str(): value})),
        state(json!({"on": odd})),
        state(json!({"on": "hover", "tests": [test]})),
        state(json!({})),
        state(json!({"any": true})),
        state(json!({"on": "hover", "transition": {"kind": odd}})),
        state(json!({"on": "hover", "transition": {"kind": "morph", odd.as_str(): value}})),
        state(json!({"tests": [{"value": "one", "is": "equal"}]})),
        json!({"states": {"": {"on": "hover"}}}),
        changes(json!({"children": []})),
        changes(json!({"name": "New"})),
        changes(json!({"design": {}})),
        changes(json!({odd.as_str(): value})),
        changes(json!({"opacity": odd})),
        changes(json!(odd)),
        steps(json!({"do": "click"})),
        steps(json!({"do": "hover"})),
        steps(json!({"do": "press"})),
        steps(json!({"do": "fill", "to": "button"})),
        steps(json!({"do": "key"})),
        steps(json!({"do": "wait"})),
        steps(json!({"do": odd})),
        steps(json!({"do": "leave", odd.as_str(): value})),
        json!({"tests": {"T": {"steps": [], "ends": ends}}}),
        json!({"tests": {"T": {"ends": ends}}}),
        json!({"tests": {"T": {"steps": [{"do": "leave"}]}}}),
        json!({"tests": {"T": {"steps": vec![json!({"do": "leave"}); 501], "ends": ends}}}),
        json!({"tests": {"T": {"steps": [{"do": "leave"}], "ends": ends, odd.as_str(): value}}}),
        json!({"pair": value}),
        json!({"pair": ""}),
        json!({odd.as_str(): value}),
    ];
    let one = usize::from(which) % settings.len();
    for (at, settings) in settings.into_iter().enumerate() {
        let design = json!({"prototype": settings});
        prop_assert!(written(design.clone()).is_err(), "{design} passes");
        if at == one {
            keeps(&design);
        }
    }
}

/// A file with this in the design of a button opens, plays, and can be edited and saved.
fn keeps(design: &Value) {
    let mut doc = buttons(false);
    doc.nodes.get_mut("button").unwrap().design = serde_json::from_value(design.clone()).unwrap();
    doc.validate().unwrap();
    let text = serde_json::to_string(&doc).unwrap();
    let read: Document = serde_json::from_str(&text).unwrap();
    prop_assert_eq!(&read, &doc);
    let carried = update("button", json!({"design": design, "name": "New"}));
    prop_assert_eq!(check_command(&read, &carried), Ok(()));
    let after = applied(read, vec![carried]);
    let stored = serde_json::to_value(&after.nodes["button"].design).unwrap();
    prop_assert_eq!(&stored["prototype"], &design["prototype"]);
    let scene = resolve(&after);
    let steps = [Input::MoveTo([50., 50.]), Input::Leave];
    prop_assert!(play::run(&after, &scene, "home", &steps).is_ok());
    play::replay_all(&after, &scene);
}

/// A form that scrolls, with a component that counts, and a screen after it.
fn form() -> Document {
    let children = ["add", "next", "email", "agree"];
    let mut plus = frame("plus", [900., 0., 60., 40.], &["sign"]);
    plus.component = true;
    plus.fill = paint("#112233");
    let mut email = layer("email", Kind::Text, [20., 80., 200., 24.]);
    email.text = "Your address".into();
    let nodes = vec![
        frame("home", [0., 0., 300., 300.], &children),
        plus,
        solid("sign", [20., 10., 20., 20.], "#ffffff"),
        instance("add", "plus", [20., 20., 60., 40.]),
        solid("next", [100., 20., 60., 40.], "#445566"),
        email,
        solid("agree", [20., 800., 60., 40.], "#778899"),
        frame("sent", [400., 0., 300., 300.], &["again"]),
        solid("again", [20., 20., 60., 40.], "#aabbcc"),
        frame("other", [800., 400., 300., 300.], &[]),
    ];
    let mut doc = document(nodes, &["home", "sent", "other", "plus"]);
    let count = json!([{"type": "set", "value": "count", "add": 1}]);
    set(&mut doc, "plus", "click", count.clone());
    set(&mut doc, "home", "key:Enter", count);
    set(
        &mut doc,
        "agree",
        "click",
        json!([{"type": "set", "value": "agree", "flip": true}]),
    );
    set(
        &mut doc,
        "next",
        "click",
        json!([{"type": "go", "to": "sent"}]),
    );
    set(
        &mut doc,
        "again",
        "click",
        json!([{"type": "go", "to": "home"}]),
    );
    let states = json!({"states": {"Over": {"on": "hover"}}, "in:Over": {"radius": 9.}});
    prototype(&mut doc, "plus", states);
    prototype(&mut doc, "email", json!({"input": {"value": "email"}}));
    let values = json!({"count": 0, "agree": false, "email": ""});
    prototype(
        &mut doc,
        "home",
        json!({"scroll": "vertical", "values": values}),
    );
    doc.validate().unwrap();
    doc
}

/// Steps that all work on the form, and how it ends after them.
fn walk(picks: Vec<(u8, u8)>) -> Recording {
    let mut steps = vec![waited(1.)];
    let (mut sent, mut count, mut agree, mut email) = (false, 0, false, String::new());
    for (pick, more) in picks.into_iter().take(16) {
        if sent {
            sent = false;
            steps.push(if pick % 2 == 0 {
                recorded(Doing::Click, Some("again"))
            } else {
                recorded(Doing::Back, None)
            });
            continue;
        }
        // The sign lies in the button and does the same.
        let add = Some(["add", "add/sign"][usize::from(more % 2)]);
        match pick % 9 {
            0 => {
                count += 1;
                steps.push(recorded(Doing::Click, add));
            }
            1 => {
                agree = !agree;
                steps.push(recorded(Doing::Click, Some("agree")));
            }
            2 => {
                email = format!("{more}@example.com");
                steps.push(filled("email", &email));
            }
            3 => {
                count += 1;
                steps.push(typed("Enter"));
            }
            4 => steps.push(waited(f32::from(more))),
            5 => steps.push(recorded(Doing::Hover, add)),
            6 => {
                count += 1;
                steps.push(recorded(Doing::Press, add));
                steps.push(recorded(Doing::Release, None));
            }
            7 => steps.push(recorded(Doing::Leave, None)),
            _ => {
                sent = true;
                steps.push(recorded(Doing::Click, Some("next")));
            }
        }
    }
    let values = [
        ("count", Scalar::Number(f64::from(count))),
        ("agree", Scalar::Flag(agree)),
        ("email", Scalar::Text(email)),
    ];
    Recording {
        steps,
        ends: Ending {
            to: if sent { "sent" } else { "home" }.into(),
            values: values.map(|(name, value)| (name.into(), value)).into(),
        },
    }
}

fn verdict(problem: Option<(usize, Problem)>, miss: Option<Miss>) -> Verdict {
    Verdict {
        start: "home".into(),
        name: "Test".into(),
        passed: problem.is_none() && miss.is_none(),
        step: problem.as_ref().map(|(step, _)| *step),
        problem: problem.map(|(_, problem)| problem),
        miss,
    }
}

fn replayed(doc: &Document, recording: &Recording) -> Verdict {
    play::replay(doc, &resolve(doc), "home", "Test", recording)
}

fn review(doc: &Document, starts: &[String]) -> Report {
    let mut report = Report::default();
    prototype_lint::check(doc, starts, &mut report);
    report
}

/// What someone recorded works again, without them saying where to scroll.
#[tear_pbt::test]
fn a_recording_passes(picks: Vec<(u8, u8)>, fewer: Vec<(u8, u8)>) {
    let mut doc = form();
    let recording = walk(picks);
    prop_assert_eq!(replayed(&doc, &recording), verdict(None, None));
    let tests = json!({"tests": {"Test": recording, "Another": walk(fewer)}});
    prototype(&mut doc, "home", tests);
    let all = play::replay_all(&doc, &resolve(&doc));
    let names: Vec<&str> = all.iter().map(|verdict| verdict.name.as_str()).collect();
    prop_assert_eq!(names, ["Another", "Test"]);
    prop_assert!(all.iter().all(|verdict| verdict.passed), "{all:?}");
}

/// A test reaches the layers of a list that scrolls on a screen that scrolls, wherever the steps
/// before left both. One of them can stay at the top of the list.
#[tear_pbt::test]
fn lists_on_a_screen_that_scrolls_are_reached(places: [u16; 5], pin: u8, picks: Vec<bool>) {
    let [top, height, row, tail, rest] = places;
    let far = |at: u16| f32::from(at % 2000);
    let height = 130. + far(height) / 2.;
    let row = 50. + far(row);
    let nodes = vec![
        frame("home", [0., 0., 300., 300.], &["list", "rest"]),
        frame(
            "list",
            [0., far(top), 300., height],
            &["row", "tail", "bar"],
        ),
        solid("row", [20., row, 60., 40.], "#112233"),
        solid("tail", [20., row + 40. + far(tail), 60., 40.], "#445566"),
        solid("bar", [0., 0., 300., 40.], "#778899"),
        solid(
            "rest",
            [0., far(top) + height + far(rest), 300., 40.],
            "#aabbcc",
        ),
    ];
    let mut doc = document(nodes, &["home"]);
    let values = json!({"scroll": "vertical", "values": {"row": 0, "bar": 0}});
    prototype(&mut doc, "home", values);
    prototype(&mut doc, "list", json!({"scroll": "vertical"}));
    for id in ["row", "bar"] {
        let count = json!([{"type": "set", "value": id, "add": 1}]);
        set(&mut doc, id, "click", count);
    }
    match pin % 3 {
        0 => {}
        1 => prototype(&mut doc, "bar", json!({"pin": "sticky"})),
        _ => prototype(&mut doc, "bar", json!({"pin": "fixed"})),
    }
    doc.validate().unwrap();
    let picks: Vec<bool> = std::iter::once(true).chain(picks).take(8).collect();
    let rows = picks.iter().filter(|row| **row).count();
    let ends = [("row", rows), ("bar", picks.len() - rows)];
    let ends = ends.map(|(name, count)| (name.to_owned(), Scalar::Number(count as f64)));
    let click = |row: &bool| recorded(Doing::Click, Some(if *row { "row" } else { "bar" }));
    let recording = Recording {
        steps: picks.iter().map(click).collect(),
        ends: Ending {
            to: "home".into(),
            values: ends.into(),
        },
    };
    prop_assert_eq!(replayed(&doc, &recording), verdict(None, None));
}

/// Steps outside close what a click beside everything closes, one frame each from the top down.
/// Frames that never close that way stay, and one that darkens the rest keeps what is below.
#[tear_pbt::test]
fn a_step_outside_closes_what_a_click_there_does(frames: Vec<(bool, bool)>) {
    let frames: Vec<_> = frames.into_iter().take(5).collect();
    let ids: Vec<String> = (0..frames.len()).map(|at| format!("top-{at}")).collect();
    let mut nodes = vec![
        frame("home", [0., 0., 300., 300.], &["button"]),
        solid("button", [10., 10., 40., 20.], "#112233"),
    ];
    let mut opens = vec![json!({"type": "set", "value": "opened", "be": true})];
    for (at, (id, (stays, dim))) in ids.iter().zip(&frames).enumerate() {
        let mut top = frame(id, [400. + 100. * at as f32, 0., 60., 60.], &[]);
        top.fill = paint("#445566");
        nodes.push(top);
        let dismiss = if *stays { "never" } else { "outside" };
        opens.push(json!({"type": "open", "to": id, "dim": dim, "dismiss": dismiss}));
    }
    let roots = std::iter::once("home").chain(ids.iter().map(String::as_str));
    let mut doc = document(nodes, &roots.collect::<Vec<_>>());
    prototype(&mut doc, "home", json!({"values": {"opened": false}}));
    set(&mut doc, "button", "click", json!(opens));
    doc.validate().unwrap();
    let scene = resolve(&doc);

    let mut left = ids.clone();
    let mut closing = 0;
    for (id, (stays, dim)) in ids.iter().zip(&frames).rev() {
        if !stays {
            left.retain(|other| other != id);
            closing += 1;
        } else if *dim {
            break;
        }
    }
    let open = Input::Click("button".into());
    let mut steps = vec![open.clone()];
    steps.extend(vec![Input::Outside; closing]);
    let run = play::run(&doc, &scene, "home", &steps).unwrap();
    prop_assert!(run.done, "{run:?}");
    prop_assert_eq!(&run.open, &left);
    if closing > 0 {
        let click = [open, Input::ClickAt([290., 290.])];
        let clicked = play::run(&doc, &scene, "home", &click).unwrap();
        prop_assert!(clicked.done, "{clicked:?}");
        prop_assert_eq!(&clicked.open, &left);
    }

    let mut recording = Recording {
        steps: vec![recorded(Doing::Click, Some("button"))],
        ends: Ending {
            to: "home".into(),
            values: [("opened".to_owned(), Scalar::Flag(true))].into(),
        },
    };
    let outside = recorded(Doing::Outside, None);
    recording.steps.extend(vec![outside.clone(); closing]);
    prop_assert_eq!(replayed(&doc, &recording), verdict(None, None));
    recording.steps.push(outside);
    let failed = replayed(&doc, &recording);
    let problem = Some((closing + 1, Problem::NothingOpen));
    prop_assert_eq!(&failed, &verdict(problem, None));
    prototype(&mut doc, "home", json!({"tests": {"Test": recording}}));
    let step = closing + 2;
    prop_assert_eq!(
        play::words(&failed, &doc),
        format!("Test failed at step {step}: nothing is open that a click outside closes")
    );
}

/// After an edit a test fails at the step that broke, or passes when nothing did.
#[tear_pbt::test]
fn a_broken_test_says_where(edit: u8, before: u8, y: u16) {
    let mut doc = form();
    let before = usize::from(before % 4);
    let mut steps = vec![recorded(Doing::Click, Some("add")); before];
    steps.push(recorded(Doing::Click, Some("next")));
    let count = Scalar::Number(before as f64);
    let recording = Recording {
        steps,
        ends: Ending {
            to: "sent".into(),
            values: [("count".to_owned(), count.clone())].into(),
        },
    };
    let next = doc.nodes.get_mut("next").unwrap();
    let mut problem = None;
    let mut miss = None;
    match edit % 9 {
        // Beside everything else, on the screen or further down.
        0 => (next.x, next.y) = (230., f32::from(y % 900)),
        1 => next.visible = false,
        2 => {
            let area = [90., 10., 80., 60.];
            doc.nodes
                .insert("toast".into(), solid("toast", area, "#ff0000"));
            let home = doc.nodes.get_mut("home").unwrap();
            home.children.push("toast".into());
        }
        3 => {
            for node in doc.nodes.values_mut() {
                node.name = format!("Layer {y}");
            }
        }
        4 | 5 => {
            let id = if edit % 9 == 4 { "next" } else { "sent" };
            let gone = Command::Delete { id: id.into() };
            doc = applied(doc, vec![gone]);
        }
        6 => set(
            &mut doc,
            "next",
            "click",
            json!([{"type": "go", "to": "other"}]),
        ),
        7 => {
            let twice = json!([{"type": "set", "value": "count", "add": 2}]);
            set(&mut doc, "plus", "click", twice);
        }
        _ => {}
    }
    match edit % 9 {
        1 => problem = Some(Problem::Hidden),
        2 => {
            let by = "toast".to_owned();
            let name = by.clone();
            problem = Some(Problem::Covered { by, name });
        }
        4 => problem = Some(Problem::Elsewhere),
        5 => problem = Some(Problem::MissingScreen { to: "sent".into() }),
        6 => {
            miss = Some(Miss::Screen {
                wanted: "sent".into(),
                got: "other".into(),
            });
        }
        7 if before > 0 => {
            miss = Some(Miss::Value {
                value: "count".into(),
                wanted: count,
                got: Some(Scalar::Number(2. * before as f64)),
            });
        }
        _ => {}
    }
    let problem = problem.map(|problem| (before, problem));
    let expected = verdict(problem, miss);
    prop_assert_eq!(&replayed(&doc, &recording), &expected);
    prototype(&mut doc, "home", json!({"tests": {"Test": recording}}));
    let report = review(&doc, &[]);
    let skipped = |name| {
        report
            .coverage
            .iter()
            .find(|c| c.check == name)
            .unwrap()
            .skipped
            .is_some()
    };
    prop_assert!(skipped("prototype.reachability"));
    prop_assert!(!skipped("prototype.tests"));
    prop_assert_eq!(report.findings.len(), usize::from(!expected.passed));
    if let Some(failed) = report.findings.first() {
        prop_assert_eq!(failed.rule.as_str(), "prototype.test_failed");
        prop_assert_eq!(failed.id.as_str(), "home");
        prop_assert_eq!(failed.interaction.as_str(), "Test");
        prop_assert_eq!(&failed.message, &play::words(&expected, &doc));
    }
}

/// A copy of a frame has no tests. A copy of the page has its own, which only need that page.
#[tear_pbt::test]
fn copies_keep_the_right_tests(picks: Vec<(u8, u8)>, page: bool) {
    let mut doc = form();
    prototype(&mut doc, "home", json!({"tests": {"Test": walk(picks)}}));
    let before = doc.nodes["home"].design.recordings();
    let commands = if page {
        vec![Command::DuplicatePage {
            id: "page-1".into(),
            new_id: "page-2".into(),
            name: "Copy".into(),
        }]
    } else {
        vec![Command::Duplicate {
            id: "home".into(),
            new_id: "home-copy".into(),
            offset: Point { x: 0., y: 900. },
        }]
    };
    let after = applied(doc, commands);
    prop_assert_eq!(&after.nodes["home"].design.recordings(), &before);
    let verdicts = play::replay_all(&after, &resolve(&after));
    prop_assert!(
        verdicts.iter().all(|verdict| verdict.passed),
        "{verdicts:?}"
    );
    prop_assert_eq!(verdicts.len(), if page { 2 } else { 1 });
    if !page {
        let copy = &after.nodes["home-copy"].design;
        prop_assert!(!copy.prototype.contains_key("tests"));
        prop_assert!(copy.prototype.contains_key("values"));
        return;
    }
    let first = Command::DeletePage {
        id: "page-1".into(),
    };
    let mut engine = Engine::new(after).unwrap();
    let batch = Batch {
        author: "agent".into(),
        request_id: "delete".into(),
        base_revision: engine.document().revision,
        label: String::new(),
        commands: vec![first],
    };
    engine.apply_on("page-2", batch).unwrap();
    let alone = engine.document().clone();
    let verdicts = play::replay_all(&alone, &resolve(&alone));
    prop_assert_eq!(verdicts.len(), 1);
    prop_assert!(verdicts[0].passed, "{verdicts:?}");
}

/// A screen of layers with few names and words, so that many of them could belong together.
fn scatter(doc: &mut Document, screen: &str, picks: Vec<[u8; 5]>) {
    let mut root = layer(screen, Kind::Frame, [0., 0., 200., 200.]);
    root.x = doc.roots.len() as f32 * 300.;
    for (at, [kind, x, y, name, word]) in picks.into_iter().take(6).enumerate() {
        let id = format!("{screen}-{at}");
        let place = |at: u8| f32::from(at) * 0.6;
        let area = [
            place(x),
            place(y),
            20. + f32::from(name) / 4.,
            10. + place(word),
        ];
        let color = format!("#{x:02x}{y:02x}{word:02x}");
        let mut node = match kind % 5 {
            0 => solid(&id, area, &color),
            1 => {
                let mut text = layer(&id, Kind::Text, area);
                text.text = format!("Word {}", x % 2);
                text
            }
            2 => instance(&id, "chip", [area[0], area[1], 40., 20.]),
            _ => {
                let child = format!("{id}-in");
                let mut inner = solid(&child, [5., 5., 20., 15.], &color);
                inner.name = "Inner".into();
                doc.nodes.insert(child.clone(), inner);
                frame(&id, area, &[&child])
            }
        };
        node.name = format!("Layer {}", name % 3);
        node.opacity = 1. - f32::from(word % 4) / 5.;
        if kind >= 200 {
            node.rotation = f32::from(x);
        }
        if word % 3 > 0 {
            let pair = json!(format!("Pair {}", word % 3));
            node.design.prototype.insert("pair".into(), pair);
        }
        node.normalize_colors();
        root.children.push(id.clone());
        doc.nodes.insert(id, node);
    }
    doc.nodes.insert(screen.into(), root);
    doc.roots.push(screen.into());
}

/// Two screens of scattered layers, and a component they can both use.
fn scattered(picks: [Vec<[u8; 5]>; 2]) -> Document {
    let mut chip = frame("chip", [900., 500., 40., 20.], &["mark"]);
    chip.component = true;
    let mark = solid("mark", [5., 5., 10., 10.], "#00ff00");
    let mut doc = document(vec![chip, mark], &["chip"]);
    for (screen, picks) in ["here", "there"].into_iter().zip(picks) {
        scatter(&mut doc, screen, picks);
    }
    doc.validate().unwrap();
    doc
}

/// Every layer belongs to at most one other, and those with none are said to go or come.
#[tear_pbt::test]
fn layers_pair_once(here: Vec<[u8; 5]>, there: Vec<[u8; 5]>) {
    let doc = scattered([here, there]);
    let scene = resolve(&doc);
    let [from, to] = ["here", "there"].map(|screen| Hand::new(&doc, &scene, screen).view);
    let morph = Morph::new(&doc, &from, &to);
    let ends = |pick: fn(&play::Pair) -> &String| morph.pairs.iter().map(pick).collect::<Vec<_>>();
    for (screen, view, paired, single) in [
        ("here", &from, ends(|pair| &pair.from), &morph.goes),
        ("there", &to, ends(|pair| &pair.to), &morph.comes),
    ] {
        let once: BTreeSet<_> = paired.iter().copied().collect();
        prop_assert_eq!(once.len(), paired.len());
        let alone: BTreeSet<_> = single.iter().collect();
        prop_assert_eq!(alone.len(), single.len());
        prop_assert!(once.iter().chain(&alone).all(|id| view.node(id).is_some()));
        for child in &doc.nodes[screen].children {
            prop_assert_ne!(once.contains(child), alone.contains(child));
        }
    }
    let node = |view: &View, id: &str| view.node(id).unwrap().clone();
    for pair in &morph.pairs {
        if (pair.from.as_str(), pair.to.as_str()) == ("here", "there") {
            // The two screens always belong together.
            continue;
        }
        let (from, to) = (node(&from, &pair.from), node(&to, &pair.to));
        match pair.by {
            PairedBy::Choice => {
                prop_assert!(from.design.pair().is_some());
                prop_assert_eq!(from.design.pair(), to.design.pair());
            }
            PairedBy::Same => prop_assert_eq!(&pair.from, &pair.to),
            PairedBy::Name => {
                prop_assert_eq!((&from.name, from.kind), (&to.name, to.kind));
            }
            PairedBy::Component => {}
            PairedBy::Content => {
                if from.kind == Kind::Text {
                    prop_assert_eq!(&from.text, &to.text);
                    prop_assert!(!from.text.trim().is_empty());
                } else if let Some(Fill::Image { asset, .. }) = &from.fill {
                    let Some(Fill::Image { asset: target, .. }) = &to.fill else {
                        panic!("expected matching images")
                    };
                    prop_assert_eq!(asset, target);
                } else {
                    prop_assert_eq!(from.kind, to.kind);
                    prop_assert_eq!(from.fill, to.fill);
                    prop_assert_eq!([from.width, from.height], [to.width, to.height]);
                }
            }
        }
    }
}

/// A move starts at the first picture and ends at the second, to the pixel.
#[tear_pbt::test]
fn a_move_begins_and_ends_exactly(here: Vec<[u8; 5]>, there: Vec<[u8; 5]>, along: u8, large: bool) {
    let doc = scattered([here, there]);
    let scene = resolve(&doc);
    let [from, to] = ["here", "there"].map(|screen| Hand::new(&doc, &scene, screen).view);
    let morph = Morph::new(&doc, &from, &to);
    let scale = if large { 1.5 } else { 1. };
    let draw = |at: f32| morph.frame(&doc, &from, &to, at, scale).unwrap();
    prop_assert!(is_same(&draw(0.), &from.picture(&doc, scale).unwrap()));
    prop_assert!(is_same(&draw(1.), &to.picture(&doc, scale).unwrap()));
    let (first, middle) = (draw(0.), draw(f32::from(along) / 255.));
    prop_assert_eq!((first.width, first.height), (middle.width, middle.height));
}

/// A state moves the layers it changes, so each of them is itself in both views.
#[tear_pbt::test]
fn a_state_pairs_layers_with_themselves(place: u8, looks: [Option<u8>; 4], swapped: bool) {
    let owner = OWNERS[usize::from(place % 3)];
    let mut doc = buttons(owner != "button");
    prototype(&mut doc, "button", json!({"states": {"Busy": when("one")}}));
    dress(&mut doc, "Busy", looks);
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene, "home");
    let mut from = hand.view.clone();
    prop_assert_eq!(hand.key("1"), None);
    let mut to = hand.view.clone();
    if swapped {
        std::mem::swap(&mut from, &mut to);
    }
    let morph = Morph::new(&doc, &from, &to);
    prop_assert!(morph.goes.is_empty() && morph.comes.is_empty());
    prop_assert!(morph.pairs.iter().all(|pair| pair.from == pair.to));
    let draw = |at: f32| morph.frame(&doc, &from, &to, at, 1.).unwrap();
    prop_assert!(is_same(&draw(0.), &from.picture(&doc, 1.).unwrap()));
    prop_assert!(is_same(&draw(1.), &to.picture(&doc, 1.).unwrap()));
}

/// Halfway a layer is in the middle of its two places, and nothing is left where it was.
#[tear_pbt::test]
fn halfway_is_in_the_middle(one: [u8; 4], two: [u8; 4], chosen: bool) {
    // Even numbers have a middle on a whole pixel.
    let area = |[x, y, width, height]: [u8; 4]| {
        let even = |at: u8, most: u8| 2. * f32::from(at % most);
        let side = |at: u8| even(at, 40) + 2.;
        [even(x, 60), even(y, 60), side(width), side(height)]
    };
    let areas = [area(one), area(two)];
    let mut doc = document(vec![], &[]);
    for (screen, area) in ["here", "there"].into_iter().zip(areas) {
        let id = format!("{screen}-box");
        let mut root = frame(screen, [0., 0., 200., 200.], &[&id]);
        root.x = doc.roots.len() as f32 * 300.;
        let mut layer = solid(&id, area, "#204060");
        if chosen {
            layer.design.prototype.insert("pair".into(), json!("Box"));
        } else {
            layer.name = "Box".into();
        }
        doc.nodes.insert(id, layer);
        doc.nodes.insert(screen.into(), root);
        doc.roots.push(screen.into());
    }
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let [from, to] = ["here", "there"].map(|screen| Hand::new(&doc, &scene, screen).view);
    let morph = Morph::new(&doc, &from, &to);
    let picture = morph.frame(&doc, &from, &to, 0.5, 1.).unwrap();
    let middle: [f32; 4] = std::array::from_fn(|at| (areas[0][at] + areas[1][at]) / 2.);
    let [left, top, width, height] = middle.map(|at| at as usize);
    let (across, down) = (left..left + width, top..top + height);
    for (at, pixel) in picture.rgba.chunks_exact(4).enumerate() {
        let (x, y) = (at % 200, at / 200);
        let wanted = if across.contains(&x) && down.contains(&y) {
            [0x20, 0x40, 0x60, 255]
        } else {
            [255; 4]
        };
        // Drawing a layer over itself rounds.
        let near = pixel.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 2);
        prop_assert!(near, "{pixel:?} at {x}, {y} with the layer in {middle:?}");
    }
}

/// Layers that someone paired belong together, whatever their names say.
#[tear_pbt::test]
fn a_chosen_pair_wins_over_names(reversed: bool, nested: bool) {
    let mut doc = document(vec![], &[]);
    for (screen, names, chosen) in [
        ("here", ["Title", "Hero"], 0),
        ("there", ["Title", "Hero"], 1),
    ] {
        let mut children = vec![];
        for (at, name) in names.into_iter().enumerate() {
            let id = format!("{screen}-{name}");
            let mut layer = solid(&id, [at as f32 * 50., 10., 40., 40.], "#204060");
            layer.name = name.into();
            if at == chosen {
                layer.design.prototype.insert("pair".into(), json!("Same"));
            }
            children.push(id.clone());
            doc.nodes.insert(id, layer);
        }
        if reversed {
            children.reverse();
        }
        let mut root = layer(screen, Kind::Frame, [0., 0., 200., 200.]);
        root.x = doc.roots.len() as f32 * 300.;
        root.children = children;
        // The chosen layer can be deeper on the second screen.
        if nested && screen == "there" {
            let mut wrap = layer("wrap", Kind::Frame, [0., 60., 200., 60.]);
            wrap.children = vec!["there-Hero".into()];
            root.children.retain(|id| id != "there-Hero");
            root.children.push("wrap".into());
            doc.nodes.insert("wrap".into(), wrap);
        }
        doc.nodes.insert(screen.into(), root);
        doc.roots.push(screen.into());
    }
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let [from, to] = ["here", "there"].map(|screen| Hand::new(&doc, &scene, screen).view);
    let morph = Morph::new(&doc, &from, &to);
    let of = |id: &str| {
        let mut pairs = morph.pairs.iter();
        pairs.find(|pair| pair.from == id || pair.to == id)
    };
    let chosen = of("here-Title").unwrap();
    prop_assert_eq!(
        (chosen.to.as_str(), chosen.by),
        ("there-Hero", PairedBy::Choice)
    );
    prop_assert!(of("here-Hero").is_none() && of("there-Title").is_none());
    prop_assert!(morph.goes.contains(&"here-Hero".to_owned()));
    prop_assert!(morph.comes.contains(&"there-Title".to_owned()));
}

/// Between screens of two sizes a picture has room for both. The screen fills its part of it, and
/// the rest is clear.
#[tear_pbt::test]
fn a_move_between_sizes_has_room_for_both(here: [u8; 2], there: [u8; 2], along: u8, large: bool) {
    let sizes = [here, there].map(|size| size.map(|side| 40. + f32::from(side)));
    let mut doc = document(vec![], &[]);
    for (screen, [width, height]) in ["here", "there"].into_iter().zip(sizes) {
        let mut root = frame(screen, [0., 0., width, height], &[]);
        root.x = doc.roots.len() as f32 * 400.;
        root.fill = paint("#204060");
        doc.nodes.insert(screen.into(), root);
        doc.roots.push(screen.into());
    }
    let scene = resolve(&doc);
    let [from, to] = ["here", "there"].map(|screen| Hand::new(&doc, &scene, screen).view);
    let morph = Morph::new(&doc, &from, &to);
    let scale = if large { 2. } else { 1. };
    let draw = |at: f32| morph.frame(&doc, &from, &to, at, scale).unwrap();
    prop_assert!(is_same(&draw(0.), &from.picture(&doc, scale).unwrap()));
    prop_assert!(is_same(&draw(1.), &to.picture(&doc, scale).unwrap()));

    let along = (f32::from(along) + 1.) / 257.;
    let picture = draw(along);
    let [first, last] = sizes;
    let most = [0, 1].map(|axis| (first[axis].max(last[axis]) * scale) as u32);
    prop_assert_eq!([picture.width, picture.height], most);
    let edge = [0, 1].map(|axis| (first[axis] + (last[axis] - first[axis]) * along) * scale);
    for (at, pixel) in picture.rgba.chunks_exact(4).enumerate() {
        let at = at as u32;
        let place = [at % picture.width, at / picture.width].map(|at| at as f32);
        let is_in = (0..2).all(|axis| place[axis] + 1. <= edge[axis] - 0.01);
        let is_out = (0..2).any(|axis| place[axis] >= edge[axis] + 0.01);
        if is_in {
            let wanted = [0x20, 0x40, 0x60, 255];
            let near = pixel.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 2);
            prop_assert!(near, "{pixel:?} at {place:?} in a screen of {edge:?}");
        } else if is_out {
            prop_assert_eq!(pixel, [0; 4], "at {place:?} past a screen of {edge:?}");
        }
    }
}

/// A layer with the word for nothing has no other one, whatever they have in common.
#[tear_pbt::test]
fn a_layer_can_pair_with_nothing(is_instance: bool, marked: u8) {
    let mut chip = frame("chip", [900., 500., 40., 20.], &[]);
    chip.component = true;
    let mut doc = document(vec![chip], &["chip"]);
    // On the first screen, on the second or on both.
    let marked = [marked % 3 != 1, marked % 3 != 0];
    for (screen, is_marked) in ["here", "there"].into_iter().zip(marked) {
        let id = format!("{screen}-layer");
        let area = [10., 10., 40., 20.];
        let mut layer = if is_instance {
            instance(&id, "chip", area)
        } else {
            solid(&id, area, "#204060")
        };
        layer.name = "Layer".into();
        if is_marked {
            let word = json!(ink_model::NO_PAIR);
            layer.design.prototype.insert("pair".into(), word);
        }
        let mut root = frame(screen, [0., 0., 200., 200.], &[&id]);
        root.x = doc.roots.len() as f32 * 300.;
        doc.nodes.insert(id, layer);
        doc.nodes.insert(screen.into(), root);
        doc.roots.push(screen.into());
    }
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let views = ["here", "there"].map(|screen| Hand::new(&doc, &scene, screen).view);
    let [from, to] = &views;
    let morph = Morph::new(&doc, from, to);
    prop_assert!(morph.pairs.iter().all(|pair| pair.from == "here"));
    prop_assert_eq!(&morph.goes, &["here-layer".to_owned()]);
    prop_assert_eq!(&morph.comes, &["there-layer".to_owned()]);
    // Not even with itself.
    for ((screen, view), is_marked) in ["here", "there"].into_iter().zip(&views).zip(marked) {
        let id = format!("{screen}-layer");
        let morph = Morph::new(&doc, view, view);
        let is_paired = morph.pairs.iter().any(|pair| pair.from == id);
        prop_assert_eq!(is_paired, !is_marked);
    }
}

/// The data in a clickable file, read the way a browser finds it.
fn embedded(html: &str) -> Value {
    let (_, data) = html.split_once("id=\"ink-data\">").unwrap();
    let (data, _) = data.split_once("</script").unwrap();
    serde_json::from_str(data).unwrap()
}

/// Screens with links between them, each with a word of its own.
fn linked(links: &[(usize, usize, u8)], count: usize) -> Document {
    let mut doc = document(vec![], &[]);
    for at in 0..count {
        let id = format!("screen-{at}");
        let word = format!("{id}-word");
        let mut root = frame(&id, [at as f32 * 400., 0., 300., 300.], &[&word]);
        root.fill = paint("#ffffff");
        let mut text = layer(&word, Kind::Text, [10., 10., 250., 30.]);
        text.text = format!("Marker{at}x");
        text.fill = paint("#000000");
        doc.nodes.insert(word, text);
        doc.nodes.insert(id.clone(), root);
        doc.roots.push(id);
    }
    for (at, (from, to, way)) in links.iter().enumerate() {
        let (id, to) = (format!("link-{at}"), format!("screen-{to}"));
        let area = [10., 50. + 20. * at as f32, 60., 15.];
        let go = json!({"type": "go", "to": to});
        let test = json!([{"value": "none", "is": "filled"}]);
        let action = match way % 6 {
            0 => go.clone(),
            1 => json!({"type": "open", "to": to}),
            2 => json!({"type": "toggle", "to": to}),
            3 => json!({"type": "when", "tests": test, "then": [go]}),
            4 => json!({"type": "when", "tests": test, "then": [{"type": "back"}],
                "otherwise": [go]}),
            // Only the variant that a click shows has the link.
            _ => json!({"type": "change", "to": format!("on-{at}")}),
        };
        let mut button = solid(&id, area, "#336699");
        if way % 6 == 5 {
            for (state, action) in [("off", &action), ("on", &go)] {
                let id = format!("{state}-{at}");
                let mut variant = frame(&id, [0., 900., 60., 15.], &[]);
                variant.component = true;
                variant.fill = paint("#336699");
                doc.nodes.insert(id.clone(), variant);
                doc.roots.push(id.clone());
                set(&mut doc, &id, "click", json!([action]));
            }
            button = instance(&id, &format!("off-{at}"), area);
        }
        let root = doc.nodes.get_mut(&format!("screen-{from}")).unwrap();
        root.children.push(id.clone());
        doc.nodes.insert(id.clone(), button);
        if way % 6 != 5 {
            set(&mut doc, &id, "click", json!([action]));
        }
    }
    doc.validate().unwrap();
    doc
}

/// The two branches and the variant link cross pages. The independent flow and unused
/// artwork have no link in either direction to a chosen start.
#[tear_pbt::test]
fn review_follows_the_chosen_flow(hide: bool, choose: bool) {
    let mut doc = linked(&[(1, 0, 0), (2, 0, 0), (3, 0, 0), (4, 5, 0), (1, 6, 5)], 8);
    doc.pages.push(ink_model::Page {
        id: "more".into(),
        name: "More".into(),
    });
    doc.nodes.get_mut("screen-1").unwrap().page_id = "more".into();
    prototype(&mut doc, "screen-0", json!({"start": {"name": "First"}}));
    prototype(&mut doc, "screen-3", json!({"start": {"name": "Second"}}));
    set(
        &mut doc,
        "screen-0-word",
        "click",
        json!([{
            "type": "when", "tests": [{"value": "ok", "is": "filled"}],
            "then": [{"type": "go", "to": "screen-1"}],
            "otherwise": [{"type": "go", "to": "screen-2"}]
        }]),
    );
    doc.nodes.get_mut("screen-0-word").unwrap().visible = !hide;
    doc.validate().unwrap();
    let starts = if choose {
        vec!["screen-0".into()]
    } else {
        vec![]
    };
    let report = review(&doc, &starts);
    let mut wanted = vec![];
    if hide {
        wanted.extend(["screen-1", "screen-2", "screen-6"]);
    }
    if choose {
        wanted.push("screen-3");
    }
    wanted.sort_unstable();
    let actual: Vec<_> = report
        .findings
        .iter()
        .map(|finding| finding.id.as_str())
        .collect();
    prop_assert_eq!(actual, wanted);
    prop_assert!(
        report
            .findings
            .iter()
            .all(|finding| finding.rule == "prototype.unreachable")
    );
}

/// A link on a nested instance child belongs to the placed copy, including its override.
#[tear_pbt::test]
fn review_uses_the_placed_link(override_link: bool, hidden: bool) {
    let mut doc = linked(&[(1, 0, 0), (2, 0, 0)], 3);
    let mut card = frame("card", [0., 500., 200., 100.], &["action"]);
    card.component = true;
    let action = solid("action", [0., 0., 100., 40.], "#336699");
    doc.roots.push(card.id.clone());
    doc.nodes.insert(card.id.clone(), card);
    doc.nodes.insert(action.id.clone(), action);
    set(
        &mut doc,
        "action",
        "click",
        json!([{"type": "go", "to": "screen-1"}]),
    );
    let mut copy = instance("copy", "card", [0., 60., 200., 100.]);
    if override_link {
        let patch = json!({"design": {"interactions": {"click": {
            "actions": [{"type": "go", "to": "screen-2"}]
        }}}});
        copy.overrides
            .insert("action".into(), patch.as_object().unwrap().clone());
    }
    doc.nodes
        .get_mut("screen-0")
        .unwrap()
        .children
        .push(copy.id.clone());
    doc.nodes.insert(copy.id.clone(), copy);
    let to = if override_link {
        "screen-2"
    } else {
        "screen-1"
    };
    doc.nodes.get_mut(to).unwrap().visible = !hidden;
    doc.validate().unwrap();
    let report = review(&doc, &["screen-0".into()]);
    let found: Vec<_> = report
        .findings
        .iter()
        .map(|finding| finding.id.as_str())
        .collect();
    let wanted = if hidden {
        vec!["screen-1", "screen-2"]
    } else if override_link {
        vec!["screen-1"]
    } else {
        vec!["screen-2"]
    };
    prop_assert_eq!(found, wanted);
}

/// A persistent dialog needs a working exit even if no recording ever opens it.
#[tear_pbt::test]
fn review_checks_each_way_an_overlay_opens(exit: u8, dim: bool) {
    let mut doc = linked(&[(0, 1, 0)], 3);
    let exit = exit % 10;
    let action = if exit == 1 { "toggle" } else { "open" };
    let dismiss = if exit == 0 { "outside" } else { "never" };
    let trigger = if exit == 2 { "hover" } else { "click" };
    set(
        &mut doc,
        "screen-1-word",
        trigger,
        json!([{
            "type": action, "to": "screen-2", "dismiss": dismiss, "dim": dim
        }]),
    );
    let button = "screen-2-word";
    let way = match exit {
        3 => json!({"type": "back"}),
        4 => json!({"type": "go", "to": "screen-0"}),
        5 => json!({"type": "toggle", "to": "screen-2"}),
        6 => json!({"type": "go", "to": "gone"}),
        7 => json!({"type": "when", "tests": [{"value": "ok", "is": "filled"}],
            "then": [], "otherwise": [{"type": "close"}]}),
        8 => json!({"type": "close"}),
        _ => json!({"type": "set", "value": "a", "flip": true}),
    };
    set(&mut doc, button, "click", json!([way]));
    doc.nodes.get_mut(button).unwrap().visible = exit != 8;
    doc.validate().unwrap();
    let starts = ["screen-0".into()];
    let report = review(&doc, &starts);
    let trapped = matches!(exit, 6 | 8 | 9) || exit == 1 && dim;
    prop_assert_eq!(report.findings.len(), usize::from(trapped));
    if let Some(finding) = report.findings.first() {
        prop_assert_eq!(finding.rule.as_str(), "prototype.no_exit");
        prop_assert_eq!(finding.id.as_str(), "screen-2");
        prop_assert_eq!(finding.interaction.as_str(), "screen-1-word:click");
    }
    if exit == 3 {
        let direct = review(&doc, &["screen-1".into()]);
        prop_assert!(
            direct
                .findings
                .iter()
                .any(|finding| finding.rule == "prototype.no_exit")
        );
    }
    set(&mut doc, "screen-2", "click", json!([{"type": "close"}]));
    prop_assert!(review(&doc, &starts).findings.is_empty());
}

/// A safe way to open a dialog doesn't make a second, persistent opening safe.
#[tear_pbt::test]
fn review_keeps_the_failing_opener_and_recording_separate(outside: bool) {
    let mut doc = linked(&[(0, 1, 0), (0, 2, 1)], 3);
    prototype(
        &mut doc,
        "screen-0",
        json!({
            "start": {"name": "Checkout"},
            "tests": {
                "Checkout": {"steps": [{"do": "click", "to": "link-0"}], "ends": {"to": "screen-1"}},
                "Stay": {"steps": [{"do": "wait", "ms": 1}], "ends": {"to": "screen-0"}}
            }
        }),
    );
    let before = review(&doc, &[]);
    prop_assert!(before.findings.is_empty());
    let dismiss = if outside { "outside" } else { "never" };
    set(
        &mut doc,
        "link-0",
        "click",
        json!([{
            "type": "open", "to": "screen-2", "dismiss": dismiss
        }]),
    );
    let after = review(&doc, &[]);
    let ids = |rule: &str| {
        after
            .findings
            .iter()
            .filter(|f| f.rule == rule)
            .map(|f| (f.id.as_str(), f.interaction.as_str()))
            .collect::<Vec<_>>()
    };
    prop_assert_eq!(ids("prototype.unreachable"), [("screen-1", "")]);
    prop_assert_eq!(ids("prototype.test_failed"), [("screen-0", "Checkout")]);
    let trapped = if outside {
        vec![]
    } else {
        vec![("screen-2", "link-0:click")]
    };
    prop_assert_eq!(ids("prototype.no_exit"), trapped);
}

/// A clickable file holds each screen that someone can get to once, and no other.
#[tear_pbt::test]
fn a_file_holds_what_can_be_reached(links: Vec<(u8, u8, u8)>, count: u8, start: u8) {
    let count = usize::from(count % 6) + 1;
    let place = |at: u8| usize::from(at) % count;
    let links = links.into_iter().take(10);
    let links: Vec<_> = links
        .map(|(from, to, way)| (place(from), place(to), way))
        .collect();
    let doc = linked(&links, count);
    let scene = resolve(&doc);
    let start = place(start);
    let mut reached = BTreeSet::from([start]);
    for _ in 0..count {
        let next = links.iter().filter(|(from, ..)| reached.contains(from));
        let next: Vec<_> = next.map(|(_, to, _)| *to).collect();
        reached.extend(next);
    }
    let id = format!("screen-{start}");
    let file = ink_scene::clickable(&doc, &scene, &id).unwrap();
    let data = embedded(&file.html);
    prop_assert_eq!(&data["start"], &json!(id));
    let screens = data["screens"].as_array().unwrap().iter();
    let mut screens: Vec<&str> = screens
        .map(|screen| screen["id"].as_str().unwrap())
        .collect();
    screens.sort_unstable();
    let wanted: Vec<String> = reached.iter().map(|at| format!("screen-{at}")).collect();
    prop_assert_eq!(screens, wanted);
    let (_, body) = file.html.split_once("<body").unwrap();
    let (body, _) = body.split_once("id=\"ink-data\"").unwrap();
    for at in 0..count {
        let found = body.matches(&format!("Marker{at}x")).count();
        prop_assert_eq!(found, usize::from(reached.contains(&at)));
    }
    let again = ink_scene::clickable(&doc, &scene, &id).unwrap();
    prop_assert!(again.html == file.html && again.warnings == file.warnings);
}

/// Nothing that someone writes in a design becomes part of the page itself.
#[tear_pbt::test]
fn words_stay_words_in_a_file(picks: Vec<u8>, more: String) {
    let pieces = [
        "</script>",
        "</ScRiPt ",
        "<!--",
        "-->",
        "<script>",
        "</title></style>",
        "<img src=x onerror=alert(1)>",
        "\" onclick=\"alert(1)",
        "' onclick='alert(1)",
        "&lt;",
        "\\",
        "\u{2028}",
        "]]>",
        "{}",
    ];
    let picks = picks.into_iter().take(6);
    let nasty: String = picks
        .map(|pick| pieces[usize::from(pick) % pieces.len()])
        .collect();
    let nasty = format!("{nasty}{}", more.replace(char::is_control, ""));
    let written = |word: &str| {
        let mut doc = linked(&[(0, 1, 0), (1, 0, 0)], 2);
        for node in doc.nodes.values_mut() {
            node.name = word.into();
        }
        doc.nodes.get_mut("screen-0-word").unwrap().text = word.into();
        let shows = json!({"shows": {"value": "note"}});
        prototype(&mut doc, "screen-1-word", shows);
        let values = json!({"values": {"note": word}});
        prototype(&mut doc, "screen-0", values);
        doc.validate().unwrap();
        ink_scene::clickable(&doc, &resolve(&doc), "screen-0")
            .unwrap()
            .html
    };
    let (html, plain) = (written(&nasty), written("Plain"));
    let count = |html: &str, tag: &str| html.to_lowercase().matches(tag).count();
    for tag in [
        "<script", "</script", "<!--", "<img", "</title", "</style", "<body",
    ] {
        prop_assert_eq!(count(&html, tag), count(&plain, tag), "{tag}");
    }
    // Between tags quotes are only words.
    let (body, _) = html.split_once("id=\"ink-data\"").unwrap();
    let in_tag = |at: usize| body[..at].rfind('<') > body[..at].rfind('>');
    let mut quotes = body.match_indices("\" onclick=\"");
    prop_assert!(!quotes.any(|(at, _)| in_tag(at)));
    let data = embedded(&html);
    prop_assert_eq!(&data["values"]["screen-0"]["note"], &json!(nasty));
    for screen in data["screens"].as_array().unwrap() {
        prop_assert_eq!(&screen["name"], &json!(nasty));
    }
}
