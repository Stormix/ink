//! Layers that follow the pointer, scrolling and values in a prototype, and those someone drags.

use ink_model::{
    Command, Document, Doing, Ending, Fill, Kind, Node, Point, Recorded, Recording, Scalar, Spring,
    check_command,
};
use ink_scene::play::{self, Input, Problem, Session, Stage, Step, View};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use tear_pbt::prelude::*;

/// Where the card is drawn on its screen.
const CARD: [f32; 4] = [150., 150., 80., 60.];

fn layer(id: &str, kind: Kind, [x, y, width, height]: [f32; 4]) -> Node {
    let fill = json!({"type": "solid", "color": "#336699"});
    Node {
        id: id.into(),
        name: id.into(),
        kind,
        x,
        y,
        width,
        height,
        fill: serde_json::from_value::<Option<Fill>>(fill).unwrap(),
        ..Node::default()
    }
}

/// A screen of 400 by 400 with a card and a handle on it, and what the card does.
fn screen(values: Value, settings: Value) -> Document {
    let mut home = layer("home", Kind::Frame, [0., 0., 400., 400.]);
    home.children = vec!["card".into()];
    home.design.prototype = serde_json::from_value(json!({ "values": values })).unwrap();
    let mut card = layer("card", Kind::Frame, CARD);
    card.children = vec!["dot".into()];
    card.design.prototype = serde_json::from_value(settings).unwrap();
    let dot = layer("dot", Kind::Rectangle, [10., 10., 12., 12.]);
    let nodes = [home, card, dot].map(|mut node| {
        node.normalize_colors();
        (node.id.clone(), node)
    });
    Document {
        id: "board".into(),
        roots: vec!["home".into()],
        nodes: nodes.into(),
        ..Document::default()
    }
}

/// Someone who plays the way a window does it, one frame after the other.
struct Hand<'a> {
    document: &'a Document,
    scene: &'a Scene,
    session: Session,
    view: Arc<View>,
}

impl<'a> Hand<'a> {
    fn new(document: &'a Document, scene: &'a Scene) -> Self {
        let session = Session::new("home");
        let view = View::new(document, scene, session.shot()).unwrap().into();
        let mut hand = Self {
            document,
            scene,
            session,
            view,
        };
        hand.act(|session, stage| session.settle(stage));
        hand
    }

    fn act(&mut self, event: impl FnOnce(&mut Session, &Stage) -> Step) -> Step {
        let stage = Stage {
            document: self.document,
            scene: self.scene,
            view: &self.view,
        };
        let step = event(&mut self.session, &stage);
        self.catch_up();
        step
    }

    fn catch_up(&mut self) {
        while self.session.shot() != *self.view.shot() {
            let view = View::new(self.document, self.scene, self.session.shot());
            self.view = view.unwrap().into();
            let stage = Stage {
                document: self.document,
                scene: self.scene,
                view: &self.view,
            };
            let settled = self.session.settle(&stage);
            prop_assert!(settled.problem != Some(Problem::Restless));
        }
    }

    fn point(&mut self, x: f32, y: f32) {
        self.act(|session, stage| session.point(stage, Some(Point { x, y })));
    }

    fn frame(&mut self, ms: f32) {
        self.session.advance(ms);
        self.catch_up();
    }

    /// Lets every spring arrive. Gives how many frames that took.
    fn rest(&mut self) -> usize {
        let mut frames = 0;
        while self.session.is_moving() {
            self.frame(16.);
            frames += 1;
            prop_assert!(frames < 700, "a spring never arrives");
        }
        frames
    }

    /// The left and top of a layer.
    fn at(&self, id: &str) -> [f32; 2] {
        let bounds = self.view.bounds(id).unwrap();
        [bounds.x, bounds.y]
    }

    fn value(&self, name: &str) -> Scalar {
        self.view.value(self.document, "home", name).unwrap().1
    }
}

