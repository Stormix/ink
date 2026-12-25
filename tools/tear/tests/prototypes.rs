use ink_engine::Engine;
use ink_model::{
    Batch, Command, ComponentSlot, Document, Interactions, Kind, Node, Point, Replacement,
    check_command,
};
use ink_scene::play::{self, Input, Problem};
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
    let scene = ink_scene::resolve(&covered(cover));
    let run = play::run(&scene, "cart", &[Input::Click("pay".into()), Input::Back]).unwrap();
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
    let run = play::run(&scene, "cart", &[Input::ClickAt([100., 100.])]).unwrap();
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
        let run = play::run(&scene, "cart", &[Input::Click(id.into())]).unwrap();
        prop_assert!(run.done);
        prop_assert_eq!(run.trace[0].layer.as_deref(), Some(id));
        prop_assert_eq!(run.screen.as_str(), to);
    }
    link(doc.nodes.get_mut("pay").unwrap(), "hidden");
    let scene = ink_scene::resolve(&doc);
    let run = play::run(&scene, "cart", &[Input::Click("pay".into())]).unwrap();
    let to = "hidden".to_owned();
    prop_assert_eq!(&run.trace[0].problem, &Some(Problem::HiddenScreen { to }));
    prop_assert!(play::run(&scene, "hidden", &[]).is_err());
}
