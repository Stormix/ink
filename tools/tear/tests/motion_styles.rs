//! Motion styles play like the animations they stand for, edits keep what plays, and only styles
//! with a version for less motion play differently for people who ask for it.

use ink_engine::Engine;
use ink_model::{
    Animation, AtRest, Batch, Command, Document, Kind, MotionLink, MotionStyle, Node, Open,
    ReducedMotion, check_command, design::library, set_design, set_layer,
};
use ink_scene::{Scene, resolve};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

const MS: f32 = 800.;

fn animation(x: i8, delay: u8) -> Animation {
    let animation: Animation = serde_json::from_value(json!({
        "tracks": [
            { "property": "x", "relative": true, "keys": [
                { "at": 0, "value": f32::from(x), "easing": "ease_out" }, { "at": 1, "value": 0 },
            ] },
            { "property": "opacity", "keys": [{ "at": 0, "value": 0 }, { "at": 1, "value": 1 }] },
            { "property": "fill", "keys": [
                { "at": 0, "value": "#CC3300" }, { "at": 1, "value": "#336699" },
            ] },
        ],
        "ms": MS, "delay_ms": f32::from(delay),
    }))
    .unwrap();
    animation.check().unwrap();
    animation
}

fn layer(id: &str, kind: Kind, motion: Value) -> Node {
    let mut node = Node {
        id: id.into(),
        name: id.into(),
        kind,
        page_id: Document::default().pages[0].id.clone(),
        x: 40.,
        y: 20.,
        width: 32.,
        height: 24.,
        fill: Some(serde_json::from_value(json!({ "type": "solid", "color": "#336699" })).unwrap()),
        ..Node::default()
    };
    node.design.motion = serde_json::from_value(motion).unwrap();
    node
}

fn document(nodes: Vec<Node>) -> Document {
    Document {
        id: "board".into(),
        roots: nodes.iter().map(|node| node.id.clone()).collect(),
        nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
        ..Document::default()
    }
}

fn with_style(mut doc: Document, name: &str, style: MotionStyle) -> Document {
    let styles = &mut doc.design.motion_styles;
    styles.insert(name.into(), Open::Known(style));
    doc
}

fn apply(engine: &mut Engine, commands: Vec<Command>) -> Result<(), String> {
    let revision = engine.document().revision;
    let batch = Batch {
        author: "designer".into(),
        request_id: format!("edit-{revision}"),
        base_revision: revision,
        label: "Edit".into(),
        commands,
    };
    engine.apply(batch).map(|_| ()).map_err(|e| e.to_string())
}

fn animation_of(doc: &Document, id: &str) -> Option<Animation> {
    let doc = doc.expanded().unwrap();
    let mut entries = doc.nodes[id].design.motion.values();
    entries.next()?.known().cloned()
}

fn look(scene: &Scene, id: &str, ms: f64) -> (f32, f32, Value) {
    let shown = scene.at(ms);
    let item = shown.get(id).unwrap();
    (item.bounds.x, item.node.opacity, json!(item.node.fill))
}

/// A layer that follows a style looks at every moment like one with the animation itself, and its
/// own delay replaces the style's.
#[tear_pbt::test]
fn links_play_the_style(x: i8, delay: u8, own: u8, waits: bool, at: u16) {
    let style = animation(x, delay);
    let mut expected = style.clone();
    let mut link = json!({ "style": "Enter" });
    if waits {
        expected.delay_ms = f32::from(own);
        link["delay_ms"] = json!(own);
    }
    let shared = layer("shared", Kind::Rectangle, json!({ "enter": link }));
    let plain = layer("plain", Kind::Rectangle, json!({ "enter": expected }));
    let doc = with_style(
        document(vec![shared, plain]),
        "Enter",
        MotionStyle::new(style),
    );
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let at = f64::from(at % 1200);
    prop_assert_eq!(look(&scene, "shared", at), look(&scene, "plain", at));
}

