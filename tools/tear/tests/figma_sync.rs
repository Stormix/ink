//! Layers sent by the Ink plugin in Figma.

use ink_engine::Engine;
use ink_model::{Batch, Command, Direction, Document, Kind, Node, Patch, Sizing};
use ink_pen::figma::{
    live,
    merge::{self, About, Plan},
};
use serde_json::{Value, json};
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
    let sent = json!({
        "version": live::VERSION, "file": "Site", "fileId": "a1", "page": "Home", "pageId": "0:1",
        "layers": layers, "order": order,
    });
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
                    more["text"] = json!({"segments": parts});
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
        let order = next.iter().map(|layer| layer["id"].clone()).collect();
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
