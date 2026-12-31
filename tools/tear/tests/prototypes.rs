use ink_engine::Engine;
use ink_model::{
    Batch, Command, ComponentSlot, Document, Interactions, Kind, Look, Looks, Node, Point,
    Replacement, Sizing, VariantFamily, VariantProperty, check_command,
};
use ink_scene::play::{self, Input, Problem, Session, Shot, Stage, View};
use serde_json::{Value, json};
use std::collections::BTreeMap;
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

fn document(nodes: Vec<Node>, roots: &[&str]) -> Document {
    Document {
        id: "board".into(),
        roots: roots.iter().map(|id| (*id).to_owned()).collect(),
        nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
        ..Document::default()
    }
}

/// A design with a button that links to a second screen, and something in front of the button.
fn covered(cover: Node) -> Document {
    let mut cart = layer("cart", Kind::Frame, [0., 0., 200., 200.]);
    cart.children = vec!["pay".into(), cover.id.clone()];
    let mut pay = layer("pay", Kind::Rectangle, [50., 50., 100., 100.]);
    pay.fill = serde_json::from_value(json!({"type": "solid", "color": "#112233"})).unwrap();
    pay.design.interactions =
        serde_json::from_value(json!({"click": {"actions": [{"type": "go", "to": "receipt"}]}}))
            .unwrap();
    let receipt = layer("receipt", Kind::Frame, [400., 0., 200., 200.]);
    document(vec![cart, pay, cover, receipt], &["cart", "receipt"])
}

/// What a newer Ink writes survives being opened and saved here, wherever it is new.
#[tear_pbt::test]
fn newer_prototypes_are_kept(place: u8, number: i32, word: u8) {
    let odd = json!({"type": format!("later-{word}"), "to": "cart", "amount": number});
    let click = match place % 5 {
        0 => json!({"actions": [odd]}),
        1 => json!({"actions": [{"type": "go", "to": "cart", "transition": odd}]}),
        2 => json!({"actions": [{"type": "go", "to": "cart", "after": number}]}),
        3 => json!({"actions": [{"type": "back"}], "when": odd}),
        _ => json!([odd]),
    };
    let design = json!({
        "interactions": {"click": click, format!("later-{word}"): odd},
        "prototype": {format!("setting-{word}"): odd},
    });
    let mut cart = layer("cart", Kind::Frame, [0., 0., 100., 100.]);
    cart.design = serde_json::from_value(design.clone()).unwrap();
    let before = document(vec![cart], &["cart"]);
    before.validate().unwrap();
    let text = serde_json::to_string(&before).unwrap();
    let after: Document = serde_json::from_str(&text).unwrap();
    prop_assert_eq!(&after, &before);
    let stored = serde_json::to_value(&after.nodes["cart"].design).unwrap();
    prop_assert_eq!(&stored["prototype"], &design["prototype"]);
    let kept = &stored["interactions"];
    prop_assert_eq!(&kept[format!("later-{word}")], &odd);
    // Links are followed even inside what is not understood.
    let mut moved = after.nodes["cart"].clone();
    let links = moved.links().len();
    moved.retarget(&|to| (to == "cart").then(|| "copy".to_owned()));
    prop_assert_eq!(moved.links().len(), links);
    prop_assert!(moved.links().iter().all(|(_, to)| to == "copy"));
    // An author may not write any of it.
    let patch = json!({"design": {"interactions": kept}});
    let command = Command::Update {
        id: "cart".into(),
        patch: patch.as_object().unwrap().clone(),
    };
    prop_assert!(check_command(&document(vec![], &[]), &command).is_err());
    // Carrying along what a layer already has is not writing it.
    prop_assert_eq!(check_command(&after, &command), Ok(()));
    let settings = json!({"design": {"prototype": {"start": {"name": word}}}});
    let command = Command::Update {
        id: "cart".into(),
        patch: settings.as_object().unwrap().clone(),
    };
    prop_assert!(check_command(&after, &command).is_err());
}

/// Designs without prototypes stay readable in versions that do not know them.
#[tear_pbt::test]
fn plain_designs_do_not_mention_prototypes(kinds: Vec<bool>) {
    let nodes: Vec<Node> = kinds
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            let kind = if *frame { Kind::Frame } else { Kind::Rectangle };
            layer(&format!("layer-{i}"), kind, [0., 0., 10., 10.])
        })
        .collect();
    let ids: Vec<String> = nodes.iter().map(|node| node.id.clone()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let value: Value = serde_json::to_value(document(nodes, &ids)).unwrap();
    for id in ids {
        let design = &value["nodes"][id]["design"];
        prop_assert!(design.get("interactions").is_none() && design.get("prototype").is_none());
    }
}

/// A run clicks a button where it shows, and names what hides it when it does not.
#[tear_pbt::test]
fn a_click_needs_a_visible_button(x: u8, y: u8, side: u8, painted: bool, text: bool) {
    let area = [x, y, side].map(|n| f32::from(n % 200));
    let area = [area[0], area[1], area[2] + 1., area[2] + 1.];
    let kind = if text { Kind::Text } else { Kind::Frame };
    let mut cover = layer("toast", kind, area);
    cover.text = "Saved".into();
    cover.fill = painted
        .then(|| serde_json::from_value(json!({"type": "solid", "color": "#445566"})).unwrap());
    let doc = covered(cover);
    let scene = ink_scene::resolve(&doc);
    let run = play::run(
        &doc,
        &scene,
        "cart",
        &[Input::Click("pay".into()), Input::Back],
    )
    .unwrap();
    let hides = |start: f32| start <= 50. && start + area[2] >= 150.;
    if painted && !text && hides(area[0]) && hides(area[1]) {
        let by = "toast".to_owned();
        let name = by.clone();
        prop_assert_eq!(run.trace.len(), 1);
        prop_assert_eq!(&run.trace[0].problem, &Some(Problem::Covered { by, name }));
    } else if !painted || text {
        prop_assert!(run.done);
        prop_assert_eq!(run.trace[0].screen.as_str(), "receipt");
        prop_assert_eq!(run.screen.as_str(), "cart");
    }
    // A click at a point agrees with what is in front there.
    let at = |at: f32, start: f32| at >= start && at <= start + area[2];
    let blocked = painted && !text && at(100., area[0]) && at(100., area[1]);
    let run = play::run(&doc, &scene, "cart", &[Input::ClickAt([100., 100.])]).unwrap();
    prop_assert_eq!(run.done, !blocked);
}

fn go(to: &str) -> Interactions {
    serde_json::from_value(json!({"click": {"actions": [{"type": "go", "to": to}]}})).unwrap()
}

fn link(node: &mut Node, to: &str) {
    node.design.interactions = go(to);
}

fn copy(id: &str, new_id: &str) -> Command {
    Command::Duplicate {
        id: id.into(),
        new_id: new_id.into(),
        offset: Point::default(),
    }
}

fn applied(document: Document, commands: Vec<Command>) -> Document {
    let mut engine = Engine::new(document).unwrap();
    let base_revision = engine.document().revision;
    let batch = Batch {
        author: "agent".into(),
        request_id: "copies".into(),
        base_revision,
        label: String::new(),
        commands,
    };
    engine.apply(batch).unwrap();
    engine.document().clone()
}

/// Every copy in a chain of copies leads to itself, not to the next one.
#[tear_pbt::test]
fn copies_of_copies_keep_their_own_links(count: u8) {
    let count = usize::from(count % 5) + 1;
    let mut home = layer("home-0", Kind::Frame, [0., 0., 100., 100.]);
    home.children = vec!["tab".into()];
    let mut tab = layer("tab", Kind::Rectangle, [0., 0., 50., 50.]);
    link(&mut tab, "home-0");
    let commands = (0..count).map(|i| copy(&format!("home-{i}"), &format!("home-{}", i + 1)));
    let commands = commands.collect();
    let after = applied(document(vec![home, tab], &["home-0"]), commands);
    for i in 0..=count {
        let id = format!("home-{i}");
        let tab = &after.nodes[&after.nodes[&id].children[0]];
        prop_assert_eq!(tab.links(), vec![("click".to_owned(), id)]);
    }
}

/// Screens duplicated together lead to each other's copies, also from content an instance holds.
#[tear_pbt::test]
fn held_links_follow_their_screens(together: bool, reversed: bool) {
    let mut card = layer("card", Kind::Frame, [500., 0., 80., 80.]);
    card.component = true;
    card.children = vec!["body".into()];
    let mut body = layer("body", Kind::Frame, [0., 0., 80., 80.]);
    body.design.slot = Some(ComponentSlot::default());
    let mut held = layer("buy", Kind::Rectangle, [0., 0., 40., 40.]);
    link(&mut held, "receipt");
    let mut used = layer("used", Kind::Instance, [0., 0., 80., 80.]);
    used.master = Some("card".into());
    let content = Replacement {
        whole: false,
        roots: vec!["buy".into()],
        nodes: [("buy".to_owned(), held)].into(),
    };
    used.design.replacements.insert("body".into(), content);
    let mut cart = layer("cart", Kind::Frame, [0., 0., 100., 100.]);
    cart.children = vec!["used".into()];
    let receipt = layer("receipt", Kind::Frame, [200., 0., 100., 100.]);
    let before = document(
        vec![card, body, used, cart, receipt],
        &["card", "cart", "receipt"],
    );
    let mut commands = vec![copy("cart", "cart-copy")];
    if together {
        commands.push(copy("receipt", "receipt-copy"));
    }
    if reversed {
        commands.reverse();
    }
    let after = applied(before, commands);
    let used = &after.nodes[&after.nodes["cart-copy"].children[0]];
    let to = if together { "receipt-copy" } else { "receipt" };
    prop_assert_eq!(used.links(), vec![("click".to_owned(), to.to_owned())]);
    prop_assert!(after.broken_prototype_links().is_empty());
}

