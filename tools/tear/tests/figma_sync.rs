//! Layers sent by the Ink plugin in Figma.

use ink_engine::Engine;
use ink_model::{Batch, Command, Direction, Document, Kind, Node, Page, Patch, Sizing};
use ink_pen::figma::{
    full::{self, Given, Same},
    live::{self, Auto},
    merge::{self, About, Plan},
    outgoing::{self, Done, FromInk, Offer, Scope},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use tear_pbt::prelude::*;

fn layer(id: &str, kind: &str, at: [f64; 2], size: [f64; 2], more: Value) -> Value {
    let mut layer = json!({
        "id": id, "name": id, "type": kind,
        "absoluteTransform": [[1, 0, at[0]], [0, 1, at[1]]],
        "width": size[0], "height": size[1],
    });
    let fields = layer.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    layer
}

fn sync(layers: Value) -> Result<(Document, Vec<String>), String> {
    let sent = send(layers, None)?;
    Ok((sent.document, sent.notes))
}

fn send(layers: Value, order: Option<Vec<Value>>) -> Result<live::Sent, String> {
    sync_of(&json!({"layers": layers, "order": order}))
}

fn sync_of(more: &Value) -> Result<live::Sent, String> {
    let mut sent = json!({
        "version": live::VERSION, "file": "Site", "fileId": "a1", "page": "Home", "pageId": "0:1",
    });
    let fields = sent.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    live::import(sent.to_string().as_bytes())
}

fn node<'a>(document: &'a Document, id: &str) -> &'a Node {
    &document.nodes[id]
}

/// Figma reports where layers are on the page. Ink needs them within their parent, and a group
/// has to start at its content.
#[tear_pbt::test]
fn layers_stay_where_figma_had_them(
    frame: (i16, i16),
    inside: (i8, i8),
    sizes: [(u8, u8); 2],
    apart: (u8, u8),
) {
    let (x, y) = (f64::from(frame.0), f64::from(frame.1));
    let first = [x + f64::from(inside.0), y + f64::from(inside.1)];
    let second = [first[0] + f64::from(apart.0), first[1] + f64::from(apart.1)];
    let size = |(w, h): (u8, u8)| [f64::from(w) + 1., f64::from(h) + 1.];
    let [a, b] = sizes.map(size);
    let whole = [
        (first[0] + a[0]).max(second[0] + b[0]) - first[0],
        (first[1] + a[1]).max(second[1] + b[1]) - first[1],
    ];
    let group = layer(
        "2:1",
        "GROUP",
        first,
        whole,
        json!({"children": [
            layer("2:2", "RECTANGLE", first, a, json!({})),
            layer("2:3", "ELLIPSE", second, b, json!({})),
        ]}),
    );
    let layers = json!([layer(
        "1:1",
        "FRAME",
        [x, y],
        [400., 400.],
        json!({"children": [group]})
    )]);
    let (document, notes) = sync(layers.clone()).unwrap();

    prop_assert!(notes.is_empty());
    let mut at = [0., 0.];
    for id in ["fig-1-1", "fig-2-1", "fig-2-3"] {
        at[0] += node(&document, id).x;
        at[1] += node(&document, id).y;
    }
    prop_assert_eq!(at.map(f64::from), second);
    prop_assert_eq!(node(&document, "fig-2-1").kind, Kind::Group);
    prop_assert_eq!(sync(layers).unwrap().0.nodes, document.nodes);
}

#[test]
fn wrapping_rows_and_limits_are_kept() {
    let child = layer(
        "1:2",
        "RECTANGLE",
        [10., 10.],
        [50., 20.],
        json!({
            "layoutSizingHorizontal": "FILL", "layoutSizingVertical": "FIXED", "minWidth": 40, "maxWidth": 90,
        }),
    );
    let row = layer(
        "1:1",
        "FRAME",
        [0., 0.],
        [200., 40.],
        json!({
            "layoutMode": "HORIZONTAL", "layoutWrap": "WRAP", "itemSpacing": 8, "counterAxisSpacing": 4,
            "padding": [10, 11, 12, 13], "layoutSizingHorizontal": "FIXED", "layoutSizingVertical": "HUG",
            "children": [child],
        }),
    );
    let (document, _) = sync(json!([row])).unwrap();
    let (row, child) = (node(&document, "fig-1-1"), node(&document, "fig-1-2"));
    assert_eq!(row.layout.direction, Direction::Row);
    assert!(row.layout.wrap);
    assert_eq!((row.layout.gap, row.layout.line_gap), (8., Some(4.)));
    assert_eq!(row.layout.padding, [10., 11., 12., 13.]);
    assert_eq!(
        (row.width_mode, row.height_mode),
        (Sizing::Fixed, Sizing::Fit)
    );
    assert_eq!(
        (child.width_mode, child.height_mode),
        (Sizing::Fill, Sizing::Fixed)
    );
    assert_eq!(
        (child.flow.min_width, child.flow.max_width),
        (Some(40.), Some(90.))
    );
}

#[test]
fn a_grid_with_an_empty_cell_keeps_its_positions() {
    let grid = |cells: [[u16; 4]; 2]| {
        let children: Vec<Value> = cells
            .iter()
            .enumerate()
            .map(|(i, place)| {
                let id = format!("1:{}", i + 2);
                layer(
                    &id,
                    "RECTANGLE",
                    [0., 0.],
                    [10., 10.],
                    json!({"gridPlace": place}),
                )
            })
            .collect();
        let grid = json!({"rowGap": 2, "columnGap": 3, "columns": 2, "evenColumns": true});
        let more = json!({"layoutMode": "GRID", "grid": grid, "children": children});
        let (document, _) =
            sync(json!([layer("1:1", "FRAME", [0., 0.], [90., 90.], more)])).unwrap();
        node(&document, "fig-1-1").layout.direction
    };
    assert_eq!(grid([[0, 0, 1, 1], [0, 1, 1, 1]]), Direction::Grid);
    assert_eq!(grid([[0, 0, 1, 1], [1, 1, 1, 1]]), Direction::Free);
}

