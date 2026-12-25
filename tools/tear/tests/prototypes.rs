use ink_engine::Engine;
use ink_model::{
    Batch, Command, ComponentSlot, Document, Interactions, Kind, Looks, Node, Point, Replacement,
    Sizing, VariantFamily, VariantProperty, check_command,
};
use ink_scene::play::{self, Input, Problem, Shot, View};
use serde_json::{Value, json};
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
        looks: Looks::new(),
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
    let looks = Looks::from([(path.to_owned(), "on".to_owned())]);
    let staged = doc.staged("screen", &looks).unwrap();
    prop_assert_eq!(staged.instances[path].as_str(), "on");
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
    let wanted: Looks = paths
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
    let staged = doc.staged("screen", &run.variants).unwrap();
    prop_assert_eq!(&staged.nodes["use/on-label"].text, &word);
    prop_assert_eq!(&staged.nodes["first/inner/given"].text, &word);
}