fn near(one: [f32; 2], other: [f32; 2]) -> bool {
    (one[0] - other[0]).abs() < 0.05 && (one[1] - other[1]).abs() < 0.05
}

fn spring(stiffness: u8, damping: u8) -> Value {
    json!({"stiffness": 80 + u32::from(stiffness) * 3, "damping": 8 + damping % 60})
}

/// A layer goes where its reaction says and comes back to exactly how it is drawn, along with what
/// is in it. Without a spring it is there at once, and with one only time moves it.
#[tear_pbt::test]
fn reactions_come_and_go(trigger: u8, x: i8, y: i8, feel: [u8; 2], springs: bool) {
    let trigger = ["hover", "press", "tap"][usize::from(trigger) % 3];
    let mut lift = json!({"by": trigger, "moves": {"x": x / 5, "y": [0, y / 5], "opacity": 0.5}});
    if springs {
        lift["spring"] = spring(feel[0], feel[1]);
    }
    let doc = screen(json!({}), json!({"reactions": {"lift": lift}}));
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene);
    let drawn = hand.at("card");
    let middle = Point { x: 190., y: 180. };
    let click = |hand: &mut Hand| {
        hand.act(|session, stage| session.press(stage, middle));
        hand.act(|session, stage| session.release(stage, middle));
    };
    hand.point(middle.x, middle.y);
    match trigger {
        "press" => drop(hand.act(|session, stage| session.press(stage, middle))),
        "tap" => click(&mut hand),
        _ => {}
    }
    if springs {
        prop_assert_eq!(hand.at("card"), drawn);
        prop_assert!(hand.rest() > 0);
    }
    let there = [drawn[0] + f32::from(x / 5), drawn[1] + f32::from(y / 5)];
    prop_assert!(near(hand.at("card"), there), "{:?}", hand.at("card"));
    prop_assert!(near(hand.at("dot"), [there[0] + 10., there[1] + 10.]));
    prop_assert_eq!(hand.view.node("card").unwrap().opacity, 0.5);
    match trigger {
        "press" => drop(hand.act(|session, stage| session.release(stage, middle))),
        "tap" => click(&mut hand),
        _ => {}
    }
    if trigger == "hover" {
        hand.act(|session, stage| session.point(stage, None));
    }
    hand.rest();
    prop_assert_eq!(hand.at("card"), drawn);
    prop_assert_eq!(hand.view.node("card").unwrap().opacity, 1.);
}

/// A layer that lifts away from the pointer stays lifted while the pointer is where it was.
#[tear_pbt::test]
fn a_lift_does_not_flicker(up: u8, feel: [u8; 2]) {
    let up = f32::from(up % 60) + 1.;
    let lift = json!({"by": "hover", "moves": {"y": -up}, "spring": spring(feel[0], feel[1])});
    let doc = screen(json!({}), json!({"reactions": {"lift": lift}}));
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene);
    // The lower edge, which the card leaves.
    hand.point(200., 209.5);
    hand.rest();
    prop_assert!(near(hand.at("card"), [CARD[0], CARD[1] - up]));
    hand.point(201., 209.5);
    hand.rest();
    prop_assert!(near(hand.at("card"), [CARD[0], CARD[1] - up]));
}