#[test]
fn styled_words_and_nested_lists_are_kept() {
    let part = |characters: &str, more: Value| {
        let mut part = json!({
            "characters": characters, "fontFamily": "Inter", "fontStyle": "Regular", "fontWeight": 400,
            "fontSize": 16, "fills": [{"type": "SOLID", "color": {"r": 0, "g": 0, "b": 0}}],
        });
        part.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        part
    };
    let item = |level: u8| json!({"list": "ORDERED", "indentation": level});
    let segments = json!([
        part("One 😀\n", item(1)),
        part("Inner\n", item(2)),
        part("Two\n", item(1)),
        part(
            "red",
            json!({"fills": [{"type": "SOLID", "color": {"r": 1, "g": 0, "b": 0}}]})
        ),
    ]);
    let text = layer(
        "1:1",
        "TEXT",
        [0., 0.],
        [90., 90.],
        json!({"text": {"segments": segments}}),
    );
    let (document, _) = sync(json!([text])).unwrap();
    let text = node(&document, "fig-1-1");
    assert_eq!(text.text, "One 😀\nInner\nTwo\nred");
    let lists: Vec<_> = text
        .typography
        .lists
        .iter()
        .map(|l| (l.start, l.end, l.level))
        .collect();
    assert_eq!(lists, [(0, Some(17), 0), (7, Some(13), 1)]);
    let [span] = &text.typography.spans[..] else {
        panic!("one word has a color of its own");
    };
    assert_eq!(
        (span.start, span.end, span.color.as_deref()),
        (17, 20, Some("#FF0000"))
    );
    assert_eq!((span.font_size, span.font_weight), (None, None));
}

#[test]
fn missing_fonts_and_images_are_named_in_the_import_report() {
    let text = layer(
        "1:1",
        "TEXT",
        [0., 0.],
        [90., 20.],
        json!({"text": {"segments": [{
            "characters": "Hello", "fontFamily": "Ink Missing Family 41739", "fontSize": 16
        }]}}),
    );
    let photo = layer(
        "1:2",
        "RECTANGLE",
        [0., 20.],
        [90., 90.],
        json!({"name": "Portrait", "fills": [{"type": "IMAGE", "imageHash": null}]}),
    );
    let (document, notes) = sync(json!([text, photo])).unwrap();
    assert_eq!(node(&document, "fig-1-1").text, "Hello");
    assert!(
        notes
            .iter()
            .any(|note| note.contains("Ink Missing Family 41739"))
    );
    assert!(notes.iter().any(|note| note.contains("Portrait")));
}

#[test]
fn only_lines_lose_their_fill() {
    let path = |id: &str, rule: &str| {
        let path = json!([{"windingRule": rule, "data": "M 0 0 L 40 0 L 40 30"}]);
        let fill = json!([{"type": "SOLID", "color": {"r": 1, "g": 0, "b": 0}}]);
        let more = json!({"paths": path, "fills": fill});
        layer(id, "VECTOR", [0., 0.], [40., 30.], more)
    };
    let layers = json!([path("1:1", "NONZERO"), path("1:2", "NONE")]);
    let (document, _) = sync(layers).unwrap();
    let [area, line] = ["fig-1-1", "fig-1-2"].map(|id| json!(node(&document, id)).to_string());
    assert!(area.contains("#FF0000"));
    assert!(!line.contains("#FF0000"));
}