/// Less motion changes only what follows a style with a version for it. That version either keeps
/// the layer at rest or fades it in place, and the page itself stays as it was.
#[tear_pbt::test]
fn reduced_motion_is_opt_in(x: i8, at: u16, choice: u8) {
    let style = animation(x, 0);
    let reduced = match choice % 3 {
        0 => None,
        1 => Some(ReducedMotion::Rest(AtRest::Still)),
        _ => style.without_movement().map(ReducedMotion::Animation),
    };
    let shared = layer(
        "shared",
        Kind::Rectangle,
        json!({ "enter": { "style": "Enter" } }),
    );
    let plain = layer("plain", Kind::Rectangle, json!({ "enter": style }));
    let still = layer("still", Kind::Rectangle, json!({}));
    let style = MotionStyle {
        reduced,
        ..MotionStyle::new(style)
    };
    style.check().unwrap();
    let doc = with_style(document(vec![shared, plain, still]), "Enter", style);
    let scene = resolve(&doc);
    prop_assert_eq!(scene.has_reduced_motion(), choice % 3 != 0);
    let at = f64::from(at % 1200);
    let full = look(&scene, "shared", at);
    let calm = scene.with_reduced_motion();
    let rest = look(&scene, "still", at);
    let shown = look(&calm, "shared", at);
    match choice % 3 {
        0 => prop_assert_eq!(&shown, &full),
        1 => prop_assert_eq!(&shown, &rest),
        _ => {
            prop_assert_eq!(shown.0, rest.0);
            prop_assert_eq!((shown.1, &shown.2), (full.1, &full.2));
        }
    }
    prop_assert_eq!(look(&calm, "plain", at), look(&scene, "plain", at));
    prop_assert_eq!(look(&scene, "shared", at), full);
    // Playing it once more changes nothing.
    prop_assert_eq!(look(&calm.with_reduced_motion(), "shared", at), shown);
}

/// Files without motion styles are written as before. With them they come back the same, also when
/// a newer Ink wrote a style, and what was resolved never gets into a file.
#[tear_pbt::test]
fn files_keep_styles(x: i8, delay: u8, linked: bool, newer: bool) {
    let own = json!({ "enter": animation(x, delay) });
    let link = json!({ "enter": { "style": "Enter" } });
    let motion = if linked { link } else { own };
    let mut doc = document(vec![layer("card", Kind::Rectangle, motion)]);
    if linked {
        let mut style = json!(MotionStyle::new(animation(x, delay)));
        if newer {
            style["animation"]["wobble"] = json!(1);
        }
        let style = serde_json::from_value(style).unwrap();
        doc.design.motion_styles.insert("Enter".into(), style);
    }
    let text = serde_json::to_string(&doc).unwrap();
    prop_assert_eq!(text.contains("motion_styles"), linked);
    let back: Document = serde_json::from_str(&text).unwrap();
    back.validate().unwrap();
    prop_assert_eq!(serde_json::to_string(&back).unwrap(), text);
    let resolved = serde_json::to_string(&back.expanded().unwrap()).unwrap();
    prop_assert!(!resolved.contains("shared_motion"));
    // A style this version can't read leaves the layer at rest.
    prop_assert_eq!(animation_of(&back, "card").is_none(), linked && newer);
}

/// A component whose layer follows a style, an instance that waits longer, and a loose layer.
fn board(x: i8, wait: u8) -> Document {
    let mut card = layer("card", Kind::Frame, json!({}));
    card.component = true;
    card.children = vec!["dot".into()];
    let dot = layer(
        "dot",
        Kind::Rectangle,
        json!({ "enter": { "style": "Enter" } }),
    );
    let mut copy = layer("copy", Kind::Instance, json!({}));
    copy.fill = None;
    copy.master = Some("card".into());
    let link =
        json!({ "design": { "motion": { "enter": { "style": "Enter", "delay_ms": wait } } } });
    copy.overrides
        .insert("dot".into(), link.as_object().unwrap().clone());
    let loose = layer(
        "loose",
        Kind::Rectangle,
        json!({ "enter": { "style": "Enter" } }),
    );
    let mut doc = document(vec![card, copy, loose]);
    doc.nodes.insert("dot".into(), dot);
    with_style(doc, "Enter", MotionStyle::new(animation(x, 0)))
}

/// Renaming, detaching and deleting a style keep what every layer plays, also inside instances,
/// and undo brings the document back.
#[tear_pbt::test]
fn edits_keep_what_plays(x: i8, wait: u8, choice: u8) {
    const LAYERS: [&str; 3] = ["dot", "copy/dot", "loose"];
    let mut engine = Engine::new(board(x, wait)).unwrap();
    let before = engine.document().clone();
    let played = |doc: &Document| LAYERS.map(|id| animation_of(doc, id).unwrap());
    let expected = played(&before);
    prop_assert_eq!(expected[1].delay_ms, f32::from(wait));
    prop_assert_eq!(before.motion_style_uses("Enter").len(), 3);
    let commands = match choice % 3 {
        0 => before.rename_motion_style("Enter", "Arrive"),
        1 => before.detach_motion_style("copy/dot", "enter"),
        _ => before.delete_motion_style("Enter"),
    };
    apply(&mut engine, commands.unwrap()).unwrap();
    let after = engine.document().clone();
    prop_assert_eq!(played(&after), expected);
    let uses = ["Enter", "Arrive"].map(|name| after.motion_style_uses(name).len());
    prop_assert_eq!(uses, [[0, 3], [2, 0], [0, 0]][usize::from(choice % 3)]);
    prop_assert_eq!(
        after.design.motion_styles.contains_key("Enter"),
        choice % 3 == 1
    );
    engine.undo("designer", "back", None, false).unwrap();
    let restored = engine.document();
    prop_assert_eq!(&restored.nodes, &before.nodes);
    prop_assert_eq!(&restored.design, &before.design);
}