/// Where a value or scrolling has a layer depends on nothing that happened before.
#[tear_pbt::test]
fn followers_know_only_where_they_are(steps: Vec<i8>, last: i8) {
    let follow = |by: Value| json!({"reactions": {"go": {"by": by, "moves": {"x": [-20, 60]}}}});
    let part = |at: f32| -20. + 80. * (at / 50.).clamp(0., 1.);
    let doc = screen(
        json!({"level": 0}),
        follow(json!({"value": {"value": "level", "to": 50}})),
    );
    let mut doc = doc;
    let input = json!({"value": "level"});
    let home = doc.nodes.get_mut("home").unwrap();
    home.design.prototype.insert("input".into(), input);
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene);
    for level in steps.iter().take(6).chain([&last]) {
        hand.act(|session, stage| session.fill(stage, "home", &level.to_string()));
    }
    let level = f32::from(last);
    prop_assert!(near(hand.at("card"), [CARD[0] + part(level), CARD[1]]));

    let mut doc = screen(json!({}), follow(json!({"scroll": {"to": 50}})));
    let home = doc.nodes.get_mut("home").unwrap();
    home.children.push("far".into());
    home.design
        .prototype
        .insert("scroll".into(), json!("vertical"));
    let far = layer("far", Kind::Rectangle, [0., 900., 50., 50.]);
    doc.nodes.insert("far".into(), far);
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene);
    let mut offset: f32 = 0.;
    for by in steps.iter().take(6).chain([&last]) {
        let by = f32::from(*by);
        offset = (offset + by).clamp(0., 550.);
        let point = Point { x: 390., y: 200. };
        hand.act(|session, stage| session.scroll(stage, point, [0., by]));
        let there = [CARD[0] + part(offset), CARD[1] - offset];
        prop_assert!(near(hand.at("card"), there), "{:?}", hand.at("card"));
    }
}

/// How a card is dragged sideways, with its limits and stops.
fn slider(limits: [u8; 2], stops: &[i16]) -> (Value, [f32; 2], Vec<f32>) {
    let [low, high] = [
        -f32::from(limits[0] % 140) - 1.,
        f32::from(limits[1] % 140) + 1.,
    ];
    let mut stops: Vec<f32> = stops
        .iter()
        .take(5)
        .map(|stop| f32::from(*stop % 141))
        .collect();
    stops.retain(|stop| (low..=high).contains(stop));
    let drag = json!({
        "axis": "x", "x": [low, high], "stops": stops,
        "sets": {"value": "level", "at": [0, 100]},
    });
    (drag, [low, high], stops)
}

/// Letting go leaves a layer at the nearest stop within its limits, and the value says where.
#[tear_pbt::test]
fn dragging_ends_at_the_nearest_stop(limits: [u8; 2], stops: Vec<i16>, by: i16, up: i8) {
    let (drag, [low, high], stops) = slider(limits, &stops);
    let doc = screen(json!({"level": 0}), json!({ "drag": drag }));
    // The value puts the layer at its lower limit to begin with.
    let scene = resolve(&doc);
    let by = f32::from(by % 400);
    let at = (low + by).clamp(low, high);
    let far = |stop: &f32| (stop - at).abs();
    let wanted = stops
        .iter()
        .copied()
        .map(|stop| far(&stop))
        .fold(f32::MAX, f32::min);
    let step = Input::Drag {
        layer: "card".into(),
        by: [by, f32::from(up)],
    };
    let run = play::run(&doc, &scene, "home", &[step]).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    let Scalar::Number(level) = run.values["home"]["level"] else {
        panic!("the value is no number");
    };
    let rest = low + (high - low) * level as f32 / 100.;
    if stops.is_empty() {
        prop_assert!((rest - at).abs() < 0.02, "{rest} is not {at}");
    } else {
        prop_assert!(stops.iter().any(|stop| (stop - rest).abs() < 0.02));
        prop_assert!((far(&rest) - wanted).abs() < 0.05);
    }
}

fn recorded(doing: Doing, to: &str) -> Recorded {
    Recorded {
        doing,
        to: Some(to.into()),
        text: None,
        key: None,
        ms: None,
        by: None,
    }
}