/// A run uses the link of the layer it was asked to click, not one inside or around it.
#[tear_pbt::test]
fn a_click_runs_the_layers_own_link(labelled: bool, linked_screen: bool) {
    let mut cart = layer("cart", Kind::Frame, [0., 0., 200., 200.]);
    cart.children = vec!["sheet".into(), "note".into()];
    if linked_screen {
        link(&mut cart, "cart");
    }
    let mut sheet = layer("sheet", Kind::Frame, [0., 0., 200., 200.]);
    sheet.children = vec!["pay".into()];
    link(&mut sheet, "help");
    let mut pay = layer("pay", Kind::Rectangle, [50., 50., 100., 100.]);
    link(&mut pay, "receipt");
    // A text over the button lets the click through, whatever the frame around it does.
    let mut note = layer("note", Kind::Text, [50., 50., 100., 100.]);
    note.text = "Pay".into();
    note.visible = labelled;
    let mut hidden = layer("hidden", Kind::Frame, [900., 0., 200., 200.]);
    hidden.visible = false;
    let receipt = layer("receipt", Kind::Frame, [300., 0., 200., 200.]);
    let help = layer("help", Kind::Frame, [600., 0., 200., 200.]);
    let mut doc = document(
        vec![cart, sheet, pay, note, receipt, help, hidden],
        &["cart", "receipt", "help", "hidden"],
    );
    let scene = ink_scene::resolve(&doc);
    for (id, to) in [("sheet", "help"), ("pay", "receipt")] {
        let run = play::run(&doc, &scene, "cart", &[Input::Click(id.into())]).unwrap();
        prop_assert!(run.done);
        prop_assert_eq!(run.trace[0].layer.as_deref(), Some(id));
        prop_assert_eq!(run.screen.as_str(), to);
    }
    link(doc.nodes.get_mut("pay").unwrap(), "hidden");
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&doc, &scene, "cart", &[Input::Click("pay".into())]).unwrap();
    let to = "hidden".to_owned();
    prop_assert_eq!(&run.trace[0].problem, &Some(Problem::HiddenScreen { to }));
    prop_assert!(play::run(&doc, &scene, "hidden", &[]).is_err());
}

fn lasting(variants: &BTreeMap<String, String>) -> Looks {
    let look = |to: &String| Look {
        lasting: Some(to.clone()),
        held: None,
    };
    let looks = variants.iter();
    looks.map(|(id, to)| (id.clone(), look(to))).collect()
}

/// Two variants of a switch that change into each other, a card that holds one, and a screen with
/// two cards and a loose switch. The screen sits in a themed section that gives it its width.
fn switches(words: [&str; 2], filled: bool) -> Document {
    let variant = |id: &str, to: &str, width: f32| {
        let mut node = layer(id, Kind::Frame, [900., 0., width, 40.]);
        node.component = true;
        node.children = vec![format!("{id}-label"), format!("{id}-knob")];
        node.design.interactions =
            serde_json::from_value(json!({"click": {"actions": [{"type": "change", "to": to}]}}))
                .unwrap();
        node.design.bindings.insert("fill".into(), "ground".into());
        node.fill = solid("#000000");
        let mut label = layer(&format!("{id}-label"), Kind::Text, [4., 4., 60., 20.]);
        label.name = "Label".into();
        label.text = id.into();
        let mut knob = layer(&format!("{id}-knob"), Kind::Rectangle, [70., 5., 20., 20.]);
        knob.name = "Knob".into();
        knob.fill = solid("#ffffff");
        [node, label, knob]
    };
    let instance = |id: &str, of: &str, area: [f32; 4]| {
        let mut node = layer(id, Kind::Instance, area);
        node.master = Some(of.into());
        node
    };
    let mut card = layer("card", Kind::Frame, [900., 200., 160., 60.]);
    card.component = true;
    card.children = vec!["inner".into()];
    let mut section = layer("section", Kind::Frame, [0., 0., 400., 500.]);
    section.design.theme.insert("mode".into(), "dark".into());
    section.layout.direction = ink_model::Direction::Column;
    section.children = vec!["screen".into()];
    let mut screen = layer("screen", Kind::Frame, [0., 0., 300., 400.]);
    if filled {
        screen.width_mode = Sizing::Fill;
    }
    screen.children = ["first", "second", "loose"].map(String::from).to_vec();
    let mut first = instance("first", "card", [0., 0., 160., 60.]);
    let mut second = instance("second", "card", [0., 100., 160., 60.]);
    for (card, word) in [&mut first, &mut second].into_iter().zip(words) {
        let patch = json!({"text": word}).as_object().unwrap().clone();
        card.overrides.insert("inner/off-label".into(), patch);
    }
    let mut nodes = vec![card, section, screen, first, second];
    nodes.extend(variant("off", "on", 100.));
    nodes.extend(variant("on", "off", 120.));
    nodes.push(instance("inner", "off", [10., 10., 100., 40.]));
    nodes.push(instance("loose", "off", [0., 200., 100., 40.]));
    let mut doc = document(nodes, &["section", "card", "off", "on"]);
    doc.design = serde_json::from_value(json!({
        "themes": {"mode": ["light", "dark"]},
        "variables": {"ground": {"kind": "color", "values": [
            {"value": "#dddddd"}, {"value": "#222222", "theme": {"mode": "dark"}},
        ]}},
    }))
    .unwrap();
    let state = |value: &str| [("State".to_owned(), value.to_owned())].into();
    let family = VariantFamily {
        name: "Switch".into(),
        properties: vec![VariantProperty {
            name: "State".into(),
            values: vec!["Off".into(), "On".into()],
        }],
        variants: [
            ("off".to_owned(), state("Off")),
            ("on".to_owned(), state("On")),
        ]
        .into(),
    };
    doc.design.families.insert("switch".into(), family);
    doc.validate().unwrap();
    doc
}

fn change(to: &str) -> Value {
    json!({"actions": [{"type": "change", "to": to}]})
}

/// The switches with variants for a pointer over them and one that holds them down. Those are
/// smaller, and only say how they look.
fn hovering() -> Document {
    let mut doc = switches(["Wifi", "Sound"], true);
    for (state, of, width) in [
        ("glow", "off", 30.),
        ("shine", "on", 140.),
        ("down", "off", 20.),
    ] {
        let mut node = doc.nodes[of].clone();
        node.id = state.into();
        node.width = width;
        node.design.interactions.clear();
        node.children = vec![format!("{state}-label"), format!("{state}-knob")];
        for part in ["label", "knob"] {
            let mut inner = doc.nodes[&format!("{of}-{part}")].clone();
            inner.id = format!("{state}-{part}");
            doc.nodes.insert(inner.id.clone(), inner);
        }
        doc.nodes.insert(state.into(), node);
        doc.roots.push(state.into());
        let family = doc.design.families.get_mut("switch").unwrap();
        family.properties[0].values.push(state.into());
        let choice = [("State".to_owned(), state.to_owned())].into();
        family.variants.insert(state.into(), choice);
    }
    for (id, other, hover) in [("off", "on", "glow"), ("on", "off", "shine")] {
        let design = &mut doc.nodes.get_mut(id).unwrap().design;
        design.interactions = serde_json::from_value(
            json!({"click": change(other), "hover": change(hover), "press": change("down")}),
        )
        .unwrap();
    }
    doc.validate().unwrap();
    doc
}

/// Whatever a pointer does, each switch shows what holds it, then what it was switched to.
#[tear_pbt::test]
fn holding_ends_and_switching_stays(steps: Vec<(u8, u8)>) {
    let doc = hovering();
    let scene = ink_scene::resolve(&doc);
    let paths = ["first/inner", "second/inner", "loose"];
    let mut on = [false; 3];
    let (mut over, mut down) = (None, None);
    let mut inputs = vec![];
    for (kind, at) in steps.into_iter().take(12) {
        let at = usize::from(at % 3);
        let id = || paths[at].to_owned();
        inputs.push(match kind % 5 {
            0 => {
                (over, down) = (Some(at), None);
                Input::Hover(id())
            }
            1 => {
                (over, down) = (None, None);
                Input::Leave
            }
            2 => {
                (over, down) = (Some(at), Some(at));
                Input::Press(id())
            }
            3 if down.is_some() => {
                let held: usize = down.take().unwrap();
                on[held] = !on[held];
                Input::Release
            }
            _ => {
                on[at] = !on[at];
                (over, down) = (Some(at), None);
                Input::Click(id())
            }
        });
    }
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    let mut wanted = BTreeMap::new();
    for (at, path) in paths.into_iter().enumerate() {
        let shown = match (on[at], over == Some(at), down == Some(at)) {
            (_, _, true) => "down",
            (false, true, _) => "glow",
            (true, true, _) => "shine",
            (true, ..) => "on",
            _ => continue,
        };
        wanted.insert(path.to_owned(), shown.to_owned());
    }
    prop_assert_eq!(&run.variants, &wanted);
    // Following what each step says it changed leads to the same end.
    let mut told = BTreeMap::new();
    for changed in run.trace.iter().flat_map(|step| &step.changed) {
        told.insert(changed.instance.clone(), changed.component.clone());
    }
    told.retain(|_, component| component != "off");
    prop_assert_eq!(&told, &wanted);
}