/// A change to a style reaches everything that follows it, and a version without movement follows
/// the new animation.
#[tear_pbt::test]
fn updates_reach_every_layer(x: i8, to: i8, wait: u8, calm: bool) {
    let mut engine = Engine::new(board(x, wait)).unwrap();
    if calm {
        let reduced = animation(x, 0).without_movement();
        let commands = engine
            .document()
            .reduce_motion_style("Enter", reduced.map(ReducedMotion::Animation));
        apply(&mut engine, commands.unwrap()).unwrap();
    }
    let mut wanted = animation(to, 0);
    wanted.tracks.pop();
    let own = set_layer(
        "loose",
        json!({ "design": { "motion": { "enter": wanted } } }),
    );
    apply(&mut engine, vec![own]).unwrap();
    prop_assert_eq!(engine.document().motion_style_uses("Enter").len(), 2);
    let commands = engine
        .document()
        .update_motion_style("Enter", "loose", "enter");
    apply(&mut engine, commands.unwrap()).unwrap();
    let doc = engine.document();
    prop_assert_eq!(doc.motion_style_uses("Enter").len(), 3);
    prop_assert_eq!(animation_of(doc, "dot"), Some(wanted.clone()));
    let style = doc.design.motion_styles["Enter"].known().unwrap();
    let expected = wanted.without_movement().map(ReducedMotion::Animation);
    prop_assert_eq!(&style.reduced, &expected.filter(|_| calm));
}

/// What can't play is refused with nothing changed: a style that isn't there, one without tracks,
/// and a link that also has tracks.
#[tear_pbt::test]
fn broken_styles_are_refused(x: i8, choice: u8) {
    let doc = board(x, 0);
    let command = match choice % 4 {
        0 => set_layer(
            "loose",
            json!({ "design": { "motion": { "enter": { "style": "Gone" } } } }),
        ),
        1 => set_design(json!({ "motion_styles": { "Enter": null } })),
        2 => set_design(json!({ "motion_styles": { "Bad": {
            "animation": { "tracks": [], "ms": 800 },
        } } })),
        _ => set_layer(
            "loose",
            json!({ "design": { "motion": { "enter": {
            "style": "Enter", "tracks": [], "ms": 800,
        } } } }),
        ),
    };
    let mut engine = Engine::new(doc.clone()).unwrap();
    let checked = check_command(&doc, &command);
    let refused = checked.is_err() || apply(&mut engine, vec![command]).is_err();
    prop_assert!(refused);
    prop_assert_eq!(&engine.document().nodes, &doc.nodes);
    prop_assert_eq!(&engine.document().design, &doc.design);
}

/// A copied layer keeps its link where the style exists, and brings its own animation elsewhere.
#[tear_pbt::test]
fn copies_settle(x: i8, wait: u8, known: bool) {
    let source = board(x, wait);
    let node = &source.nodes["copy"];
    let styles = source.motion_styles_of([node].into_iter());
    prop_assert_eq!(styles.len(), 1);
    let target = if known {
        source.design.clone()
    } else {
        Document::default().design
    };
    let mut copy = node.clone();
    target.settle_motion(&mut copy, &styles);
    if known {
        prop_assert_eq!(&copy, node);
    } else {
        let entry = copy.overrides["dot"]["design"]["motion"]["enter"].clone();
        prop_assert!(MotionLink::read(&entry).is_none());
        let own: Animation = serde_json::from_value(entry).unwrap();
        prop_assert_eq!(Some(own), animation_of(&source, "copy/dot"));
    }
}

/// A linked library brings its motion styles under its own name. Loading it again changes nothing.
#[tear_pbt::test]
fn libraries_bring_styles(x: i8, wait: u8) {
    let mut source = board(x, wait);
    source.id = "kit".into();
    let load = |doc: &Document| library::plan(doc, "kit", "Kit", "kit.ink", &source).unwrap();
    let mut engine = Engine::new(document(vec![])).unwrap();
    let plan = load(engine.document());
    apply(&mut engine, plan.commands).unwrap();
    let doc = engine.document();
    prop_assert!(doc.design.motion_styles.contains_key("kit/Enter"));
    prop_assert_eq!(animation_of(doc, "kit.dot"), animation_of(&source, "dot"));
    prop_assert!(load(doc).is_empty());
}