#[test]
fn unusable_syncs_are_refused() {
    assert!(ink_pen::figma::live::import(b"nonsense").is_err());
    assert!(
        ink_pen::figma::live::import(br#"{"version": 1}"#)
            .unwrap_err()
            .contains("versions")
    );
    assert!(sync(json!([])).is_err());
    let twin = || layer("1:1", "RECTANGLE", [0., 0.], [9., 9.], json!({}));
    assert!(sync(json!([twin(), twin()])).is_err());
}

/// Ink has to tell a sync that came by itself from one that someone asked for, because only the
/// second may interrupt the person who works there.
#[test]
fn a_sync_says_whether_it_came_by_itself() {
    let one = json!([layer("1:1", "RECTANGLE", [0., 0.], [9., 9.], json!({}))]);
    let live = |live: Value| sync_of(&json!({"layers": one, "live": live})).map(|sent| sent.live);
    assert_eq!(send(one.clone(), None).unwrap().live, None);
    assert_eq!(live(json!("all")).unwrap(), Some(Auto::All));
    assert_eq!(live(json!("changed")).unwrap(), Some(Auto::Changed));
    assert!(live(json!("sometimes")).is_err());
}

/// One layer of a small page: whether it is there, the frame it is in, its place among the others,
/// and how it looks.
type Spot = (bool, u8, u8, (u8, u8), u8);

const FRAMES: usize = 3;

/// Frames hold the layers after them, or the ones before them when `turned`.
fn page(spots: &[Spot; 7], turned: bool) -> Vec<Value> {
    let parent = |i: usize| {
        let wanted = usize::from(spots[i].1) % (FRAMES + 1);
        let fits = i >= FRAMES || if turned { wanted > i } else { wanted < i };
        (wanted < FRAMES && fits && spots[wanted].0).then_some(wanted)
    };
    fn build(
        of: Option<usize>,
        spots: &[Spot; 7],
        parent: &dyn Fn(usize) -> Option<usize>,
    ) -> Vec<Value> {
        let mut inside: Vec<usize> = (0..spots.len())
            .filter(|i| spots[*i].0 && parent(*i) == of)
            .collect();
        inside.sort_by_key(|i| (spots[*i].2, *i));
        let build = |i: usize| {
            let (_, _, _, (x, y), look) = spots[i];
            let paint =
                json!([{"type": "SOLID", "color": {"r": f64::from(look) / 255., "g": 0, "b": 0}}]);
            let mut more = json!({"fills": paint, "opacity": f64::from(look % 5) / 4.});
            let kind = match i {
                0..FRAMES => {
                    more["children"] = json!(build(Some(i), spots, parent));
                    if look % 3 == 0 {
                        more["layoutMode"] = json!("VERTICAL");
                        more["itemSpacing"] = json!(look);
                    }
                    "FRAME"
                }
                3 => {
                    let part = |text: String, size: u8| {
                        json!({
                            "characters": text, "fontFamily": "Inter", "fontStyle": "Regular",
                            "fontWeight": 400, "fontSize": size, "fills": paint,
                        })
                    };
                    let mut parts = vec![part("a".repeat(usize::from(look % 7) + 1), 12)];
                    if look % 2 == 0 {
                        parts.push(part("b".repeat(usize::from(x % 4) + 1), 20));
                    }
                    let fits = if y % 2 == 0 {
                        "WIDTH_AND_HEIGHT"
                    } else {
                        "NONE"
                    };
                    more["text"] = json!({"segments": parts, "autoResize": fits});
                    "TEXT"
                }
                4 => {
                    if look % 2 == 0 {
                        more["effects"] =
                            json!([{"type": "LAYER_BLUR", "radius": look, "visible": true}]);
                    }
                    "ELLIPSE"
                }
                _ => "RECTANGLE",
            };
            let size = [f64::from(y) + 1., f64::from(x) + 1.];
            layer(
                &format!("1:{i}"),
                kind,
                [f64::from(x), f64::from(y)],
                size,
                more,
            )
        };
        inside.into_iter().map(build).collect()
    }
    build(None, spots, &parent)
}

fn apply(engine: &mut Engine, author: &str, commands: Vec<Command>) {
    let document = engine.document().clone();
    let page = document.pages[0].id.clone();
    let batch = Batch {
        author: author.into(),
        request_id: format!("{author}-{}", document.revision),
        base_revision: document.revision,
        label: "Edit".into(),
        commands,
    };
    engine
        .apply_on(&page, batch)
        .map_err(|failure| failure.message)
        .unwrap();
}

/// What Figma decides about a layer, with where it is.
fn shown(document: &Document) -> Vec<Value> {
    fn visit(document: &Document, ids: &[String], out: &mut Vec<Value>) {
        for id in ids {
            let node = &document.nodes[id];
            out.push(serde_json::to_value(node).unwrap());
            visit(document, &node.children, out);
        }
    }
    let mut out = vec![];
    visit(document, &document.roots, &mut out);
    out
}

fn plan(before: Option<&Document>, after: &Document, here: &Document) -> Plan {
    merge::plan(before, after, here).unwrap()
}

/// However the page changes in Figma, sending all of it, or only the layers that changed, makes the
/// design in Ink the same as a fresh import, and nobody is asked anything.
#[tear_pbt::test]
fn updates_end_where_a_fresh_import_does(
    first: [Spot; 7],
    then: [([Spot; 7], bool, bool); 2],
    turned: bool,
) {
    // Ink refuses an empty page, so something is always there.
    let some = |mut spots: [Spot; 7]| {
        spots[6].0 = true;
        spots
    };
    let mut layers = page(&some(first), turned);
    let sent = send(json!(layers), None).unwrap();
    let mut last = sent.document;
    let mut engine = Engine::new(last.clone()).unwrap();
    for (spots, turned, selects) in then {
        let next = page(&some(spots), turned);
        let whole = send(json!(next), None).unwrap();
        let changed: Vec<Value> = next
            .iter()
            .filter(|layer| !layers.contains(layer))
            .cloned()
            .collect();
        let order = next
            .iter()
            .map(|layer| json!({"id": layer["id"]}))
            .collect();
        let latest = match send(json!(changed), Some(order)) {
            Ok(sent) if selects => merge::latest(Some(&last), &sent),
            _ => merge::latest(Some(&last), &whole),
        };
        prop_assert_eq!(shown(&latest), shown(&whole.document));
        let plan = plan(Some(&last), &latest, &engine.document().clone());
        prop_assert!(plan.clashes.is_empty());
        if !plan.commands.is_empty() {
            apply(&mut engine, "figma", plan.commands);
        }
        let here = engine.document().clone();
        prop_assert_eq!(shown(&here), shown(&whole.document));
        prop_assert!(
            self::plan(Some(&latest), &latest, &here)
                .commands
                .is_empty()
        );
        (layers, last) = (next, latest);
    }
}

fn spots(x: u8, text: u8) -> [Spot; 7] {
    [
        (true, 3, 0, (10, 10), 1),
        (true, 3, 1, (50, 10), 1),
        (false, 0, 0, (0, 0), 0),
        (true, 0, 0, (1, 1), text),
        (true, 0, 1, (x, 2), 1),
        (true, 1, 0, (3, 3), 1),
        (true, 1, 1, (4, 4), 1),
    ]
}

fn figma(spots: &[Spot; 7]) -> Document {
    send(json!(page(spots, false)), None).ok().unwrap().document
}

fn update(id: &str, patch: Value) -> Command {
    let patch: Patch = patch.as_object().unwrap().clone();
    Command::Update {
        id: id.into(),
        patch,
    }
}

#[test]
fn work_done_in_ink_stays_and_the_same_property_is_asked_about() {
    let before = figma(&spots(20, 1));
    let mut engine = Engine::new(before.clone()).unwrap();
    let mine = Node {
        id: "mine".into(),
        page_id: before.pages[0].id.clone(),
        ..Node::default()
    };
    apply(
        &mut engine,
        "human",
        vec![
            update("fig-1-4", json!({"opacity": 0.5, "name": "Moon"})),
            update("fig-1-3", json!({"text": "Mine"})),
            Command::Create {
                node: mine,
                parent: Some("fig-1-1".into()),
                index: Some(1),
            },
            Command::Delete {
                id: "fig-1-5".into(),
            },
        ],
    );

    // Figma moves the ellipse and changes the words.
    let after = figma(&spots(30, 3));
    let first = plan(Some(&before), &after, &engine.document().clone());
    apply(&mut engine, "figma", first.commands);
    let here = engine.document().clone();
    assert_eq!(here.nodes["fig-1-4"].x, after.nodes["fig-1-4"].x);
    assert_eq!(here.nodes["fig-1-4"].opacity, 0.5);
    assert_eq!(here.nodes["fig-1-3"].text, "Mine");
    assert!(!here.nodes.contains_key("fig-1-5"));
    assert_eq!(here.nodes["fig-1-1"].children, ["mine", "fig-1-6"]);
    let [clash] = &first.clashes[..] else {
        panic!("{:?}", first.clashes);
    };
    let About::Property {
        part, ink, figma, ..
    } = &clash.about
    else {
        panic!("{clash:?}");
    };
    assert_eq!((clash.id.as_str(), part.as_str()), ("fig-1-3", "text"));
    assert_eq!(
        (&ink["text"], &figma["text"]),
        (&json!("Mine"), &json!("aaaa"))
    );

    // The question stays open while nobody answers, and Ink does not ask it twice.
    let again = plan(Some(&after), &after, &here);
    assert!(again.commands.is_empty() && again.clashes.is_empty());
    assert!(merge::is_open(clash, &after, &after, &here));

    // Figma's version takes over what was asked about and nothing else.
    apply(&mut engine, "human", clash.other.clone());
    let here = engine.document().clone();
    assert_eq!(here.nodes["fig-1-3"].text, "aaaa");
    assert_eq!(here.nodes["fig-1-4"].name, "Moon");
    assert!(!merge::is_open(clash, &after, &after, &here));
}

#[test]
fn a_layer_deleted_on_one_side_and_edited_on_the_other_stays() {
    let before = figma(&spots(20, 1));
    let mut engine = Engine::new(before.clone()).unwrap();
    apply(
        &mut engine,
        "human",
        vec![
            update("fig-1-6", json!({"opacity": 0.5})),
            Command::Delete {
                id: "fig-1-0".into(),
            },
        ],
    );
    // The first frame changes inside, and the second one goes with everything in it.
    let mut changed = spots(30, 1);
    for i in [1, 5, 6] {
        changed[i].0 = false;
    }
    let after = figma(&changed);
    let plan = plan(Some(&before), &after, &engine.document().clone());
    if !plan.commands.is_empty() {
        apply(&mut engine, "figma", plan.commands);
    }
    let here = engine.document().clone();
    assert!(here.nodes.contains_key("fig-1-4") && here.nodes.contains_key("fig-1-6"));
    let mut found: Vec<_> = plan
        .clashes
        .iter()
        .map(|clash| (clash.id.as_str(), clash.about.clone()))
        .collect();
    found.sort_by_key(|(id, _)| *id);
    assert_eq!(
        found,
        [
            ("fig-1-0", About::DeletedInInk),
            ("fig-1-1", About::DeletedInFigma),
        ]
    );
    for clash in plan.clashes {
        assert!(merge::is_open(&clash, &after, &after, &here));
        apply(&mut engine, "human", clash.other);
    }
    assert!(engine.document().nodes.is_empty());
}

// Edits from Ink

fn offer(after: &Document, here: &Document, sent: &live::Sent, plan: &Plan) -> Offer {
    let scope = Scope {
        layers: &sent.origins,
        is_whole: sent.order.is_none(),
        from_ink: None,
    };
    outgoing::offer(after, here, &scope, &plan.clashes).unwrap()
}

fn find<'a>(layers: &'a mut Vec<Value>, id: &str) -> Option<&'a mut Value> {
    layers.iter_mut().find_map(|layer| {
        if layer["id"] == id {
            return Some(layer);
        }
        let inside = layer.get_mut("children")?.as_array_mut()?;
        find(inside, id)
    })
}