/// A held variant does what the resting one does, except where one of them says otherwise.
#[tear_pbt::test]
fn a_held_variant_borrows_what_it_lacks(own: bool, muted: bool, nested: bool) {
    let mut doc = hovering();
    let edit = |doc: &mut Document, id: &str, click: &str| {
        let entry = serde_json::from_value(change(click)).unwrap();
        let design = &mut doc.nodes.get_mut(id).unwrap().design;
        design.interactions.insert("click".into(), entry);
    };
    edit(&mut doc, "off-knob", "down");
    if own {
        edit(&mut doc, "glow", "shine");
    }
    let path = if nested { "first/inner" } else { "loose" };
    if muted {
        let patch = json!({"design": {"interactions": {"click": null}}});
        let patch = patch.as_object().unwrap().clone();
        let (holder, target) = if nested {
            ("first", "inner")
        } else {
            ("loose", "off")
        };
        let holder = doc.nodes.get_mut(holder).unwrap();
        holder.overrides.insert(target.into(), patch);
    }
    doc.validate().unwrap();
    let held = Look {
        lasting: None,
        held: Some("glow".into()),
    };
    let staged = doc
        .staged("screen", &[(path.to_owned(), held)].into())
        .unwrap();
    let click = |id: &str| {
        let targets = staged.nodes[id].targets();
        let click = targets.into_iter().find(|target| target.trigger == "click");
        click.map(|target| target.to)
    };
    let wanted = match (muted, own) {
        (true, _) => None,
        (_, true) => Some("shine".to_owned()),
        _ => Some("on".to_owned()),
    };
    prop_assert_eq!(click(path), wanted);
    prop_assert_eq!(click(&format!("{path}/off-knob")).as_deref(), Some("down"));
    prop_assert!(staged.nodes[path].design.interactions.contains_key("hover"));
}

/// What a hover or a press does ends by itself, so an author can only change a variant with one.
#[tear_pbt::test]
fn held_triggers_only_change(press: bool, which: u8) {
    let trigger = if press { "press" } else { "hover" };
    let action = [
        json!({"type": "change", "to": "on"}),
        json!({"type": "go", "to": "screen"}),
        json!({"type": "back"}),
    ][usize::from(which % 3)]
    .clone();
    let patch = json!({"design": {"interactions": {trigger: {"actions": [action]}}}});
    let command = Command::Update {
        id: "off".into(),
        patch: patch.as_object().unwrap().clone(),
    };
    prop_assert_eq!(check_command(&hovering(), &command).is_ok(), which % 3 == 0);
}

fn solid(color: &str) -> Option<ink_model::Fill> {
    serde_json::from_value(json!({"type": "solid", "color": color})).unwrap()
}

/// A screen laid out on its own looks exactly like it does on the canvas.
#[tear_pbt::test]
fn a_screen_on_its_own_looks_the_same(filled: bool, one: u8, two: u8) {
    let words = [format!("Word {one}"), format!("Word {two}")];
    let doc = switches([&words[0], &words[1]], filled);
    let scene = ink_scene::resolve(&doc);
    let shot = Shot {
        screen: "screen".into(),
        ..Shot::default()
    };
    let lifted = View::new(&doc, &scene, shot.clone()).unwrap();
    let alone = View::staged(&doc, &scene, shot).unwrap();
    let pixels = |view: &View| view.slide().picture(&doc, 1.).unwrap();
    let (lifted, alone) = (pixels(&lifted), pixels(&alone));
    prop_assert_eq!((lifted.width, lifted.height), (alone.width, alone.height));
    prop_assert!(lifted.rgba == alone.rgba);
}

/// Playing shows another variant the way swapping the component in the editor does.
#[tear_pbt::test]
fn a_change_matches_the_editors_swap(which: u8) {
    let doc = switches(["Wifi", "Sound"], false);
    let path = ["first/inner", "second/inner", "loose"][usize::from(which % 3)];
    let swap = doc.swap_layer(path, "on").unwrap();
    let edited = applied(doc.clone(), swap.commands).expanded().unwrap();
    let looks = lasting(&[(path.to_owned(), "on".to_owned())].into());
    let staged = doc.staged("screen", &looks).unwrap();
    prop_assert_eq!(staged.instances[path].shown().unwrap(), "on");
    for (id, node) in &staged.nodes {
        let twin = &edited.nodes[id];
        prop_assert_eq!(&node.text, &twin.text);
        prop_assert_eq!(&node.fill, &twin.fill);
        prop_assert_eq!(&node.children, &twin.children);
        prop_assert_eq!([node.width, node.height], [twin.width, twin.height]);
    }
}

/// Every switch keeps its own state through any clicks, and one that is back where it began is not
/// listed.
#[tear_pbt::test]
fn switches_change_on_their_own(clicks: Vec<u8>) {
    let doc = switches(["Wifi", "Sound"], true);
    let scene = ink_scene::resolve(&doc);
    let paths = ["first/inner", "second/inner", "loose"];
    let mut on = [false; 3];
    let clicks: Vec<_> = clicks.iter().map(|at| usize::from(at % 3)).collect();
    let inputs: Vec<_> = clicks
        .iter()
        .take(12)
        .map(|at| {
            on[*at] = !on[*at];
            Input::Click(paths[*at].into())
        })
        .collect();
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    prop_assert!(run.done);
    let wanted: BTreeMap<String, String> = paths
        .into_iter()
        .zip(on)
        .filter(|(_, on)| *on)
        .map(|(path, _)| (path.to_owned(), "on".to_owned()))
        .collect();
    prop_assert_eq!(&run.variants, &wanted);
    prop_assert!(doc.broken_prototype_links().is_empty());
    // The component itself is not an instance of anything.
    let run = play::run(&doc, &scene, "off", &[Input::Click("off-knob".into())]).unwrap();
    let to = "on".to_owned();
    prop_assert_eq!(&run.trace[0].problem, &Some(Problem::NoVariant { to }));
}

/// Changes stay with a component when its page leaves the document or is copied, and copies work.
#[tear_pbt::test]
fn variants_travel_with_their_component(filled: bool, which: u8) {
    let mut doc = switches(["Wifi", "Sound"], filled);
    let after = applied(
        doc.clone(),
        vec![copy("off", "off-copy"), copy("on", "on-copy")],
    );
    prop_assert_eq!(after.nodes["off-copy"].targets()[0].to.as_str(), "on-copy");
    prop_assert_eq!(after.nodes["on-copy"].targets()[0].to.as_str(), "off-copy");
    let whole = vec![Command::DuplicatePage {
        id: "page-1".into(),
        new_id: "page-2".into(),
        name: "Copy".into(),
    }];
    let after = applied(doc.clone(), whole);
    let section = after.roots.iter().find(|id| {
        let node = &after.nodes[*id];
        node.page_id == "page-2" && node.name == "section"
    });
    let screen = &after.nodes[section.unwrap()].children[0];
    let switch = &after.nodes[screen].children[2];
    let scene = ink_scene::resolve(&after);
    let twice = [Input::Click(switch.clone()), Input::Click(switch.clone())];
    let run = play::run(&after, &scene, screen, &twice[..=usize::from(which % 2)]).unwrap();
    prop_assert!(run.done);
    prop_assert_eq!(run.variants.is_empty(), which % 2 == 1);
    for id in ["off", "on", "card"] {
        doc.nodes.get_mut(id).unwrap().page_id = "kit".into();
    }
    doc.pages.push(ink_model::Page {
        id: "kit".into(),
        name: "Kit".into(),
    });
    let page = doc.export_page("page-1").unwrap();
    prop_assert!(page.is_component("on") && page.broken_prototype_links().is_empty());
    prop_assert_eq!(page.nodes["off"].targets().len(), 1);
}

/// A component built on a variant, and content an instance was given, keep what they say when the
/// variant changes.
#[tear_pbt::test]
fn a_change_keeps_what_was_set(word: u8) {
    let word = format!("Word {word}");
    let mut doc = switches(["Wifi", "Sound"], false);
    let text = |word: &str| json!({"text": word}).as_object().unwrap().clone();
    // A component that is an instance of a variant, and an instance of that.
    let mut named = layer("named", Kind::Instance, [900., 400., 100., 40.]);
    named.component = true;
    named.master = Some("off".into());
    named.overrides.insert("off-label".into(), text(&word));
    let mut use_of = layer("use", Kind::Instance, [0., 300., 100., 40.]);
    use_of.master = Some("named".into());
    // The loose switch holds its own text instead of its component's layers.
    for id in ["off", "on"] {
        doc.nodes.get_mut(id).unwrap().design.slot = Some(ComponentSlot::default());
    }
    let mut given = layer("given", Kind::Text, [0., 0., 60., 20.]);
    given.text = "First".into();
    let content = Replacement {
        whole: false,
        roots: vec!["given".into()],
        nodes: [("given".to_owned(), given)].into(),
    };
    let first = doc.nodes.get_mut("first").unwrap();
    first.overrides.clear();
    first.design.replacements.insert("inner".into(), content);
    first.overrides.insert("inner/given".into(), text(&word));
    doc.nodes.insert("named".into(), named);
    doc.nodes.insert("use".into(), use_of);
    doc.roots.push("named".into());
    let screen = doc.nodes.get_mut("screen").unwrap();
    screen.children.push("use".into());
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let clicks = ["use", "first/inner"].map(|id| Input::Click(id.into()));
    let run = play::run(&doc, &scene, "screen", &clicks).unwrap();
    prop_assert!(run.done);
    prop_assert_eq!(run.variants.len(), 2);
    let staged = doc.staged("screen", &lasting(&run.variants)).unwrap();
    prop_assert_eq!(&staged.nodes["use/on-label"].text, &word);
    prop_assert_eq!(&staged.nodes["first/inner/given"].text, &word);
}

