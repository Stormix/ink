//! Spans, lists and paragraphs keep to the text they were given for, and shaping them agrees with
//! shaping plain text wherever they change nothing.

use ink_engine::Engine;
use ink_model::{
    Batch, Command, Document, Kind, ListMarker, Node, Patch, Sizing, TextList, TextSpan,
};
use ink_owner::{Library, Reopen};
use ink_scene::{
    resolve,
    text::{Block, Fonts},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tear_pbt::prelude::*;

#[path = "rich_text/figma.rs"]
mod figma;
#[path = "../../../crates/ink-desktop/src/typography/studio/matching.rs"]
mod matching;
#[path = "../../../crates/ink-desktop/src/typography/studio/preview.rs"]
mod preview;

fn update(id: &str, patch: Patch) -> Vec<Command> {
    vec![Command::Update {
        id: id.into(),
        patch,
    }]
}

#[tear_pbt::test]
fn a_font_preview_keeps_the_original_until_apply(words: bool, stale: bool, pair: bool, narrow: u8) {
    use matching::Role;
    let mut node = layer("Paris → Wien · Départ 東京");
    node.fill = Some(ink_model::Fill::Solid {
        color: "#20344A".into(),
    });
    node.font_family = "serif, sans-serif".into();
    node.width_mode = Sizing::Fixed;
    node.width = 76. + f32::from(narrow % 48);
    node.height_mode = Sizing::Fixed;
    node.height = 8.;
    node.y = 48.;
    node.typography.spans.push(TextSpan {
        start: 0,
        end: 5,
        font_weight: Some(700),
        italic: Some(true),
        ..Default::default()
    });
    let mut heading = layer("Night train");
    heading.id = "heading".into();
    heading.font_size = 28.;
    let frame = Node {
        id: "frame".into(),
        kind: Kind::Frame,
        width: 152.,
        height: 120.,
        children: vec!["heading".into(), "text".into()],
        ..Node::default()
    };
    let mut doc = board(frame);
    doc.nodes.insert(heading.id.clone(), heading);
    doc.nodes.insert(node.id.clone(), node);
    let owner = ink_owner::Owner::new(doc).unwrap();
    let original = owner.snapshot().document;
    let page = &original.pages[0].id;
    let before = resolve(&original);
    let selection = vec![(if words { "text" } else { "frame" }).to_owned()];
    let targets = preview::targets(&before, &selection, words.then_some(0..5));
    prop_assert_eq!(targets.len(), if words { 1 } else { 2 });
    let change_heading = pair && !words;
    let changes = preview::changes(
        &before,
        &targets,
        |role| match role {
            Role::Heading => change_heading.then(|| "serif".into()),
            Role::Body => Some("monospace".into()),
        },
        update,
    );
    prop_assert_eq!(changes.commands.len(), 1 + usize::from(change_heading));
    let batch = Batch {
        author: "human".into(),
        request_id: "fonts".into(),
        base_revision: original.revision,
        label: "Apply fonts".into(),
        commands: changes.commands,
    };
    let proof = preview::render(
        original.clone(),
        page,
        &before,
        &selection,
        &targets,
        batch.clone(),
    )
    .unwrap();
    prop_assert!(proof.overflow > 0);
    prop_assert!(proof.picture.width > 0 && proof.picture.height > 0);
    prop_assert!(proof.picture.rgba.chunks_exact(4).any(|p| p[3] != 0));
    prop_assert_eq!(original.revision, owner.revision());
    prop_assert!(owner.history().is_empty());
    if stale {
        let concurrent = Batch {
            author: "agent".into(),
            request_id: "change".into(),
            commands: update("heading", patch(json!({"name":"New heading"}))),
            ..batch.clone()
        };
        owner.apply_on(page, concurrent).unwrap();
        prop_assert!(owner.apply_current(page, batch, None).is_err());
        prop_assert_eq!(
            &owner.snapshot().document.nodes["text"],
            &original.nodes["text"]
        );
        return;
    }
    owner.apply_current(page, batch, None).unwrap();
    let changed = owner.snapshot().document;
    if change_heading {
        prop_assert_eq!(changed.nodes["heading"].family(), Some("serif"));
    } else {
        prop_assert_eq!(&changed.nodes["heading"], &original.nodes["heading"]);
    }
    let text = &changed.nodes["text"];
    let first = text.styles_in(&(0..5));
    prop_assert_eq!(first[0].family, "monospace, sans-serif");
    prop_assert_eq!(first[0].weight, 700);
    prop_assert!(first[0].italic);
    if words {
        prop_assert_eq!(&text.font_family, &original.nodes["text"].font_family);
        prop_assert_eq!(text.styles_in(&(6..9))[0].family, "serif, sans-serif");
    } else {
        prop_assert_eq!(&text.typography, &original.nodes["text"].typography);
    }
    let after = resolve(&changed);
    let block = after.get("text").unwrap().text.as_ref().unwrap();
    let old = before.get("text").unwrap().text.as_ref().unwrap();
    let breaks = |block: &Block| {
        block
            .lines
            .iter()
            .map(|line| line.range.clone())
            .collect::<Vec<_>>()
    };
    let heading_breaks =
        |scene: &ink_scene::Scene| breaks(scene.get("heading").unwrap().text.as_ref().unwrap());
    prop_assert_eq!(
        proof.rewrapped,
        usize::from(breaks(old) != breaks(block))
            + usize::from(heading_breaks(&before) != heading_breaks(&after))
    );
    let glyphs: usize = targets
        .iter()
        .map(|target| {
            let b = after.get(&target.id).unwrap().text.as_ref().unwrap();
            b.missing + b.unpainted
        })
        .sum();
    prop_assert_eq!(proof.missing, glyphs);
    owner.undo("human", "undo-fonts", None, true).unwrap();
    prop_assert_eq!(&owner.snapshot().document.nodes, &original.nodes);
}

#[test]
fn shared_fonts_survive_a_pair_preview() {
    use ink_model::{Style, StyleKind, Term, Variable, VariableKind};
    let mut doc = board(layer("Departure"));
    let style = Style::of(&doc.nodes["text"], StyleKind::Text, &doc.design);
    doc.design.styles.insert("Title".into(), style);
    let title = doc.nodes.get_mut("text").unwrap();
    title.design.styles.insert(StyleKind::Text, "Title".into());
    let mut body = layer("Arrival");
    body.id = "body".into();
    body.design
        .bindings
        .insert("font_family".into(), "Family".into());
    doc.design.variables.insert(
        "Family".into(),
        Variable::new(VariableKind::Text, Term::Text("serif".into())),
    );
    doc.roots.push(body.id.clone());
    doc.nodes.insert(body.id.clone(), body);
    doc.validate().unwrap();
    let scene = resolve(&doc);
    let targets = preview::targets(&scene, &doc.roots, None);
    let changes = preview::changes(&scene, &targets, |_| Some("monospace".into()), update);
    assert_eq!((changes.shared, changes.bound), (1, 1));
    assert!(changes.commands.is_empty());
}

fn layer(text: &str) -> Node {
    Node {
        id: "text".into(),
        name: "text".into(),
        kind: Kind::Text,
        text: text.into(),
        width_mode: Sizing::Fit,
        height_mode: Sizing::Fit,
        ..Node::default()
    }
}

fn board(node: Node) -> Document {
    Document {
        id: "board".into(),
        roots: vec![node.id.clone()],
        nodes: [(node.id.clone(), node)].into_iter().collect(),
        ..Document::default()
    }
}

fn block(node: Node) -> Arc<Block> {
    let scene = resolve(&board(node));
    scene.get("text").unwrap().text.clone().unwrap()
}

fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

fn letters(bytes: &[u8]) -> String {
    bytes.iter().map(|b| char::from(b'a' + b % 26)).collect()
}

/// Digits and characters that take two units in JavaScript.
fn digits(bytes: &[u8]) -> String {
    let char = |b: &u8| match b % 12 {
        10 => '𝟙',
        11 => 'é',
        digit => char::from(b'0' + digit),
    };
    bytes.iter().map(char).collect()
}

/// At most six lines of up to four words.
fn lines(shape: &[u8]) -> String {
    let words = |b: &u8| vec!["word"; usize::from(b % 5)].join(" ");
    let lines: Vec<_> = shape.iter().take(6).map(words).collect();
    lines.join("\n")
}

fn patch(value: Value) -> Patch {
    value.as_object().unwrap().clone()
}

/// The part of a text a span covers, read the way JavaScript would.
fn covered(node: &Node, span: &TextSpan) -> String {
    let units: Vec<u16> = node.text.encode_utf16().collect();
    String::from_utf16(&units[span.start as usize..span.end as usize]).unwrap()
}

#[tear_pbt::test]
fn a_span_stays_on_its_words(before: Vec<u8>, marked: Vec<u8>, after: Vec<u8>, at: u8, typed: u8) {
    let (before, after) = (digits(&before), digits(&after));
    let marked = format!("m{}", letters(&marked));
    let mut node = layer(&format!("{before}{marked}{after}"));
    let start = units(&before);
    node.typography.spans = vec![TextSpan {
        start,
        end: start + units(&marked),
        font_weight: Some(700),
        ..TextSpan::default()
    }];

    // Right after the span, typing continues it instead.
    let typed = "#".repeat(usize::from(typed % 4) + 1);
    let mut rest: Vec<String> = [&before, &after]
        .map(|text| text.chars().collect::<Vec<_>>())
        .iter()
        .enumerate()
        .flat_map(|(side, chars)| {
            let typed = &typed;
            let (before, marked, after) = (&before, &marked, &after);
            (side..=chars.len()).map(move |cut| {
                let split = |text: &str| {
                    let head: String = text.chars().take(cut).collect();
                    let tail: String = text.chars().skip(cut).collect();
                    format!("{head}{typed}{tail}")
                };
                match side {
                    0 => format!("{}{marked}{after}", split(before)),
                    _ => format!("{before}{marked}{}", split(after)),
                }
            })
        })
        .collect();
    // In front of the first character it continues the span as well.
    if before.is_empty() {
        rest.remove(0);
    }
    if rest.is_empty() {
        return;
    }
    let new = rest.swap_remove(usize::from(at) % rest.len());
    let edited = node.patched(&patch(json!({ "text": new }))).unwrap();
    prop_assert_eq!(covered(&edited, &edited.typography.spans[0]), marked);

    let back = edited
        .patched(&patch(json!({ "text": node.text })))
        .unwrap();
    prop_assert_eq!(&back.typography, &node.typography);
}

#[tear_pbt::test]
fn typing_in_a_span_continues_it(before: Vec<u8>, marked: Vec<u8>, at: u8) {
    let before = digits(&before);
    let marked = format!("m{}", letters(&marked));
    let mut node = layer(&format!("{before}{marked}"));
    let start = units(&before);
    node.typography.spans = vec![TextSpan {
        start,
        end: start + units(&marked),
        italic: Some(true),
        ..TextSpan::default()
    }];
    let cut = 1 + usize::from(at) % marked.len();
    let longer = format!("{}#{}", &marked[..cut], &marked[cut..]);
    node.set_text(format!("{before}{longer}"));
    prop_assert_eq!(covered(&node, &node.typography.spans[0]), longer);
    node.set_text(before);
    prop_assert!(node.typography.spans.is_empty());
}

#[tear_pbt::test]
fn segments_and_paragraphs_cover_any_text(text: String, places: Vec<[u8; 2]>) {
    let mut node = layer(&text);
    let range = |[start, length]: [u8; 2]| {
        let start = u32::from(start);
        (start, start + u32::from(length) + 1)
    };
    for (index, place) in places.iter().take(12).enumerate() {
        let (start, end) = range(*place);
        node.typography.spans.push(TextSpan {
            start,
            end,
            font_weight: Some(100 + index as u16),
            ..TextSpan::default()
        });
        node.typography.lists.push(TextList {
            start,
            end: Some(end),
            ..TextList::default()
        });
    }
    node.typography.validate().unwrap();
    let mut at = 0;
    for (range, _) in node.segments() {
        prop_assert_eq!(range.start, at);
        prop_assert!(range.end > range.start && text.is_char_boundary(range.end));
        at = range.end;
    }
    prop_assert_eq!(at, text.len());

    let paragraphs = node.paragraphs();
    let mut at = 0;
    for paragraph in &paragraphs {
        prop_assert_eq!(paragraph.range.start, at);
        prop_assert!(!text[paragraph.range.clone()].contains('\n'));
        at = paragraph.next;
    }
    prop_assert_eq!(at, text.len());
    prop_assert_eq!(paragraphs.len(), text.matches('\n').count() + 1);
}

#[tear_pbt::test]
fn colors_never_move_glyphs(shape: Vec<u8>, from: u8, length: u8, underline: bool) {
    let mut plain = layer(&lines(&shape));
    plain.typography.underline = underline;
    let mut colored = plain.clone();
    let start = u32::from(from % 32);
    colored.typography.spans = vec![TextSpan {
        start,
        end: start + u32::from(length % 32) + 1,
        color: Some("#FF0000".into()),
        ..TextSpan::default()
    }];
    let (plain, colored) = (block(plain), block(colored));
    prop_assert_eq!([plain.width, plain.height], [colored.width, colored.height]);
    prop_assert_eq!(plain.lines.len(), colored.lines.len());
    for (a, b) in plain.lines.iter().zip(&colored.lines) {
        prop_assert_eq!(&a.range, &b.range);
        prop_assert_eq!([a.x, a.baseline, a.width], [b.x, b.baseline, b.width]);
    }
    if !underline {
        prop_assert_eq!(&plain.outline, &colored.outline);
        // Every glyph is painted once, by the layer or by the span.
        let parts = colored.tints.iter().map(|tint| tint.outline.len());
        let parts = parts.sum::<usize>() + colored.filled().map_or(0, |path| path.len());
        prop_assert_eq!(parts, plain.outline.as_ref().map_or(0, |path| path.len()));
    }
}

#[tear_pbt::test]
fn paragraph_spacing_only_adds_space(shape: Vec<u8>, spacing: u8) {
    let mut node = layer(&lines(&shape));
    let close = block(node.clone());
    let spacing = f32::from(spacing % 64) + 1.;
    node.typography.paragraph_spacing = spacing;
    let apart = block(node);
    prop_assert_eq!(close.lines.len(), apart.lines.len());
    for (index, (a, b)) in close.lines.iter().zip(&apart.lines).enumerate() {
        prop_assert_eq!(&a.range, &b.range);
        prop_assert!((b.baseline - a.baseline - spacing * index as f32).abs() < 0.1);
        prop_assert!((a.x - b.x).abs() < 0.1);
    }
    let gaps = spacing * (close.lines.len() - 1) as f32;
    prop_assert!((apart.height - close.height - gaps).abs() < 0.1);
}

#[tear_pbt::test]
fn a_nested_list_leaves_the_count_alone(counts: [u8; 3], first: u8) {
    let [before, inside, after] = counts.map(|count| usize::from(count % 5) + 1);
    let mut node = layer(&vec!["item"; before + inside + after].join("\n"));
    let line = units("item\n");
    node.typography.lists = vec![
        TextList {
            marker: ListMarker::Number,
            first: u32::from(first),
            ..TextList::default()
        },
        TextList {
            start: line * before as u32,
            end: Some(line * (before + inside) as u32),
            marker: ListMarker::Letter,
            level: 1,
            ..TextList::default()
        },
    ];
    let labels: Vec<_> = node
        .paragraphs()
        .into_iter()
        .map(|paragraph| paragraph.item.unwrap().label)
        .collect();
    let number = |position: usize| format!("{}.", usize::from(first) + position);
    let letter = |position: usize| format!("{}.", char::from(b'a' + position as u8));
    let want: Vec<_> = (0..before)
        .map(number)
        .chain((0..inside).map(letter))
        .chain((before..before + after).map(number))
        .collect();
    prop_assert_eq!(labels, want);

    let block = block(node);
    let outer = block.lines[0].x;
    prop_assert!(outer > 0.);
    for (index, line) in block.lines.iter().enumerate() {
        if (before..before + inside).contains(&index) {
            prop_assert!(line.x > outer);
        } else {
            prop_assert!((line.x - outer).abs() < 0.1);
        }
    }
}

#[tear_pbt::test]
fn small_caps_keep_the_text(shape: Vec<u8>) {
    let mut node = layer(&format!("Straße é {}", lines(&shape)));
    let plain = block(node.clone());
    node.typography.small_caps = true;
    let small = block(node);
    prop_assert_eq!(plain.lines.len(), small.lines.len());
    for (a, b) in plain.lines.iter().zip(&small.lines) {
        prop_assert_eq!(&a.text, &b.text);
    }
    if plain.outline.is_some() {
        prop_assert!(plain.outline != small.outline);
    }
}

/// Bahnschrift comes with Windows. Elsewhere there is no variable font to count on.
#[tear_pbt::test]
fn an_axis_changes_the_glyphs(letters_in: Vec<u8>) {
    if !Fonts::system().has("Bahnschrift") {
        return;
    }
    let mut node = layer(&format!("m{}", letters(&letters_in)));
    node.font_family = "Bahnschrift".into();
    let normal = block(node.clone());
    node.typography.axes = [("wdth".to_owned(), 75.)].into_iter().collect();
    let narrow = block(node);
    prop_assert!(narrow.width < normal.width);
}

#[tear_pbt::test]
fn undoing_a_text_edit_restores_its_spans(marked: Vec<u8>, new: Vec<u8>) {
    let marked = format!("m{}", letters(&marked));
    let mut node = layer(&format!("{marked} rest"));
    node.typography.spans = vec![TextSpan {
        start: 0,
        end: units(&marked),
        color: Some("#00FF00".into()),
        ..TextSpan::default()
    }];
    let before = node.clone();
    let mut engine = Engine::new(board(node)).unwrap();
    let edit = Batch {
        author: "a".into(),
        request_id: "edit".into(),
        base_revision: engine.document().revision,
        label: "Edit".into(),
        commands: vec![Command::Update {
            id: "text".into(),
            patch: patch(json!({ "text": digits(&new) })),
        }],
    };
    let change = engine.apply(edit).unwrap();
    engine
        .undo("a", "undo", Some(change.revision), false)
        .unwrap();
    prop_assert_eq!(&engine.document().nodes["text"], &before);
}

#[tear_pbt::test]
fn rich_text_survives_saving(shape: Vec<u8>, size: u8, tags: [u8; 2]) {
    let mut node = layer(&format!("Title\n{}", lines(&shape)));
    let plain = serde_json::to_value(&node.typography).unwrap();
    for key in [
        "small_caps",
        "paragraph_spacing",
        "axes",
        "features",
        "spans",
        "lists",
    ] {
        // Older versions of Ink refuse keys they don't know.
        prop_assert!(plain.get(key).is_none());
    }
    let change = json!({ "typography": {
        "small_caps": true,
        "paragraph_spacing": f32::from(size) / 4.,
        "axes": { "wdth": f32::from(tags[0]) },
        "features": { "tnum": 1, "ss01": u16::from(tags[1]) },
        "spans": [{ "start": 0, "end": 5, "color": "tomato", "font_size": 24, "features": { "zero": 1 } }],
        "lists": [{ "start": 6, "marker": "number", "first": 3 }],
    }});
    node = node.patched(&patch(change)).unwrap();
    let color = node.typography.spans[0].color.as_deref();
    prop_assert_eq!(color, Some("#FF6347"));

    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let owner = library.create(board(node.clone())).unwrap();
    let left = owner.close_for_restart().unwrap();
    drop(owner);
    let Reopen::Stored(place) = left else {
        panic!("the design was not kept");
    };
    let opened = library.open(&place).unwrap().snapshot();
    prop_assert_eq!(&opened.document.nodes["text"], &node);
}

/// Styling words changes them and nothing else, however the spans before overlapped.
#[tear_pbt::test]
fn restyling_words_leaves_the_rest(text: String, places: Vec<[u8; 2]>, chosen: [u8; 2]) {
    let mut node = layer(&text);
    for (index, [start, length]) in places.iter().take(8).enumerate() {
        node.typography.spans.push(TextSpan {
            start: u32::from(*start),
            end: u32::from(*start) + u32::from(*length) + 1,
            font_weight: (index % 2 == 0).then_some(500 + index as u16),
            italic: (index % 3 == 0).then_some(true),
            ..TextSpan::default()
        });
    }
    let place = |at: u8| text.floor_char_boundary(usize::from(at) % (text.len() + 1));
    let [a, b] = chosen.map(place);
    let part = a.min(b)..a.max(b);
    let looks = |node: &Node| -> Vec<(u16, bool, f32)> {
        let segments = node.segments().into_iter();
        let bytes = segments.flat_map(|(range, style)| {
            range.map(move |_| (style.weight, style.italic, style.size))
        });
        bytes.collect()
    };
    let before = looks(&node);
    node.typography.spans = node.restyled(&part, |span| span.font_size = Some(40.));
    node.typography.validate().unwrap();
    let after = looks(&node);
    for (byte, (before, after)) in before.iter().zip(&after).enumerate() {
        let size = if part.contains(&byte) { 40. } else { before.2 };
        prop_assert_eq!(*after, (before.0, before.1, size));
    }
    let spans = &node.typography.spans;
    prop_assert!(spans.windows(2).all(|pair| pair[0].end <= pair[1].start));

    let size = node.font_size;
    node.typography.spans = node.restyled(&part, |span| span.font_size = Some(size));
    prop_assert_eq!(looks(&node), before);
}

/// List buttons change the paragraphs they are used on, and the others keep their markers.
#[tear_pbt::test]
fn a_list_changes_only_its_paragraphs(steps: Vec<[u8; 4]>) {
    let mut node = layer(&["item"; 6].join("\n"));
    let mut want = [None; 6];
    for [from, to, marker, level] in steps.into_iter().take(12) {
        let [from, to] = [from, to].map(|at| usize::from(at % 6));
        let (from, to) = (from.min(to), from.max(to));
        let list = match marker % 4 {
            0 => None,
            1 => Some(ListMarker::Bullet),
            2 => Some(ListMarker::Number),
            _ => Some(ListMarker::Letter),
        };
        let list = list.map(|marker| (marker, level % 3));
        node.typography.lists = node.relisted(Some(&(from * 5..to * 5 + 4)), list);
        node.typography.validate().unwrap();
        want[from..=to].fill(list);
        let lists = &node.typography.lists;
        let now: Vec<_> = node
            .paragraphs()
            .into_iter()
            .map(|paragraph| {
                let list = &lists[paragraph.item?.list];
                Some((list.marker, list.level))
            })
            .collect();
        prop_assert_eq!(&now[..], &want[..]);
    }
}

/// The caret goes where the pointer was, and moving over lines comes back.
#[tear_pbt::test]
fn a_caret_is_found_where_it_shows(shape: Vec<u8>, at: u8, size: u8, width: u8) {
    let mut node = layer(&format!("first {}", lines(&shape)));
    node.width_mode = Sizing::Fixed;
    node.width = 60. + f32::from(width);
    node.typography.spans = vec![TextSpan {
        start: 2,
        end: 9,
        font_size: Some(8. + f32::from(size % 40)),
        ..TextSpan::default()
    }];
    node.typography.lists = vec![TextList {
        marker: ListMarker::Number,
        ..TextList::default()
    }];
    let text = node.text.clone();
    let document = board(node);
    let scene = resolve(&document);
    let item = scene.get("text").unwrap();
    let carets = Fonts::system().carets(&item.node, item.local).unwrap();
    let byte = usize::from(at) % (text.len() + 1);
    let place = carets.at(byte, item.node.font_size);
    let middle = ink_model::Point {
        x: place.x,
        y: place.y + place.height * 0.75,
    };
    let found = carets.at(carets.nearest(middle), item.node.font_size);
    prop_assert!((found.x - place.x).abs() < 0.5);

    let edges = carets.edges(byte);
    prop_assert!(edges.start <= byte && edges.end <= text.len());
    prop_assert_eq!(carets.beside(0, false, 0.), 0);
    let end = carets.beside(text.len(), true, 0.);
    prop_assert_eq!(end, text.len());
}