fn shift(layer: &mut Value, by: [f64; 2]) {
    for (row, by) in by.into_iter().enumerate() {
        let at = layer["absoluteTransform"][row][2].as_f64().unwrap();
        layer["absoluteTransform"][row][2] = json!(at + by);
    }
    let inside = layer.get_mut("children").and_then(Value::as_array_mut);
    for child in inside.into_iter().flatten() {
        shift(child, by);
    }
}

fn corner(layer: &Value) -> [f64; 2] {
    [0, 1].map(|row| layer["absoluteTransform"][row][2].as_f64().unwrap())
}

fn painted(own: &Value, value: &Value) -> Value {
    let paint = |paint: &Value| match paint["keep"].as_u64() {
        Some(at) => own[usize::try_from(at).unwrap()].clone(),
        None => json!({"type": "SOLID", "color": paint["color"], "opacity": paint["opacity"]}),
    };
    value["paints"]
        .as_array()
        .unwrap()
        .iter()
        .map(paint)
        .collect()
}

/// Makes the edits the way the plugin does, in a page without turned layers. Returns what it took.
fn write(layers: &mut Vec<Value>, offer: &Offer) -> Vec<Done> {
    for edit in &offer.edits {
        let value = &edit.value;
        if edit.part == "new" {
            let new = &value["layer"];
            let frame = value["in"]
                .as_str()
                .map(|id| corner(find(layers, id).unwrap()));
            let [x, y] = frame.unwrap_or_default();
            let at = [0, 1].map(|row| new["transform"][row][2].as_f64().unwrap());
            let size = ["width", "height"].map(|side| new[side].as_f64().unwrap());
            let more = json!({"ink": edit.id, "name": new["name"], "fills": new["fills"].as_array()
                .unwrap().iter().map(|p| json!({"type": "SOLID", "color": p["color"]})).collect::<Vec<_>>()});
            let made = layer(
                &format!("9:{}", edit.id.len()),
                new["type"].as_str().unwrap(),
                [x + at[0], y + at[1]],
                size,
                more,
            );
            let list = match value["into"].as_str() {
                Some(id) => find(layers, id).unwrap()["children"]
                    .as_array_mut()
                    .unwrap(),
                None => &mut *layers,
            };
            let below = value["above"].as_array().unwrap().iter();
            let below = below
                .filter_map(|id| list.iter().position(|own| own["id"] == *id))
                .next();
            list.insert(below.map_or(0, |at| at + 1), made);
            continue;
        }
        let id = edit.node.as_deref().unwrap();
        let frame = value["in"]
            .as_str()
            .map(|id| corner(find(layers, id).unwrap()));
        let own = find(layers, id).unwrap();
        match edit.part {
            "text" => {
                let mut words = own["text"]["segments"][0].clone();
                words["characters"] = value["now"].clone();
                own["text"]["segments"] = json!([words]);
                if own["text"]["autoResize"] == "WIDTH_AND_HEIGHT" {
                    own["width"] = json!(value["now"].as_str().unwrap().len() * 7 + 1);
                }
            }
            "fill" => own["fills"] = painted(&own["fills"], value),
            "spacing" => own["itemSpacing"] = value["gap"].clone(),
            "size" => {
                for side in ["width", "height"] {
                    if !value[side].is_null() {
                        own[side] = value[side].clone();
                    }
                }
            }
            "position" => {
                let [x, y] = frame.unwrap_or_default();
                let to = [0, 1].map(|row| value["transform"][row][2].as_f64().unwrap());
                let now = corner(own);
                shift(own, [x + to[0] - now[0], y + to[1] - now[1]]);
            }
            other => panic!("{other}"),
        }
    }
    let done = offer.edits.iter();
    done.map(|edit| Done {
        id: edit.id.clone(),
        part: edit.part.into(),
    })
    .collect()
}