/// A set gets its hover variants in one edit, each for the variant it is drawn for.
#[tear_pbt::test]
fn a_set_uses_the_states_it_has(sizes: u8, first: bool, lone: bool, word: u8) {
    let hover = ["Hover", "hovered", "HOVERING"][usize::from(word % 3)];
    let mut values = vec!["Disabled".to_owned(), "Default".into(), hover.into()];
    if first {
        values.rotate_left(1);
    }
    let mut family = VariantFamily {
        name: "Button".into(),
        ..VariantFamily::default()
    };
    let mut nodes = vec![];
    let mut wanted = vec![];
    for size in 0..=sizes % 4 {
        for value in &values {
            // One size can lack the variant.
            if lone && size == 0 && value == hover {
                continue;
            }
            let id = format!("{value}-{size}");
            let mut node = layer(&id, Kind::Frame, [0., 0., 80., 30.]);
            node.component = true;
            nodes.push(node);
            let choice = [("State", value.clone()), ("Size", size.to_string())];
            let choice = choice.map(|(name, value)| (name.to_owned(), value));
            family.variants.insert(id, choice.into());
        }
        if !(lone && size == 0) {
            wanted.push((format!("Default-{size}"), format!("{hover}-{size}")));
        }
    }
    let sizes = (0..=sizes % 4).map(|size| size.to_string()).collect();
    family.properties = [("Size", sizes), ("State", values)]
        .map(|(name, values)| VariantProperty {
            name: name.into(),
            values,
        })
        .into();
    let ids: Vec<String> = nodes.iter().map(|node| node.id.clone()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut doc = document(nodes, &ids);
    doc.design.families.insert("button".into(), family);
    doc.validate().unwrap();
    let pairs = doc.unused_states("Default-0", "hover");
    prop_assert_eq!(&pairs, &wanted);
    prop_assert!(doc.unused_states("Default-0", "press").is_empty());
    let commands = doc.use_states("hover", &pairs);
    prop_assert!(commands.iter().all(|c| check_command(&doc, c).is_ok()));
    prop_assert_eq!(doc.can_add_state("Default-0", "hover"), lone);
    if pairs.is_empty() {
        return;
    }
    let after = applied(doc, commands);
    prop_assert!(after.unused_states("Default-0", "hover").is_empty());
    prop_assert!(after.broken_prototype_links().is_empty());
}

/// A new variant for a state works at once, and what the component does stays in one place.
#[tear_pbt::test]
fn a_new_state_plays_at_once(in_set: bool, press: bool, both: bool) {
    let mut doc = switches(["Wifi", "Sound"], false);
    if !in_set {
        doc.design.families.clear();
    }
    let (trigger, input) = if press {
        ("press", Input::Press("loose".into()))
    } else {
        ("hover", Input::Hover("loose".into()))
    };
    let other = if press { "hover" } else { "press" };
    let triggers = if both {
        vec![other, trigger]
    } else {
        vec![trigger]
    };
    for trigger in triggers {
        let commands = doc.add_state("off", trigger, &format!("off-{trigger}"), "set");
        let commands = commands.unwrap();
        prop_assert!(commands.iter().all(|c| check_command(&doc, c).is_ok()));
        doc = applied(doc, commands);
        prop_assert!(!doc.can_add_state("off", trigger));
        prop_assert!(doc.unused_states("off", trigger).is_empty());
    }
    let id = format!("off-{trigger}");
    prop_assert!(doc.nodes[&id].design.interactions.is_empty());
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&doc, &scene, "screen", &[input, Input::Leave]).unwrap();
    prop_assert!(run.done && run.variants.is_empty());
    prop_assert_eq!(&run.trace[0].changed[0].component, &id);
    prop_assert_eq!(&run.trace[1].changed[0].component, "off");
    let run = play::run(&doc, &scene, "screen", &[Input::Click("loose".into())]).unwrap();
    prop_assert_eq!(run.variants["loose"].as_str(), "on");
}

fn click(id: &str) -> Input {
    Input::Click(id.into())
}

/// What is inside a card stays itself while the card shows its hover variant, although that one is
/// made of copies.
#[tear_pbt::test]
fn a_layer_in_a_hovered_card_stays_itself(taps: u8, press: bool, glows: bool) {
    let mut doc = switches(["Wifi", "Sound"], false);
    let mut add = |id: &str, trigger: &str, new: &str| {
        let commands = doc
            .add_state(id, trigger, new, &format!("{new}-set"))
            .unwrap();
        doc = applied(doc.clone(), commands);
    };
    add("card", "hover", "card-hover");
    if press {
        add("card", "press", "card-press");
    }
    if glows {
        add("off", "hover", "off-hover");
    }
    let scene = ink_scene::resolve(&doc);
    let taps = usize::from(taps % 4);
    let mut inputs = vec![Input::Hover("first".into())];
    inputs.extend(std::iter::repeat_n(click("first/inner"), taps));
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    let on = taps % 2 == 1;
    prop_assert_eq!(run.variants["first"].as_str(), "card-hover");
    let inner = run.variants.get("first/inner").map(String::as_str);
    prop_assert_eq!(inner == Some("on"), on);
    prop_assert!(run.variants.len() <= 2);
    inputs.push(Input::Leave);
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    let wanted: BTreeMap<String, String> = on
        .then(|| ("first/inner".to_owned(), "on".to_owned()))
        .into_iter()
        .collect();
    prop_assert_eq!(run.variants, wanted);
}

/// While a variant is held its own link wins, and turning one off there counts as well.
#[tear_pbt::test]
fn a_held_variant_has_the_last_word(press: bool, own: bool, off: bool) {
    let mut doc = switches(["Wifi", "Sound"], false);
    let commands = doc.add_state("off", "hover", "over", "set").unwrap();
    doc = applied(doc, commands);
    let mut wanted = "on";
    if off {
        // The hover variant is built on the resting one and takes its click away.
        let mut over = layer("built", Kind::Instance, [900., 500., 100., 40.]);
        over.component = true;
        over.master = Some("off".into());
        let patch = json!({"design": {"interactions": {"click": null}}});
        let patch = patch.as_object().unwrap().clone();
        over.overrides.insert("off".into(), patch);
        doc.nodes.insert("built".into(), over);
        doc.roots.push("built".into());
        let family = doc.design.families.get_mut("switch").unwrap();
        let choice = family.variants["over"].clone();
        family.variants.insert("built".into(), choice);
        let hover = serde_json::from_value(change("built")).unwrap();
        let design = &mut doc.nodes.get_mut("off").unwrap().design;
        design.interactions.insert("hover".into(), hover);
    } else if own {
        wanted = "over";
        let to_itself = serde_json::from_value(change("over")).unwrap();
        let design = &mut doc.nodes.get_mut("over").unwrap().design;
        design.interactions.insert("click".into(), to_itself);
    }
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let inputs = if press {
        vec![Input::Press("loose".into()), Input::Release, Input::Leave]
    } else {
        vec![click("loose"), Input::Leave]
    };
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    prop_assert_eq!(run.done, !off);
    if off {
        prop_assert_eq!(&run.trace[0].problem, &Some(Problem::NoInteraction));
    } else {
        prop_assert_eq!(run.variants["loose"].as_str(), wanted);
    }
}

/// A click needs something to run, and a hover that is broken doesn't stop it.
#[tear_pbt::test]
fn a_click_is_about_the_click(linked: bool, broken: bool) {
    let mut doc = hovering();
    let design = &mut doc.nodes.get_mut("off").unwrap().design;
    if !linked {
        design.interactions.remove("click");
    }
    if broken {
        let hover = serde_json::from_value(change("gone")).unwrap();
        design.interactions.insert("hover".into(), hover);
    }
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&doc, &scene, "screen", &[click("loose"), Input::Leave]).unwrap();
    prop_assert_eq!(run.done, linked);
    let problem = (!linked).then_some(Problem::NoInteraction);
    prop_assert_eq!(&run.trace[0].problem, &problem);
    let run = play::run(&doc, &scene, "screen", &[Input::Hover("loose".into())]).unwrap();
    prop_assert_eq!(run.done, !broken);
}

/// Rows that push each other around never show two of them hovered, wherever the pointer goes.
#[tear_pbt::test]
fn one_row_is_hovered_at_a_time(places: Vec<u8>, tall: u8) {
    let mut doc = hovering();
    let height = 10. + f32::from(tall);
    doc.nodes.get_mut("glow").unwrap().height = height;
    let screen = doc.nodes.get_mut("screen").unwrap();
    screen.layout.direction = ink_model::Direction::Column;
    screen.children = ["loose", "row-2", "row-3"].map(String::from).to_vec();
    for id in ["row-2", "row-3"] {
        let mut row = doc.nodes["loose"].clone();
        row.id = id.into();
        doc.nodes.insert(id.into(), row);
    }
    for id in ["first", "second"] {
        doc.nodes.remove(id);
    }
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let mut session = Session::new("screen");
    let mut view: std::sync::Arc<View> = View::new(&doc, &scene, session.shot()).unwrap().into();
    for y in places.into_iter().take(12) {
        let point = Point {
            x: 10.,
            y: f32::from(y),
        };
        let stage = Stage {
            document: &doc,
            scene: &scene,
            view: &view,
        };
        let step = session.point(&stage, Some(point));
        prop_assert_eq!(step.problem, None);
        while session.shot() != *view.shot() {
            view = View::new(&doc, &scene, session.shot()).unwrap().into();
            let stage = Stage {
                document: &doc,
                scene: &scene,
                view: &view,
            };
            prop_assert_eq!(session.settle(&stage).problem, None);
        }
        prop_assert!(session.shot().looks.len() <= 1);
    }
}