/// However someone drags and throws a layer, the recorded step ends in the same place. The layer is
/// under the pointer until then, and its spring brings it to where the value says.
#[tear_pbt::test]
fn a_throw_repeats_as_recorded(
    limits: [u8; 2],
    stops: Vec<i16>,
    path: Vec<(i8, u8)>,
    feel: [u8; 2],
    tied: bool,
) {
    let (mut drag, [low, high], _) = slider(limits, &stops);
    drag["spring"] = spring(feel[0], feel[1]);
    if !tied {
        drag.as_object_mut().unwrap().remove("sets");
    }
    let doc = screen(json!({"level": 50}), json!({ "drag": drag }));
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene);
    let first = hand.at("card")[0];
    let start = Point {
        x: first + 40.,
        y: 180.,
    };
    hand.point(start.x, start.y);
    hand.act(|session, stage| session.press(stage, start));
    let mut x = start.x;
    // Far enough to count as dragging.
    for (by, ms) in [(9, 16)].into_iter().chain(path.into_iter().take(8)) {
        x += f32::from(by);
        hand.point(x, start.y);
        let far = (x - start.x).clamp(low - first + CARD[0], high - first + CARD[0]);
        prop_assert!(near(hand.at("card"), [first + far, CARD[1]]));
        hand.frame(f32::from(ms % 40));
    }
    let end = Point { x, y: start.y };
    let step = hand.act(|session, stage| session.release(stage, end));
    let dragged = step.dragged.expect("it was dragged");
    hand.rest();
    let rest = [first + dragged.by[0], CARD[1]];
    prop_assert!(near(hand.at("card"), rest), "{:?}", hand.at("card"));

    let values = [("level".to_owned(), hand.value("level"))];
    let test = Recording {
        steps: vec![Recorded {
            by: Some(dragged.by),
            ..recorded(Doing::Drag, "card")
        }],
        ends: Ending {
            to: "home".into(),
            values: values.into(),
        },
    };
    let verdict = play::replay(&doc, &scene, "home", "Drags", &test);
    prop_assert!(verdict.passed, "{verdict:?}");
}

/// A press that ends without a click puts back what it dragged, and the value too.
#[tear_pbt::test]
fn giving_up_puts_a_layer_back(by: i8, frames: u8) {
    let (drag, ..) = slider([100, 100], &[]);
    let doc = screen(json!({"level": 50}), json!({ "drag": drag }));
    let scene = resolve(&doc);
    let mut hand = Hand::new(&doc, &scene);
    let first = hand.at("card");
    let start = Point { x: 190., y: 180. };
    hand.point(start.x, start.y);
    hand.act(|session, stage| session.press(stage, start));
    hand.point(start.x + f32::from(by), start.y);
    for _ in 0..frames % 5 {
        hand.frame(16.);
    }
    hand.act(|session, _| {
        session.cancel();
        Step::default()
    });
    hand.rest();
    prop_assert!(near(hand.at("card"), first));
    prop_assert_eq!(hand.value("level"), Scalar::Number(50.));
}