/// Whatever both sides did, one sync brings the simple edits from Ink to Figma. After that neither
/// side has anything new for the other, and Figma's own work and everything else in Ink are as
/// they were.
#[tear_pbt::test]
fn one_sync_settles_both_sides(
    first: [Spot; 7],
    then: [Spot; 7],
    turned: bool,
    moves: bool,
    edits: Vec<(u8, u8, u8)>,
    adds: Option<u8>,
) {
    let some = |mut spots: [Spot; 7]| {
        spots[6].0 = true;
        spots
    };
    let old = send(json!(page(&some(first), turned)), None).unwrap();
    let mut engine = Engine::new(old.document.clone()).unwrap();
    for (step, (which, what, amount)) in edits.into_iter().take(12).enumerate() {
        let id = format!("fig-1-{}", which % 7);
        let Some(own) = engine.document().nodes.get(&id).cloned() else {
            continue;
        };
        let amount = f32::from(amount) + 0.25;
        let command = match what % 7 {
            0 => update(&id, json!({"x": amount})),
            1 => update(&id, json!({"width": amount + 1., "height": 40.5})),
            2 if own.kind == Kind::Text => update(&id, json!({"text": "c".repeat(which.into())})),
            2 => update(&id, json!({"fill": {"type": "solid", "color": "#12AB34"}})),
            3 if own.layout.direction != Direction::Free => {
                let mut layout = json!(own.layout);
                layout["gap"] = json!(amount);
                update(&id, json!({ "layout": layout }))
            }
            3 => update(&id, json!({"name": "Mine"})),
            4 => update(&id, json!({"opacity": 0.3})),
            5 => Command::Delete { id },
            _ => update(&id, json!({"radius": amount})),
        };
        // An edit without an effect leaves the revision, and with it the name of the request.
        apply(&mut engine, &format!("human{step}"), vec![command]);
    }
    if let Some(at) = adds {
        let parent = Some(format!("fig-1-{}", at % 3));
        let parent = parent.filter(|id| engine.document().nodes.contains_key(id));
        let node = Node {
            id: "mine".into(),
            page_id: old.document.pages[0].id.clone(),
            name: "Mine".into(),
            kind: Kind::Frame,
            x: f32::from(at),
            opacity: 0.5,
            ..Node::default()
        };
        let command = Command::Create {
            node,
            parent,
            index: Some(0),
        };
        apply(&mut engine, "human", vec![command]);
    }

    let mut layers = page(&some(if moves { then } else { first }), turned);
    let sent = send(json!(layers), None).unwrap();
    let last = sent.document.clone();
    let mut one = plan(Some(&old.document), &last, &engine.document().clone());
    if !one.commands.is_empty() {
        apply(&mut engine, "figma", std::mem::take(&mut one.commands));
    }
    let here = engine.document().clone();
    let given = offer(&last, &here, &sent, &one);
    let untouched = layers.clone();
    let done = write(&mut layers, &given);

    let again = send(json!(layers), None).unwrap();
    // Nobody may have heard that Figma took a new layer. Ink then still keeps its own version.
    let deaf = plan(Some(&last), &again.document, &here);
    prop_assert!(
        !deaf
            .commands
            .iter()
            .any(|command| matches!(command, Command::Update { id, .. } if id == "mine"))
    );
    let agreed = outgoing::agree(&last, &again.document, &done);
    let two = plan(Some(&agreed), &again.document, &here);
    prop_assert!(two.commands.is_empty(), "{:?}", two.commands);
    prop_assert!(two.clashes.is_empty(), "{:?}", two.clashes);
    let rest = offer(&again.document, &here, &again, &one);
    prop_assert!(
        rest.edits.is_empty(),
        "{:?} after {:?}",
        rest.edits,
        given.edits
    );
    prop_assert_eq!(rest.stays, given.stays);

    // Only what was offered is different in Figma.
    let kept = ["name", "opacity", "cornerRadius", "effects"];
    for i in 0..7 {
        let id = format!("1:{i}");
        let mut untouched = untouched.clone();
        let (Some(was), Some(now)) = (find(&mut untouched, &id), find(&mut layers, &id)) else {
            continue;
        };
        for key in kept {
            prop_assert_eq!(&was[key], &now[key]);
        }
    }
}