/// An edit to what a hover shows is seen without moving the pointer.
#[tear_pbt::test]
fn a_hover_follows_edits(to: u8) {
    let mut doc = hovering();
    let mut session = Session::new("screen");
    let to = ["shine", "down", "glow"][usize::from(to % 3)];
    for (revision, shown) in ["glow", to].into_iter().enumerate() {
        doc.revision = revision as u64 + 1;
        let hover = serde_json::from_value(change(shown)).unwrap();
        let design = &mut doc.nodes.get_mut("off").unwrap().design;
        design.interactions.insert("hover".into(), hover);
        let scene = ink_scene::resolve(&doc);
        let mut first = true;
        for _ in 0..4 {
            let view = View::new(&doc, &scene, session.shot()).unwrap().into();
            let stage = Stage {
                document: &doc,
                scene: &scene,
                view: &view,
            };
            if first && revision == 0 {
                let point = Point { x: 10., y: 220. };
                session.point(&stage, Some(point));
            } else {
                session.settle(&stage);
            }
            first = false;
        }
        let looks = session.shot().looks;
        prop_assert_eq!(looks["loose"].shown().unwrap(), shown);
    }
}

/// On and Off can each get a hover variant, and one that was deleted can be made again.
#[tear_pbt::test]
fn every_variant_can_get_a_state(on_first: bool, again: bool) {
    let mut doc = switches(["Wifi", "Sound"], false);
    let ids = if on_first {
        ["on", "off"]
    } else {
        ["off", "on"]
    };
    for id in ids {
        prop_assert!(doc.can_add_state(id, "hover"));
        let commands = doc.add_state(id, "hover", &format!("{id}-over"), "set");
        doc = applied(doc, commands.unwrap());
        prop_assert!(doc.is_state(&format!("{id}-over")) && !doc.is_state(id));
    }
    prop_assert!(doc.unused_states("off", "hover").is_empty());
    if again {
        let gone = Command::Delete {
            id: "off-over".into(),
        };
        doc = applied(doc, vec![gone]);
        prop_assert!(doc.can_add_state("off", "hover") && !doc.can_add_state("on", "hover"));
        let commands = doc.add_state("off", "hover", "a-new-one", "set").unwrap();
        doc = applied(doc, commands);
    }
    let scene = ink_scene::resolve(&doc);
    let steps = [Input::Hover("loose".into()), click("loose")];
    let run = play::run(&doc, &scene, "screen", &steps).unwrap();
    let off = if again { "a-new-one" } else { "off-over" };
    prop_assert_eq!(run.trace[0].changed[0].component.as_str(), off);
    prop_assert_eq!(run.variants["loose"].as_str(), "on-over");
}

fn set(doc: &mut Document, id: &str, trigger: &str, entry: Value) {
    let design = &mut doc.nodes.get_mut(id).unwrap().design;
    let entry = serde_json::from_value(entry).unwrap();
    design.interactions.insert(trigger.into(), entry);
}

/// A card's hover variant decides how the switch in it looks, and never what it does, wherever the
/// switch is in it and whatever stale links the copy has.
#[tear_pbt::test]
fn a_hovered_card_does_what_it_does_at_rest(taps: u8, drawn: u8, wrapped: bool, stale: bool) {
    let mut doc = hovering();
    let commands = doc.add_state("card", "hover", "over", "cards").unwrap();
    doc = applied(doc, commands);
    let inner = doc.nodes["over"].children[0].clone();
    let drawn = ["off", "on", "glow", "shine"][usize::from(drawn % 4)];
    doc.nodes.get_mut(&inner).unwrap().master = Some(drawn.into());
    if stale {
        set(&mut doc, &inner, "click", change("down"));
    }
    if wrapped {
        let mut wrap = layer("wrap", Kind::Frame, [0., 0., 150., 60.]);
        wrap.children = vec![inner];
        doc.nodes.insert("wrap".into(), wrap);
        doc.nodes.get_mut("over").unwrap().children = vec!["wrap".into()];
    }
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let taps = usize::from(taps % 4);
    let mut inputs = vec![Input::Hover("first".into())];
    inputs.extend(std::iter::repeat_n(click("first/inner"), taps));
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    if taps > 0 {
        let hovered = if taps % 2 == 1 { "shine" } else { "glow" };
        prop_assert_eq!(run.variants["first/inner"].as_str(), hovered);
    }
    inputs.push(Input::Leave);
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    let wanted: BTreeMap<String, String> = (taps % 2 == 1)
        .then(|| ("first/inner".to_owned(), "on".to_owned()))
        .into_iter()
        .collect();
    prop_assert_eq!(run.variants, wanted);
}

/// A button that shrinks when pressed is still clicked, even over something that reacts to hover.
#[tear_pbt::test]
fn a_press_keeps_the_pointer(x: u8, broken: bool) {
    let mut doc = hovering();
    let commands = doc.add_state("card", "hover", "over", "cards").unwrap();
    doc = applied(doc, commands);
    for id in ["off", "on"] {
        let design = &mut doc.nodes.get_mut(id).unwrap().design;
        design.interactions.remove("hover");
    }
    if broken {
        set(&mut doc, "off", "press", change("gone"));
    }
    // The loose switch lies on the first card.
    doc.nodes.get_mut("loose").unwrap().y = 10.;
    let scene = ink_scene::resolve(&doc);
    let point = [1. + f32::from(x % 98), 30.];
    let run = play::run(
        &doc,
        &scene,
        "screen",
        &[Input::ClickAt(point), Input::Leave],
    )
    .unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(run.trace[0].layer.as_deref(), Some("loose"));
    prop_assert_eq!(run.variants["loose"].as_str(), "on");
}

/// Hovering a layer by name ends on that layer, also when the last one gives its room back.
#[tear_pbt::test]
fn a_hover_ends_on_its_layer(order: Vec<u8>, tall: u8) {
    let mut doc = hovering();
    doc.nodes.get_mut("glow").unwrap().height = 10. + f32::from(tall);
    let rows = ["loose", "row-2", "row-3"];
    for id in &rows[1..] {
        let mut row = doc.nodes["loose"].clone();
        row.id = (*id).into();
        doc.nodes.insert(row.id.clone(), row);
    }
    let screen = doc.nodes.get_mut("screen").unwrap();
    screen.layout.direction = ink_model::Direction::Column;
    screen.children = rows.map(String::from).to_vec();
    doc.nodes.remove("first");
    doc.nodes.remove("second");
    let scene = ink_scene::resolve(&doc);
    let order: Vec<_> = order
        .iter()
        .map(|at| rows[usize::from(at % 3)])
        .take(8)
        .collect();
    let inputs: Vec<_> = order.iter().map(|id| Input::Hover((*id).into())).collect();
    let run = play::run(&doc, &scene, "screen", &inputs).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    let wanted: BTreeMap<_, _> = order
        .last()
        .map(|id| ((*id).to_owned(), "glow".to_owned()))
        .into_iter()
        .collect();
    prop_assert_eq!(run.variants, wanted);
}

/// A state goes with the properties that are about states, whatever else is called Default, and
/// with a component that is an instance of another one.
#[tear_pbt::test]
fn a_state_has_its_own_property(sized: bool, built: bool, muted: bool) {
    let mut doc = switches(["Wifi", "Sound"], false);
    doc.design.families.clear();
    let mut id = "off";
    if built {
        id = "named";
        let mut named = layer("named", Kind::Instance, [900., 400., 100., 40.]);
        named.component = true;
        named.master = Some("off".into());
        doc.nodes.insert("named".into(), named);
        doc.roots.push("named".into());
        doc.nodes.get_mut("loose").unwrap().master = Some("named".into());
        let patch = json!({"design": {"interactions": {"click": change("off-knob")}}});
        let command = Command::Update {
            id: "named".into(),
            patch: patch.as_object().unwrap().clone(),
        };
        doc = applied(doc, vec![command]);
    }
    if sized {
        let family = VariantFamily {
            name: "Set".into(),
            properties: vec![VariantProperty {
                name: "Size".into(),
                values: vec!["Default".into(), "Small".into()],
            }],
            variants: [(id, "Default"), ("on", "Small")]
                .map(|(id, size)| {
                    let choice = [("Size".to_owned(), size.to_owned())].into();
                    (id.to_owned(), choice)
                })
                .into(),
        };
        doc.design.families.insert("set".into(), family);
    }
    let commands = doc.add_state(id, "hover", "over", "set").unwrap();
    doc = applied(doc, commands);
    let family = &doc.design.families["set"];
    prop_assert_eq!(family.variants["over"]["State"].as_str(), "Hover");
    let size = family.variants["over"].get("Size").map(String::as_str);
    prop_assert_eq!(size, sized.then_some("Default"));
    prop_assert!(doc.unused_states(id, "hover").is_empty());
    // The copy follows what the component does from now on.
    let entry = if muted {
        Value::Null
    } else {
        json!({"actions": [{"type": "go", "to": "screen"}]})
    };
    let patch = json!({"design": {"interactions": {"click": entry}}});
    let command = Command::Update {
        id: id.into(),
        patch: patch.as_object().unwrap().clone(),
    };
    doc = applied(doc, vec![command]);
    let held = Look {
        lasting: None,
        held: Some("over".into()),
    };
    let staged = doc
        .staged("screen", &[("loose".to_owned(), held)].into())
        .unwrap();
    prop_assert_eq!(staged.instances["loose"].shown().unwrap(), "over");
    let targets = staged.nodes["loose"].targets();
    let click = targets.iter().find(|target| target.trigger == "click");
    let wanted = (!muted).then_some("screen");
    prop_assert_eq!(click.map(|target| target.to.as_str()), wanted);
}