/// `drop` runs once the value is final, and a press that stays in place still clicks.
#[tear_pbt::test]
fn letting_go_can_lead_somewhere(far: bool) {
    let drag = json!({"axis": "x", "x": [0, 120], "stops": [0, 120], "sets": {"value": "open"}});
    let mut doc = screen(json!({"open": 0, "clicks": 0}), json!({ "drag": drag }));
    let actions = json!({
        "drop": {"actions": [{"type": "when", "tests": [{"value": "open", "is": "equal", "than": 120}],
            "then": [{"type": "go", "to": "next"}]}]},
        "click": {"actions": [{"type": "set", "value": "clicks", "add": 1}]},
    });
    let card = doc.nodes.get_mut("card").unwrap();
    card.design.interactions = serde_json::from_value(actions).unwrap();
    doc.nodes.insert(
        "next".into(),
        layer("next", Kind::Frame, [500., 0., 400., 400.]),
    );
    doc.roots.push("next".into());
    let scene = resolve(&doc);
    let by = if far { 80. } else { 40. };
    let drag = Input::Drag {
        layer: "card".into(),
        by: [by, 0.],
    };
    let steps = [Input::Click("card".into()), drag];
    let run = play::run(&doc, &scene, "home", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(run.screen.as_str(), if far { "next" } else { "home" });
    prop_assert_eq!(&run.values["home"]["clicks"], &Scalar::Number(1.));
}

/// A spring goes the same way however time is cut into frames.
#[tear_pbt::test]
fn springs_ignore_the_frame_rate(feel: (u16, u16), gap: i16, speed: i16, parts: u8) {
    let spring = Spring {
        stiffness: f32::from(feel.0 % 2_000) + 1.,
        damping: f32::from(feel.1 % 200) + 1.,
    };
    let (gap, speed) = (f32::from(gap % 500), f32::from(speed % 500));
    let whole = spring.swing(gap, speed, 0.4);
    let count = u16::from(parts % 30) + 1;
    let mut now = (gap, speed);
    for _ in 0..count {
        now = spring.swing(now.0, now.1, 0.4 / f32::from(count));
    }
    prop_assert!((whole.0 - now.0).abs() < 0.1, "{whole:?} {now:?}");
}

/// What a newer Ink writes stays as it is, while the rest plays, and nobody can write it here.
#[tear_pbt::test]
fn newer_reactions_are_kept(place: u8, number: i32) {
    let good = json!({"by": "tap", "moves": {"x": 30}});
    let mut later = good.clone();
    match place % 4 {
        0 => later["by"] = json!({"tilt": number}),
        1 => later["moves"]["blur"] = json!(number),
        2 => later["later"] = json!(number),
        _ => later["spring"] = json!({"bounce": number}),
    }
    let settings = json!({"reactions": {"good": good, "later": later}});
    let before = screen(json!({}), settings);
    before.validate().unwrap();
    let after: Document = serde_json::from_str(&serde_json::to_string(&before).unwrap()).unwrap();
    prop_assert_eq!(&after, &before);
    let known: Vec<_> = after.nodes["card"].design.reactions().into_keys().collect();
    prop_assert_eq!(known, vec!["good".to_owned()]);

    let write = |settings: Value| {
        let patch = json!({"design": {"prototype": settings}});
        let command = Command::Update {
            id: "card".into(),
            patch: patch.as_object().unwrap().clone(),
        };
        check_command(&screen(json!({}), json!({})), &command)
    };
    prop_assert!(write(json!({"reactions": {"mine": later}})).is_err());
    prop_assert_eq!(write(json!({"reactions": {"mine": good}})), Ok(()));
    prop_assert_eq!(write(json!({"reactions": null, "drag": null})), Ok(()));
    let wrong = match place % 7 {
        0 => json!({"reactions": {"mine": {"by": "tap", "moves": {}}}}),
        1 => json!({"reactions": {"mine": {"by": {"scroll": {"to": 0}}, "moves": {"x": 1}}}}),
        2 => json!({"reactions": {"mine": {"by": "tap", "moves": {"opacity": 2}}}}),
        3 => json!({"drag": {"axis": "x", "x": [10, 20]}}),
        4 => json!({"drag": {"axis": "x", "x": [0, 20], "stops": [40]}}),
        5 => json!({"drag": {"axis": "both", "stops": [40]}}),
        _ => json!({"drag": {"axis": "both", "sets": {"value": "level"}}}),
    };
    prop_assert!(write(wrong.clone()).is_err(), "{wrong}");
}

/// Tests recorded before dragging existed are stored as they were.
#[tear_pbt::test]
fn older_recordings_stay_the_same(wait: u16) {
    let steps = json!([{"do": "click", "to": "card"}, {"do": "wait", "ms": f32::from(wait)}]);
    let test = json!({"steps": steps, "ends": {"to": "home"}});
    let read: BTreeMap<String, Recording> =
        serde_json::from_value(json!({ "Old": test.clone() })).unwrap();
    prop_assert_eq!(serde_json::to_value(&read["Old"]).unwrap(), test);
}