#[test]
fn only_simple_edits_go_to_figma_and_the_rest_is_listed() {
    let before = figma(&spots(20, 1));
    let sent = send(json!(page(&spots(20, 1), false)), None).unwrap();
    let mut engine = Engine::new(before.clone()).unwrap();
    let new = |id: &str, kind: Kind| Node {
        id: id.into(),
        page_id: before.pages[0].id.clone(),
        name: id.into(),
        kind,
        ..Node::default()
    };
    let create = |node: Node, parent: Option<&str>| Command::Create {
        node,
        parent: parent.map(str::to_owned),
        index: None,
    };
    let words = Node {
        text: "Hi".into(),
        ..new("Words", Kind::Text)
    };
    apply(
        &mut engine,
        "human",
        vec![
            update("fig-1-3", json!({"text": "Mine"})),
            update("fig-1-4", json!({"opacity": 0.5, "name": "Moon"})),
            update(
                "fig-1-5",
                json!({"fill": {"type": "solid", "color": "#00FF0080"}}),
            ),
            Command::Delete {
                id: "fig-1-6".into(),
            },
            create(new("Card", Kind::Frame), None),
            create(words, Some("Card")),
            create(new("Drawing", Kind::Path), Some("Card")),
            // Its layer is in Figma already, so a copy of it would be wrong.
            create(new("Wrapper", Kind::Frame), None),
            Command::Reparent {
                id: "fig-1-0".into(),
                parent: Some("Wrapper".into()),
                index: None,
            },
        ],
    );
    let here = engine.document().clone();
    let offer = offer(&before, &here, &sent, &Plan::default());
    let edits: Vec<_> = offer
        .edits
        .iter()
        .map(|e| (e.id.as_str(), e.part))
        .collect();
    assert_eq!(
        edits,
        [("fig-1-3", "text"), ("fig-1-5", "fill"), ("Card", "new")]
    );
    assert_eq!(offer.edits[0].node.as_deref(), Some("1:3"));
    let color = &offer.edits[1].value["paints"][0];
    assert_eq!(color["color"], json!({"r": 0., "g": 1., "b": 0.}));
    assert!((color["opacity"].as_f64().unwrap() - 0.5).abs() < 0.01);
    let card = &offer.edits[2].value["layer"];
    let inside: Vec<_> = card["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["name"])
        .collect();
    assert_eq!(inside, ["Words"]);
    let stays: Vec<_> = offer
        .stays
        .iter()
        .map(|s| (s.name.as_str(), s.what.as_str()))
        .collect();
    assert_eq!(
        stays,
        [
            ("1:0", "moved to another frame"),
            ("1:6", "deleted in Ink"),
            ("Drawing", "new layer of this kind"),
            ("Moon", "name"),
            ("Moon", "opacity"),
            ("Wrapper", "new frame around other layers"),
        ]
    );
}

#[test]
fn text_from_ink_is_the_same_when_figma_sends_it_back() {
    let words = Node {
        id: "Words".into(),
        name: "Words".into(),
        kind: Kind::Text,
        text: "Hi".into(),
        ..Node::default()
    };
    let part = json!({"characters": "Hi", "fontFamily": words.font_family, "fontStyle": "Regular",
        "fontWeight": 400, "fontSize": 16});
    let text = json!({"segments": [part], "alignHorizontal": "LEFT", "alignVertical": "TOP"});
    let more = json!({"ink": "Words", "name": "Words", "text": text});
    let sent = send(
        json!([layer("5:1", "TEXT", [0., 0.], [100., 100.], more)]),
        None,
    )
    .unwrap();
    let mut here = sent.document.clone();
    let page_id = here.pages[0].id.clone();
    here.nodes.insert("Words".into(), Node { page_id, ..words });
    let offer = offer(&sent.document, &here, &sent, &Plan::default());
    assert!(
        offer.edits.is_empty() && offer.stays.is_empty(),
        "{offer:?}"
    );
}

#[test]
fn a_layer_from_ink_keeps_its_name_unless_figma_has_the_original() {
    let one = |id: &str, ink: &str| layer(id, "RECTANGLE", [0., 0.], [9., 9.], json!({"ink": ink}));
    let sent = send(
        json!([
            one("5:1", "mine"),
            one("5:2", "mine"),
            one("5:3", "fig-5-1")
        ]),
        None,
    );
    let sent = sent.unwrap();
    assert_eq!(sent.document.roots, ["mine", "fig-5-2", "fig-5-3"]);
    assert_eq!(sent.origins["mine"], "5:1");
    let order = vec![
        json!({"id": "5:9", "ink": "yours"}),
        json!({"id": "5:1", "ink": "mine"}),
    ];
    let part = send(json!([one("5:1", "mine")]), Some(order)).unwrap();
    assert_eq!(part.order.unwrap(), ["yours", "mine"]);
}

/// Moving a layer in a group moves the group's own corner in Figma, which is nobody's edit.
#[test]
fn moving_a_layer_in_a_group_comes_back_as_nothing_new() {
    let group = |x: f64, size: f64| {
        let inside = json!({"children": [
            layer("2:1", "RECTANGLE", [x, 10.], [20., 20.], json!({})),
            layer("2:2", "RECTANGLE", [50., 10.], [20., 20.], json!({})),
        ]});
        let sent = send(
            json!([layer(
                "1:1",
                "GROUP",
                [x.min(50.), 10.],
                [size, 20.],
                inside
            )]),
            None,
        );
        sent.unwrap()
    };
    let (sent, last) = (group(10., 60.), group(10., 60.).document);
    let mut engine = Engine::new(last.clone()).unwrap();
    apply(
        &mut engine,
        "human",
        vec![update("fig-2-1", json!({"x": 20.}))],
    );
    let here = engine.document().clone();
    let given = offer(&last, &here, &sent, &Plan::default());
    let [edit] = &given.edits[..] else {
        panic!("{:?}", given.edits);
    };
    assert_eq!(
        (edit.part, &edit.value["transform"][0][2]),
        ("position", &json!(30.))
    );
    let after = group(30., 40.);
    let done = [Done {
        id: "fig-2-1".into(),
        part: "position".into(),
    }];
    let agreed = outgoing::agree(&last, &after.document, &done);
    let two = plan(Some(&agreed), &after.document, &here);
    assert!(two.commands.is_empty() && two.clashes.is_empty());
    assert!(offer(&after.document, &here, &after, &two).edits.is_empty());

    // A later move in Figma is no question either.
    let later = group(35., 35.);
    let three = plan(Some(&after.document), &later.document, &here);
    assert!(three.clashes.is_empty(), "{:?}", three.clashes);
    apply(&mut engine, "figma", three.commands);
    assert!(
        offer(&later.document, &engine.document().clone(), &later, &two)
            .edits
            .is_empty()
    );
}

// Pages that began in Ink

/// What Ink remembers of a page that it gave to Figma, and the page there.
struct Shared {
    engine: Engine,
    page: String,
    before: Document,
    given: BTreeMap<String, Given>,
    same: Same,
    only: Option<BTreeSet<String>>,
    figma: Vec<Value>,
}

impl Shared {
    fn new(design: Document) -> Self {
        let page = design.pages[0].id.clone();
        let before = Document {
            pages: vec![Page {
                id: page.clone(),
                name: "Home".into(),
            }],
            ..Document::default()
        };
        Self {
            engine: Engine::new(design).unwrap(),
            page,
            before,
            given: BTreeMap::new(),
            same: Same::new(),
            only: None,
            figma: vec![],
        }
    }

    fn sent(&self) -> live::Sent {
        sync_of(&json!({"layers": self.figma, "pageInk": self.page})).unwrap()
    }

    /// One sync, the way the app does it. `done` is what Figma made of the last answer.
    fn sync(&mut self, done: Option<&[Done]>) -> (Plan, Offer) {
        let mut sent = self.sent();
        full::restore(
            &mut sent.document,
            &sent.kept,
            Some(&self.before),
            &self.given,
        );
        let after = sent.document;
        let mut before = self.before.clone();
        if let Some(done) = done {
            before = outgoing::agree(&before, &after, done);
            let new = done.iter().filter(|done| done.part == outgoing::NEW);
            let new = new.map(|done| done.id.as_str());
            self.same.extend(full::pairs(&after, &self.given, new));
        }
        let here = full::alike(self.engine.document(), &before, &self.same);
        let plan = merge::plan(Some(&before), &after, &here).unwrap();
        if !plan.commands.is_empty() {
            apply(&mut self.engine, "figma", plan.commands.clone());
        }
        let scope = Scope {
            layers: &sent.origins,
            is_whole: true,
            from_ink: Some(FromInk {
                same: &self.same,
                kept: &sent.kept,
                only: self.only.as_ref(),
            }),
        };
        let here = self.engine.document().clone();
        let mut offer = outgoing::offer(&after, &here, &scope, &plan.clashes).unwrap();
        self.given = std::mem::take(&mut offer.given);
        self.before = after;
        (plan, offer)
    }

    /// Makes the new layers of an answer in Figma, and tells Ink. Returns what is left to do.
    fn take(&mut self, offer: &Offer) -> (Plan, Offer) {
        for edit in &offer.edits {
            assert_eq!(edit.part, outgoing::NEW, "{edit:?}");
            assert_eq!(edit.value["full"], true);
            let into = edit.value["into"].as_str().map(str::to_owned);
            let at = into
                .as_ref()
                .map(|id| corner(find(&mut self.figma, id).unwrap()));
            let new = made(&edit.value["layer"], at.unwrap_or_default());
            let list = match &into {
                Some(id) => find(&mut self.figma, id).unwrap()["children"]
                    .as_array_mut()
                    .unwrap(),
                None => &mut self.figma,
            };
            let below = edit.value["above"].as_array().unwrap().iter();
            let below = below
                .filter_map(|id| list.iter().position(|own| own["id"] == *id))
                .next();
            list.insert(below.map_or(0, |at| at + 1), new);
        }
        let done: Vec<Done> = offer
            .edits
            .iter()
            .map(|edit| Done {
                id: edit.id.clone(),
                part: edit.part.into(),
            })
            .collect();
        self.sync(Some(&done))
    }
}

/// What the plugin makes of a layer, as it reports it. Only for layers that aren't turned.
fn made(new: &Value, around: [f64; 2]) -> Value {
    let at = [0, 1].map(|row| around[row] + new["transform"][row][2].as_f64().unwrap());
    let size = ["width", "height"].map(|side| new[side].as_f64().unwrap());
    let paints = |list: &Value| -> Value {
        let paint = |paint: &Value| {
            json!({"type": "SOLID", "color": paint["color"], "opacity": paint["opacity"],
                "visible": paint["visible"]})
        };
        list.as_array().into_iter().flatten().map(paint).collect()
    };
    let kind = match new["type"].as_str().unwrap() {
        "DRAWING" => "FRAME",
        "FRAME" if new["component"] == true => "COMPONENT",
        "VECTOR" if new["keeps"] == "ICON" => "FRAME",
        kind => kind,
    };
    let inside: Vec<Value> = new["children"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|child| made(child, at))
        .collect();
    let mut more = json!({
        "ink": new["id"], "name": new["name"], "opacity": new["opacity"],
        "visible": new["visible"], "locked": new["locked"],
        "fills": if kind == "FRAME" && new["type"] != "FRAME" { json!([]) } else { paints(&new["fills"]) },
        "effects": new["effects"].as_array().cloned().unwrap_or_default(), "cornerRadii": new["corners"], "clipsContent": new["clip"] == true,
        "children": inside,
        "layoutSizingHorizontal": new["sizing"][0], "layoutSizingVertical": new["sizing"][1],
    });
    if new["id"].is_string() {
        more["keeps"] = new["keeps"].clone();
    }
    // A drawing has layers of its own, which are nothing that Ink has.
    if more["keeps"].is_string() && new["type"] != "FRAME" {
        more["children"] = json!([layer("8:1", "VECTOR", at, [3., 3.], json!({}))]);
    }
    if let Some(layout) = new["layout"].as_object() {
        for (to, from) in [
            ("layoutMode", "mode"),
            ("itemSpacing", "gap"),
            ("padding", "padding"),
            ("primaryAxisAlignItems", "justify"),
            ("counterAxisAlignItems", "align"),
        ] {
            more[to] = layout[from].clone();
        }
    }
    if let Some(text) = new["text"].as_object() {
        let words = text["characters"].as_str().unwrap();
        let all = json!({"start": 0, "end": words.len()});
        let spans = text["spans"].as_array().unwrap();
        let mut cuts: Vec<u64> = [&all]
            .into_iter()
            .chain(spans)
            .flat_map(|span| ["start", "end"].map(|side| span[side].as_u64().unwrap()))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let parts: Vec<Value> = cuts.windows(2).map(|cut| {
            let own = spans.iter().find(|span| span["start"].as_u64() <= Some(cut[0]) && span["end"].as_u64() >= Some(cut[1]));
            let get = |key: &str| own.map_or(&text[key], |span| &span[key]).clone();
            let fill = own.map(|span| &span["fill"]).filter(|fill| !fill.is_null());
            let fills = fill.map_or_else(|| paints(&new["fills"]), |fill| paints(&json!([fill])));
            let words = &words[usize::try_from(cut[0]).unwrap()..usize::try_from(cut[1]).unwrap()];
            let height = text["lineHeight"].as_f64().map(|lines| lines * 100.);
            json!({"characters": words, "fontFamily": get("family"), "fontWeight": get("weight"),
                "fontStyle": "Regular", "fontSize": get("size"), "fills": fills,
                "lineHeight": {"value": height, "percent": true}})
        }).collect();
        more["text"] = json!({"segments": parts, "autoResize": text["resize"],
            "alignHorizontal": text["align"], "alignVertical": text["verticalAlign"]});
    }
    let own = new["id"].as_str().unwrap_or("part");
    layer(&format!("9:{own}:{}", around[0]), kind, at, size, more)
}

/// A whole page goes to Figma at once. After that neither side has anything new for the other, and
/// nobody is asked anything.
#[tear_pbt::test]
fn a_page_from_ink_comes_back_as_it_was(spots: [Spot; 7], turned: bool) {
    let mut spots = spots;
    spots[6].0 = true;
    let design = send(json!(page(&spots, turned)), None).unwrap().document;
    let mut shared = Shared::new(design.clone());
    let (plan, offer) = shared.sync(None);
    prop_assert!(plan.commands.is_empty() && plan.clashes.is_empty());
    prop_assert_eq!(offer.edits.len(), design.roots.len());
    prop_assert!(offer.stays.is_empty(), "{:?}", offer.stays);

    let after = [shared.take(&offer), shared.sync(None)];
    for (plan, rest) in after {
        prop_assert!(plan.commands.is_empty(), "{:?}", plan.commands);
        prop_assert!(plan.clashes.is_empty(), "{:?}", plan.clashes);
        prop_assert!(rest.edits.is_empty(), "{:?}", rest.edits);
        prop_assert!(rest.stays.is_empty(), "{:?}", rest.stays);
    }
    prop_assert_eq!(shown(shared.engine.document()), shown(&design));
}

fn design(nodes: Vec<(Node, Option<&str>)>) -> Document {
    let mut document = Document::default();
    for (mut node, parent) in nodes {
        node.page_id = document.pages[0].id.clone();
        match parent {
            Some(parent) => {
                let parent = document.nodes.get_mut(parent).unwrap();
                parent.children.push(node.id.clone());
            }
            None => document.roots.push(node.id.clone()),
        }
        document.nodes.insert(node.id.clone(), node);
    }
    document
}

fn shape(id: &str, kind: Kind, more: Value) -> Node {
    let mut own = serde_json::to_value(Node {
        id: id.into(),
        name: id.into(),
        kind,
        ..Node::default()
    })
    .unwrap();
    own.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    serde_json::from_value(own).unwrap()
}

fn stays(offer: &Offer) -> Vec<(&str, &str)> {
    let stays = offer.stays.iter();
    stays
        .map(|stay| (stay.name.as_str(), stay.what.as_str()))
        .collect()
}

/// An icon, a copy of a component and a drawing are other layers in Figma. Ink keeps its own, and
/// takes over where they are.
#[test]
fn what_figma_shows_another_way_stays_what_it_is_in_ink() {
    let corners = [[4., 4.], [20., 4.], [12., 20.]];
    let corners = corners.map(|[x, y]: [f64; 2]| json!({"position": {"x": x, "y": y}}));
    let triangle = json!({"contours": [{"anchors": corners, "closed": true}]});
    let icon = shape(
        "Icon",
        Kind::Path,
        json!({"path": triangle, "view_box": [0., 0., 24., 24.], "width": 24., "height": 24.,
            "fill": {"type": "solid", "color": "#112233"}}),
    );
    let card = Node {
        component: true,
        ..shape("Card", Kind::Frame, json!({"width": 80., "height": 60.}))
    };
    let label = shape(
        "Label",
        Kind::Rectangle,
        json!({"width": 20., "height": 20.}),
    );
    let copy = shape(
        "Copy",
        Kind::Instance,
        json!({"master": "Card", "x": 200., "width": 80., "height": 60.}),
    );
    let screen = shape(
        "Screen",
        Kind::Frame,
        json!({"y": 300., "width": 400., "height": 400.}),
    );
    let union = shape(
        "Union",
        Kind::Group,
        json!({"shape": {"boolean": "subtract"}, "width": 40., "height": 40.}),
    );
    let big = shape("Big", Kind::Rectangle, json!({"width": 40., "height": 40.}));
    let small = shape(
        "Small",
        Kind::Rectangle,
        json!({"width": 10., "height": 10.}),
    );
    let design = design(vec![
        (card, None),
        (label, Some("Card")),
        (copy, None),
        (screen, None),
        (icon, Some("Screen")),
        (union, Some("Screen")),
        (big, Some("Union")),
        (small, Some("Union")),
    ]);
    let mut shared = Shared::new(design.clone());
    let (_, offer) = shared.sync(None);
    let layers: Vec<_> = offer
        .edits
        .iter()
        .map(|edit| &edit.value["layer"])
        .collect();
    assert_eq!(layers.len(), 3);
    assert_eq!(
        (&layers[0]["type"], &layers[0]["component"]),
        (&json!("FRAME"), &json!(true))
    );
    assert_eq!(
        (&layers[1]["keeps"], &layers[1]["master"]),
        (&json!("COPY"), &json!("Card"))
    );
    // What is in a copy belongs to its component.
    assert!(layers[1]["children"][0]["id"].is_null());
    let inside = &layers[2]["children"];
    assert_eq!(
        (&inside[0]["type"], &inside[0]["keeps"]),
        (&json!("VECTOR"), &json!("ICON"))
    );
    assert_eq!(inside[0]["at"], json!([4., 4.]));
    assert_eq!(inside[1]["type"], "DRAWING");
    assert!(inside[1]["svg"].as_str().unwrap().contains("<svg"));

    let (plan, rest) = shared.take(&offer);
    assert!(
        plan.commands.is_empty() && plan.clashes.is_empty(),
        "{:?}",
        plan.commands
    );
    assert!(rest.edits.is_empty(), "{:?}", rest.edits);
    assert_eq!(
        stays(&rest),
        [
            ("Copy", "a copy without its component in Figma"),
            ("Union", "a drawing in Figma"),
        ]
    );
    assert_eq!(shown(shared.engine.document()), shown(&design));
    let notes = shared.sent().notes;
    assert!(
        !notes.iter().any(|note| note.contains("instances")),
        "{notes:?}"
    );

    // Someone moves the copy in Figma.
    let id = shared.figma[1]["id"].as_str().unwrap().to_owned();
    shift(find(&mut shared.figma, &id).unwrap(), [30., 5.]);
    let (plan, rest) = shared.sync(None);
    assert!(plan.clashes.is_empty() && rest.edits.is_empty());
    let copy = &shared.engine.document().nodes["Copy"];
    assert_eq!((copy.kind, copy.x, copy.y), (Kind::Instance, 230., 5.));
    assert_eq!(copy.master.as_deref(), Some("Card"));
}

/// People can send some frames and keep working on the others in Ink.
#[test]
fn only_the_chosen_frames_go_to_figma() {
    let frame = |id: &str| shape(id, Kind::Frame, json!({"width": 80., "height": 60.}));
    let mut shared = Shared::new(design(vec![(frame("Done"), None), (frame("Draft"), None)]));
    shared.only = Some(["Done".to_owned()].into());
    let (_, offer) = shared.sync(None);
    let sent: Vec<_> = offer.edits.iter().map(|edit| edit.id.as_str()).collect();
    assert_eq!(sent, ["Done"]);
    let (_, rest) = shared.take(&offer);
    assert!(rest.edits.is_empty() && rest.stays.is_empty(), "{rest:?}");

    // What is new in a chosen frame follows, and a new frame waits for someone to choose it.
    let new = |id: &str, parent: Option<&str>| Command::Create {
        node: Node {
            page_id: shared.page.clone(),
            ..frame(id)
        },
        parent: parent.map(str::to_owned),
        index: None,
    };
    let commands = vec![new("Button", Some("Done")), new("Other", None)];
    apply(&mut shared.engine, "human", commands);
    let (_, offer) = shared.sync(None);
    let sent: Vec<_> = offer.edits.iter().map(|edit| edit.id.as_str()).collect();
    assert_eq!(sent, ["Button"]);
    assert!(offer.stays.is_empty());
}

/// What Figma has nothing like is listed, so nobody takes the page there for the whole design.
#[test]
fn what_figma_cannot_show_is_listed() {
    let grid = shape(
        "Grid",
        Kind::Frame,
        json!({"width": 80., "height": 60., "layout": {"direction": "grid", "gap": 4.}}),
    );
    let cell = shape(
        "Cell",
        Kind::Rectangle,
        json!({"width": 20., "height": 20.}),
    );
    let mut shared = Shared::new(design(vec![(grid, None), (cell, Some("Grid"))]));
    let (_, offer) = shared.sync(None);
    assert!(offer.edits[0].value["layer"]["layout"].is_null());
    let (plan, rest) = shared.take(&offer);
    assert!(
        plan.commands.is_empty() && rest.edits.is_empty(),
        "{:?} {rest:?}",
        plan.commands
    );
    assert_eq!(stays(&rest), [("Grid", "layout settings")]);
}