/// Layers inside a hovered card only have the links they have at rest, however deep they are.
#[tear_pbt::test]
fn links_in_a_hovered_card_are_the_resting_ones(removed: bool, drawn: u8) {
    let mut doc = hovering();
    set(&mut doc, "off-knob", "click", change("on"));
    let mut title = layer("title", Kind::Rectangle, [115., 0., 40., 60.]);
    title.fill = solid("#ff0000");
    doc.nodes.insert("title".into(), title);
    doc.nodes
        .get_mut("card")
        .unwrap()
        .children
        .push("title".into());
    let link = json!({"actions": [{"type": "go", "to": "off"}]});
    set(&mut doc, "title", "click", link);
    let commands = doc.add_state("card", "hover", "over", "cards").unwrap();
    doc = applied(doc, commands);
    let inner = doc.nodes["over"].children[0].clone();
    let drawn = ["off", "on", "glow", "shine"][usize::from(drawn % 4)];
    doc.nodes.get_mut(&inner).unwrap().master = Some(drawn.into());
    if removed {
        let design = &mut doc.nodes.get_mut("title").unwrap().design;
        design.interactions.clear();
    }
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&doc, &scene, "screen", &[click("first/title")]).unwrap();
    prop_assert_eq!(run.done, !removed, "{:?}", run.trace);
    let held = Look {
        lasting: None,
        held: Some("over".into()),
    };
    let staged = doc
        .staged("screen", &[("first".to_owned(), held)].into())
        .unwrap();
    let knob = &staged.nodes["first/inner/off-knob"];
    prop_assert_eq!(knob.targets()[0].to.as_str(), "on");
    let steps = [click("first/inner/off-knob"), Input::Leave];
    let run = play::run(&doc, &scene, "screen", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(run.variants["first/inner"].as_str(), "on");
}

/// A link on the variant that shows while a button is held runs when it is let go.
#[tear_pbt::test]
fn a_pressed_variant_can_have_its_own_link(resting: bool) {
    let mut doc = hovering();
    set(&mut doc, "down", "click", change("shine"));
    if !resting {
        let design = &mut doc.nodes.get_mut("off").unwrap().design;
        design.interactions.remove("click");
    }
    let scene = ink_scene::resolve(&doc);
    let steps = [Input::Press("loose".into()), Input::Release, Input::Leave];
    let run = play::run(&doc, &scene, "screen", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(run.variants["loose"].as_str(), "shine");
}

/// What only the last step hovers doesn't keep the next one from its layer.
#[tear_pbt::test]
fn a_menu_gives_way_to_the_next_step(tall: u8, hover: bool) {
    let mut doc = hovering();
    // The hover variant of the first card hangs over the loose switch.
    let commands = doc.add_state("card", "hover", "over", "cards").unwrap();
    doc = applied(doc, commands);
    let over = doc.nodes.get_mut("over").unwrap();
    over.height = 250. + f32::from(tall);
    over.fill = solid("#00ff00");
    let children = &mut doc.nodes.get_mut("screen").unwrap().children;
    children.retain(|id| id != "second" && id != "first");
    children.push("first".into());
    doc.nodes.remove("second");
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let next = if hover {
        Input::Hover("loose".into())
    } else {
        click("loose")
    };
    let steps = [Input::Hover("first".into()), next];
    let run = play::run(&doc, &scene, "screen", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert!(run.variants.contains_key("loose") && !run.variants.contains_key("first"));
}

fn prototype(doc: &mut Document, id: &str, settings: Value) {
    let settings = serde_json::from_value::<BTreeMap<String, Value>>(settings).unwrap();
    let node = doc.nodes.get_mut(id).unwrap();
    node.design.prototype.extend(settings);
}

/// A screen with a button that opens a menu, something behind the menu, and a dialog.
fn sheets(open: Value) -> Document {
    let mut screen = layer("home", Kind::Frame, [0., 0., 300., 400.]);
    screen.children = ["more", "row"].map(String::from).to_vec();
    let mut nodes = vec![screen];
    for (id, y) in [("more", 20.), ("row", 200.)] {
        let mut node = layer(id, Kind::Rectangle, [20., y, 100., 40.]);
        node.fill = solid("#112233");
        nodes.push(node);
    }
    for (id, x) in [("menu", 500.), ("dialog", 900.), ("other", 1400.)] {
        let mut node = layer(id, Kind::Frame, [x, 0., 160., 120.]);
        node.fill = solid("#ffffff");
        node.children = vec![format!("{id}-close")];
        let mut close = layer(
            &format!("{id}-close"),
            Kind::Rectangle,
            [10., 10., 40., 20.],
        );
        close.fill = solid("#445566");
        nodes.extend([node, close]);
    }
    let mut doc = document(nodes, &["home", "menu", "dialog", "other"]);
    set(&mut doc, "more", "click", json!({"actions": [open]}));
    set(
        &mut doc,
        "row",
        "click",
        json!({"actions": [{"type": "go", "to": "other"}]}),
    );
    for id in ["menu-close", "dialog-close", "other-close"] {
        set(
            &mut doc,
            id,
            "click",
            json!({"actions": [{"type": "close"}]}),
        );
    }
    doc.validate().unwrap();
    doc
}

/// A frame on top decides who gets a click outside it, and it closes the way it says.
#[tear_pbt::test]
fn a_click_outside_follows_the_frame_on_top(toggle: bool, dim: bool, stays: bool, inside: bool) {
    let kind = if toggle { "toggle" } else { "open" };
    let dismiss = if stays { "never" } else { "outside" };
    // At the bottom right, away from the button and the row.
    let open = json!({"type": kind, "to": "menu", "place": "bottom_right", "dim": dim,
        "dismiss": dismiss});
    let doc = sheets(open);
    let scene = ink_scene::resolve(&doc);
    let play = |steps: &[Input]| play::run(&doc, &scene, "home", steps).unwrap();
    let opened = play(&[click("more")]);
    prop_assert!(opened.done && opened.open == ["menu"], "{:?}", opened.trace);
    if inside {
        let closed = play(&[click("more"), click("menu-close")]);
        prop_assert!(closed.done && closed.open.is_empty());
        let nothing = play(&[click("menu-close")]);
        prop_assert!(!nothing.done);
        return;
    }
    let row = [70., 220.];
    let run = play(&[click("more"), Input::ClickAt(row)]);
    match (stays, dim) {
        (false, _) => prop_assert!(run.done && run.open.is_empty() && run.screen == "home"),
        (true, true) => prop_assert!(!run.done && run.open == ["menu"]),
        (true, false) => prop_assert!(run.done && run.open.is_empty() && run.screen == "other"),
    }
    // The button that opened a menu closes it, and the click does no more than that.
    let run = play(&[click("more"), Input::ClickAt([70., 40.])]);
    let left = match (stays, dim, toggle) {
        (false, ..) | (true, false, true) => 0,
        _ => 1,
    };
    prop_assert_eq!(run.open.len(), left);
    let run = play(&[click("more"), click("row")]);
    let covered = run.trace[1].problem.as_ref();
    prop_assert_eq!(
        matches!(covered, Some(Problem::Covered { by, .. }) if by == "menu"),
        !stays || dim
    );
}

/// A frame next to a layer stays on the screen, and on the side with room.
#[tear_pbt::test]
fn a_menu_is_beside_its_button(x: u8, y: u8, side: u8, align: u8, wide: u8) {
    let side = ["left", "right", "top", "bottom"][usize::from(side % 4)];
    let align = ["start", "center", "end"][usize::from(align % 3)];
    let mut doc = sheets(json!({"type": "open", "to": "menu",
        "place": {"beside": {"side": side, "align": align, "gap": 6}}}));
    let more = doc.nodes.get_mut("more").unwrap();
    (more.x, more.y) = (f32::from(x) * 0.7, f32::from(y) * 1.4);
    let menu = doc.nodes.get_mut("menu").unwrap();
    menu.width = 20. + f32::from(wide);
    let (width, height) = (menu.width, menu.height);
    let button = [f32::from(x) * 0.7, f32::from(y) * 1.4, 100., 40.];
    doc.nodes.remove("row");
    doc.nodes.get_mut("home").unwrap().children.pop();
    let scene = ink_scene::resolve(&doc);
    let view = shown(&doc, &scene, &[click("more")]);
    let at = view.bounds("menu").unwrap();
    prop_assert!(at.x >= -0.01 && at.x + width <= 300.01);
    prop_assert!(at.y >= -0.01 && at.y + height <= 400.01);
    let apart = |a: [f32; 4], b: [f32; 4]| {
        a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1]
    };
    let space = match side {
        "left" | "right" => button[0].max(300. - button[0] - 100.) >= width + 6.,
        _ => button[1].max(400. - button[1] - 40.) >= height + 6.,
    };
    if space {
        prop_assert!(apart(button, [at.x, at.y, width, height]));
    }
}

/// The view after some steps, made the way a window does it.
fn shown(doc: &Document, scene: &ink_scene::Scene, steps: &[Input]) -> std::sync::Arc<View> {
    let mut session = Session::new("home");
    let mut view: std::sync::Arc<View> = View::new(doc, scene, session.shot()).unwrap().into();
    for step in steps {
        let Input::Click(id) = step else {
            panic!("only clicks")
        };
        let area = view.bounds(id).unwrap();
        let point = Point {
            x: area.x + area.width / 2.,
            y: area.y + area.height / 2.,
        };
        for release in [false, true] {
            let stage = Stage {
                document: doc,
                scene,
                view: &view,
            };
            if release {
                session.release(&stage, point);
            } else {
                session.press(&stage, point);
            }
            while session.shot() != *view.shot() {
                view = View::new(doc, scene, session.shot()).unwrap().into();
                let stage = Stage {
                    document: doc,
                    scene,
                    view: &view,
                };
                session.settle(&stage);
            }
        }
    }
    view
}

/// Rows below the fold are reached by scrolling, and a bar that stays in place covers them.
#[tear_pbt::test]
fn a_long_screen_scrolls_under_its_bar(row: u8, sticky: bool, height: u8) {
    let height = 200. + f32::from(height);
    let mut screen = layer("home", Kind::Frame, [0., 0., 300., height]);
    let mut nodes = vec![];
    for at in 0..20 {
        let mut node = layer(
            &format!("row-{at}"),
            Kind::Rectangle,
            [0., 60. + 50. * at as f32, 300., 40.],
        );
        node.fill = solid("#223344");
        screen.children.push(node.id.clone());
        nodes.push(node);
    }
    let mut bar = layer("bar", Kind::Rectangle, [0., 0., 300., 50.]);
    bar.fill = solid("#ffffff");
    screen.children.insert(0, "bar".into());
    nodes.extend([bar, screen]);
    let mut doc = document(nodes, &["home"]);
    prototype(&mut doc, "home", json!({"scroll": "vertical"}));
    let pin = if sticky { "sticky" } else { "fixed" };
    prototype(&mut doc, "bar", json!({"pin": pin}));
    for at in 0..20 {
        set(
            &mut doc,
            &format!("row-{at}"),
            "click",
            json!({"actions": [{"type": "back"}]}),
        );
    }
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let id = format!("row-{}", row % 20);
    let top = 60. + 50. * f32::from(row % 20);
    let run = play::run(&doc, &scene, "home", &[click(&id)]).unwrap();
    let hidden = top >= height;
    let frame = "home".to_owned();
    prop_assert_eq!(
        run.trace[0].problem == Some(Problem::NeedsScroll { frame }),
        hidden,
        "{:?}",
        run.trace
    );
    let steps = [Input::Scroll(id.clone()), click(&id)];
    let run = play::run(&doc, &scene, "home", &steps).unwrap();
    // Going back needs an earlier screen, so this is what a click that arrives says.
    prop_assert_eq!(&run.trace[1].problem, &Some(Problem::NothingBefore));
    // Nothing moves past its end, and the bar never does.
    let by = Input::ScrollBy {
        layer: "home".into(),
        by: [0., 100_000.],
    };
    let run = play::run(&doc, &scene, "home", &[by.clone(), by]).unwrap();
    prop_assert_eq!(&run.trace[1].problem, &Some(Problem::NothingToScroll));
    let shot = Shot {
        screen: "home".into(),
        scroll: [("home".to_owned(), [0., 100_000.])].into(),
        ..Shot::default()
    };
    let view = View::new(&doc, &scene, shot).unwrap();
    prop_assert_eq!(view.bounds("bar").unwrap().y, 0.);
    let last = view.bounds("row-19").unwrap();
    prop_assert!((last.y + last.height - height).abs() < 0.01);
}

/// An authored fold caps the visible height. The screen keeps its full size.
#[tear_pbt::test]
fn a_fold_respects_a_smaller_window(fold: u8, window: u8) {
    let fold = 100. + f32::from(fold);
    let height = 100. + f32::from(window);
    let screen = layer("home", Kind::Frame, [0., 0., 300., 800.]);
    let mut doc = document(vec![screen], &["home"]);
    prototype(
        &mut doc,
        "home",
        json!({"scroll": "vertical", "fold": fold}),
    );
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let shot = Shot {
        screen: "home".into(),
        room: Some(play::Room {
            width: None,
            height,
        }),
        scroll: [("home".to_owned(), [0., 900.])].into(),
        ..Shot::default()
    };
    let view = View::new(&doc, &scene, shot).unwrap();
    let visible = fold.min(height);
    let range = 800. - visible;
    prop_assert_eq!(view.slide().height, visible);
    prop_assert_eq!(view.vertical_scroll(), Some((range, range)));
    prop_assert_eq!(doc.nodes["home"].height, 800.);
}

/// A screen with auto layout follows the width of the player, and one that is placed by hand
/// stays as it is drawn.
#[tear_pbt::test]
fn a_screen_bends_when_it_can(bends: bool, width: u8, room: u8) {
    let mut screen = layer("home", Kind::Frame, [0., 0., 300., 300.]);
    screen.children = vec!["card".into()];
    let mut card = layer("card", Kind::Rectangle, [0., 0., 200., 280.]);
    card.fill = solid("#112233");
    if bends {
        screen.layout.direction = ink_model::Direction::Column;
        card.width_mode = Sizing::Fill;
    }
    let doc = document(vec![screen, card], &["home"]);
    let scene = ink_scene::resolve(&doc);
    let (width, height) = (100. + f32::from(width), 40. + f32::from(room));
    let shot = Shot {
        screen: "home".into(),
        room: Some(play::Room {
            width: Some(width),
            height,
        }),
        ..Shot::default()
    };
    let view = View::new(&doc, &scene, shot).unwrap();
    let wide = if bends { width } else { 200. };
    prop_assert!((view.bounds("card").unwrap().width - wide).abs() < 0.01);
    prop_assert_eq!(view.slide().width, if bends { width } else { 300. });
    prop_assert_eq!(view.slide().height, height.min(300.));
}

/// A form: an email, a checkbox, a plan and a button that only works when all of it is there.
fn form() -> Document {
    let mut doc = switches(["Wifi", "Sound"], false);
    let screen = doc.nodes.get_mut("screen").unwrap();
    screen
        .children
        .extend(["email", "error", "send", "echo"].map(String::from));
    let mut nodes = vec![];
    for (id, kind, y) in [
        ("email", Kind::Text, 260.),
        ("error", Kind::Text, 290.),
        ("send", Kind::Rectangle, 320.),
        ("echo", Kind::Text, 370.),
    ] {
        let mut node = layer(id, kind, [0., y, 200., 24.]);
        node.text = format!("{id} text");
        node.fill = solid("#112233");
        nodes.push(node);
    }
    for node in nodes {
        doc.nodes.insert(node.id.clone(), node);
    }
    let sent = layer("sent", Kind::Frame, [800., 0., 100., 100.]);
    doc.nodes.insert("sent".into(), sent);
    doc.roots.push("sent".into());
    prototype(
        &mut doc,
        "screen",
        json!({"values": {"email": "", "agree": false, "tries": 0}}),
    );
    prototype(&mut doc, "email", json!({"input": {"value": "email"}}));
    prototype(&mut doc, "echo", json!({"shows": {"value": "tries"}}));
    prototype(
        &mut doc,
        "error",
        json!({"visible": {"tests": [
            {"value": "tries", "is": "more", "than": 0},
            {"value": "email", "is": "contains", "than": "@"},
        ]}}),
    );
    prototype(
        &mut doc,
        "loose",
        json!({"tie": {"tests": [
        {"value": "agree", "is": "equal", "than": true},
    ], "property": "State", "on": "On", "off": "Off"}}),
    );
    set(
        &mut doc,
        "send",
        "click",
        json!({"actions": [
            {"type": "set", "value": "tries", "add": 1},
            {"type": "when", "tests": [
                {"value": "agree", "is": "equal", "than": true},
                {"value": "email", "is": "at_least", "than": 5, "length": true},
            ], "then": [{"type": "go", "to": "sent"}]},
        ]}),
    );
    doc.validate().unwrap();
    doc
}

/// What someone types and checks decides what shows and where a button leads.
#[tear_pbt::test]
fn a_form_follows_its_values(text: String, checks: u8, sends: u8) {
    let doc = form();
    for (id, node) in &doc.nodes {
        // An author can write all of it.
        let node = serde_json::to_value(&node.design).unwrap();
        let command = Command::Update {
            id: id.clone(),
            patch:
                json!({"design": {"prototype": node.get("prototype").cloned().unwrap_or(json!({})),
                "interactions": node.get("interactions").cloned().unwrap_or(json!({}))}})
                .as_object()
                .unwrap()
                .clone(),
        };
        prop_assert_eq!(check_command(&document(vec![], &[]), &command), Ok(()));
    }
    let scene = ink_scene::resolve(&doc);
    let mut steps = vec![Input::Fill {
        layer: "email".into(),
        text: text.clone(),
    }];
    let checks = checks % 3;
    steps.extend(std::iter::repeat_n(click("loose"), usize::from(checks)));
    steps.push(Input::Leave);
    let agree = checks % 2 == 1;
    let long = text.chars().count() >= 5;
    let mut tries = 0;
    for _ in 0..=sends % 3 {
        steps.push(click("send"));
        tries += 1;
        if agree && long {
            break;
        }
    }
    let run = play::run(&doc, &scene, "screen", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(
        run.screen.as_str(),
        if agree && long { "sent" } else { "screen" }
    );
    let own = &run.values["screen"];
    prop_assert_eq!(&own["email"], &ink_model::Scalar::Text(text.clone()));
    prop_assert_eq!(&own["agree"], &ink_model::Scalar::Flag(agree));
    prop_assert_eq!(&own["tries"], &ink_model::Scalar::Number(f64::from(tries)));
    let values = own
        .iter()
        .map(|(name, value)| (("screen".to_owned(), name.clone()), value.clone()));
    let shot = Shot {
        screen: "screen".into(),
        values: values.collect(),
        ..Shot::default()
    };
    let view = View::new(&doc, &scene, shot).unwrap();
    let typed = if text.is_empty() { "email text" } else { &text };
    prop_assert_eq!(view.node("email").unwrap().text.as_str(), typed);
    prop_assert_eq!(
        view.node("echo").unwrap().text.as_str(),
        tries.to_string().as_str()
    );
    prop_assert_eq!(view.node("error").unwrap().visible, text.contains('@'));
    prop_assert_eq!(view.node("loose/on-label").is_some(), agree);
}

/// Text expressions follow the current values without rewriting the design or evaluating user text.
#[tear_pbt::test]
fn a_total_follows_count(count: u8, discount: u8) {
    let mut screen = layer("home", Kind::Frame, [0., 0., 400., 400.]);
    screen.children.push("total".into());
    let mut total = layer("total", Kind::Text, [0., 0., 400., 100.]);
    let template = "{label} {48 * (count + 1) - discount} {2 / 3} {unknown} {count / 0} {1+}";
    total.text = template.into();
    let mut doc = document(vec![screen, total], &["home"]);
    prototype(
        &mut doc,
        "home",
        json!({
            "values": {"count": 0, "discount": discount, "label": "Cost {count}"}
        }),
    );
    doc.validate().unwrap();
    let scene = ink_scene::resolve(&doc);
    let shot = Shot {
        screen: "home".into(),
        values: [(
            ("home".into(), "count".into()),
            ink_model::Scalar::Text(count.to_string()),
        )]
        .into(),
        ..Shot::default()
    };
    let view = View::new(&doc, &scene, shot).unwrap();
    let cost = 48 * (i32::from(count) + 1) - i32::from(discount);
    let expected = format!("Cost {{count}} {cost} 0.67 {{unknown}} {{count / 0}} {{1+}}");
    prop_assert_eq!(&view.node("total").unwrap().text, &expected);
    prop_assert_eq!(doc.nodes["total"].text.as_str(), template);
}

/// Enter, leave, keys and delays run when they should and once.
#[tear_pbt::test]
fn moments_run_once(wait: u8, moves: u8, key: bool) {
    let count = |value: &str| json!({"actions": [{"type": "set", "value": value, "add": 1}]});
    let mut screen = layer("home", Kind::Frame, [0., 0., 300., 300.]);
    screen.children = vec!["box".into()];
    let mut inner = layer("box", Kind::Rectangle, [20., 20., 100., 100.]);
    inner.fill = solid("#112233");
    let mut doc = document(vec![screen, inner], &["home"]);
    prototype(
        &mut doc,
        "home",
        json!({"values": {"in": 0, "out": 0, "late": 0, "keys": 0}}),
    );
    set(&mut doc, "box", "enter", count("in"));
    set(&mut doc, "box", "leave", count("out"));
    set(&mut doc, "home", "key:Enter", count("keys"));
    let mut late = count("late");
    late["after_ms"] = json!(100);
    set(&mut doc, "home", "delay", late);
    let scene = ink_scene::resolve(&doc);
    let moves = moves % 4;
    let mut steps = vec![Input::Wait(f32::from(wait)), Input::Wait(f32::from(wait))];
    for _ in 0..moves {
        steps.extend([Input::MoveTo([70., 70.]), Input::MoveTo([80., 80.])]);
        steps.push(Input::Leave);
    }
    if key {
        steps.push(Input::Key("Enter".into()));
    }
    let run = play::run(&doc, &scene, "home", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    let number = |name: &str| run.values["home"][name].clone();
    let is = |count: u8| ink_model::Scalar::Number(f64::from(count));
    prop_assert_eq!(number("in"), is(moves));
    prop_assert_eq!(number("out"), is(moves));
    prop_assert_eq!(number("late"), is(u8::from(u16::from(wait) * 2 >= 100)));
    prop_assert_eq!(number("keys"), is(u8::from(key)));
    let other = play::run(&doc, &scene, "home", &[Input::Key("k".into())]).unwrap();
    prop_assert_eq!(&other.trace[0].problem, &Some(Problem::NoInteraction));
}

/// Delays that start each other stop a run instead of holding it up.
#[tear_pbt::test]
fn endless_delays_end_a_run(ms: u8) {
    let mut doc = hovering();
    for (id, to) in [("off", "on"), ("on", "off")] {
        let mut entry = change(to);
        entry["after_ms"] = json!(ms);
        set(&mut doc, id, "delay", entry);
    }
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&doc, &scene, "screen", &[Input::Wait(60_000.)]).unwrap();
    prop_assert_eq!(&run.trace[0].problem, &Some(Problem::Restless));
    let run = play::run(&doc, &scene, "screen", &[Input::Wait(5.)]).unwrap();
    prop_assert!(run.done && run.variants.is_empty());
}

/// A component keeps its values, its typing and what follows them while a hover variant shows.
#[tear_pbt::test]
fn a_hovered_component_keeps_its_values(adds: u8, nested: bool, odd: u8) {
    let mut doc = switches(["Wifi", "Sound"], false);
    let commands = doc.add_state("off", "hover", "over", "set").unwrap();
    doc = applied(doc, commands);
    // The variant was made before any of this.
    prototype(
        &mut doc,
        "off",
        json!({"values": {"count": ""}, "input": {"value": "count"}}),
    );
    prototype(&mut doc, "off-label", json!({"shows": {"value": "count"}}));
    set(
        &mut doc,
        "off",
        "click",
        json!({"actions": [{"type": "set", "value": "count", "add": 1}]}),
    );
    if nested {
        let commands = doc
            .add_state("card", "hover", "card-over", "cards")
            .unwrap();
        doc = applied(doc, commands);
    }
    let path = if nested { "first/inner" } else { "loose" };
    let scene = ink_scene::resolve(&doc);
    let (text, first) = [("nan", 0), ("inf", 0), ("4", 4), ("", 0)][usize::from(odd % 4)];
    let mut steps = vec![Input::Hover(path.into())];
    steps.push(Input::Fill {
        layer: path.into(),
        text: text.into(),
    });
    let adds = adds % 4;
    steps.extend(std::iter::repeat_n(click(path), usize::from(adds)));
    let run = play::run(&doc, &scene, "screen", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    let wanted = match adds {
        0 => ink_model::Scalar::Text(text.into()),
        adds => ink_model::Scalar::Number(f64::from(first + i32::from(adds))),
    };
    prop_assert_eq!(&run.values[path]["count"], &wanted);
}

/// What the pointer opens and closes by coming and going does so once.
#[tear_pbt::test]
fn a_frame_opened_on_enter_stays(dim: bool, never: bool, x: u8) {
    let dismiss = if never { "never" } else { "outside" };
    let mut doc = sheets(json!({"type": "back"}));
    let open = json!({"type": "open", "to": "menu", "dim": dim, "dismiss": dismiss,
        "place": "bottom_right"});
    set(&mut doc, "more", "enter", json!({"actions": [open]}));
    set(
        &mut doc,
        "more",
        "leave",
        json!({"actions": [{"type": "close"}]}),
    );
    let scene = ink_scene::resolve(&doc);
    let at = Input::MoveTo([21. + f32::from(x % 98), 40.]);
    let run = play::run(&doc, &scene, "home", &[at.clone(), at.clone()]).unwrap();
    prop_assert!(run.done && run.open == ["menu"], "{:?}", run.trace);
    let run = play::run(&doc, &scene, "home", &[at, Input::Leave]).unwrap();
    prop_assert!(run.done && run.open.is_empty(), "{:?}", run.trace);
}

/// A click outside leaves a frame open that only its own buttons close.
#[tear_pbt::test]
fn a_toast_outlives_the_menu(under: bool) {
    let toast = json!({"type": "open", "to": "dialog", "dismiss": "never", "place": "bottom"});
    let menu = json!({"type": "open", "to": "menu", "place": "top_right"});
    let mut doc = sheets(json!({"type": "back"}));
    let actions = if under { [toast, menu] } else { [menu, toast] };
    set(&mut doc, "more", "click", json!({"actions": actions}));
    let scene = ink_scene::resolve(&doc);
    let steps = [click("more"), Input::ClickAt([30., 180.])];
    let run = play::run(&doc, &scene, "home", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(&run.open, &["dialog"]);
}

/// A dialog uses the values of the screen it is on, and other screens the ones that were set.
#[tear_pbt::test]
fn values_come_from_the_screen_in_use(first: bool) {
    let mut doc = sheets(json!({"type": "open", "to": "dialog"}));
    for id in ["home", "other"] {
        prototype(&mut doc, id, json!({"values": {"count": 0}}));
    }
    if first {
        doc.roots.reverse();
    }
    let add = json!({"actions": [{"type": "set", "value": "count", "add": 1}]});
    set(&mut doc, "dialog-close", "click", add);
    prototype(&mut doc, "menu", json!({"start": {"name": "Menu"}}));
    let scene = ink_scene::resolve(&doc);
    let steps = [click("more"), click("dialog-close")];
    let run = play::run(&doc, &scene, "home", &steps).unwrap();
    prop_assert!(run.done, "{:?}", run.trace);
    prop_assert_eq!(&run.values["home"]["count"], &ink_model::Scalar::Number(1.));
    prop_assert!(!run.values.contains_key("other"));
    // A frame that is part of the screen can't be on top of it as well.
    let mut doc = sheets(json!({"type": "open", "to": "part"}));
    doc.nodes.insert(
        "part".into(),
        layer("part", Kind::Frame, [0., 300., 50., 50.]),
    );
    doc.nodes
        .get_mut("home")
        .unwrap()
        .children
        .push("part".into());
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&doc, &scene, "home", &[click("more")]).unwrap();
    let to = "part".to_owned();
    prop_assert_eq!(&run.trace[0].problem, &Some(Problem::AlreadyShown { to }));
}
