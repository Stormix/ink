//! HTML with real layout: the same design gives the same code, rows and columns become flex, and
//! only layers that Ink places by their own position are positioned in the page.

use ink_model::{Direction, Document, Fill, Kind, Layout, Node, Sizing};
use ink_scene::{CodeOptions, CodeStyle, code, resolve};
use tear_pbt::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Arbitrary)]
enum Flow {
    Row,
    Column,
    Grid,
    Free,
}

#[derive(Clone, Debug, Arbitrary)]
struct Leaf {
    #[arbitrary(with = gens::u8_range(1..=80))]
    width: u8,
    #[arbitrary(with = gens::u8_range(1..=80))]
    height: u8,
    fills: bool,
    absolute: bool,
    hidden: bool,
}

#[derive(Clone, Debug, Arbitrary)]
struct Frame {
    flow: Flow,
    wraps: bool,
    #[arbitrary(with = gens::u8_range(0..=12))]
    gap: u8,
    #[arbitrary(with = gens::u8_range(0..=12))]
    padding: u8,
    #[arbitrary(with = gens::u8_range(1..=4))]
    columns: u8,
    #[arbitrary(with = gens::vec(Leaf::arbitrary(), 0..=5))]
    leaves: Vec<Leaf>,
}

fn board(frame: &Frame) -> Document {
    let mut document = Document {
        id: "board".into(),
        ..Document::default()
    };
    let grid = frame.flow == Flow::Grid;
    let mut root = Node {
        id: "f".into(),
        name: "Frame".into(),
        kind: Kind::Frame,
        width: 320.,
        height: 240.,
        fill: Some(Fill::Solid {
            color: "#F2F4F7".into(),
        }),
        layout: Layout {
            direction: match frame.flow {
                Flow::Row => Direction::Row,
                Flow::Column => Direction::Column,
                Flow::Grid => Direction::Grid,
                Flow::Free => Direction::Free,
            },
            wrap: frame.wraps,
            gap: frame.gap.into(),
            padding: [frame.padding.into(); 4],
            columns: grid.then_some(frame.columns.into()),
            ..Layout::default()
        },
        ..Node::default()
    };
    for (index, leaf) in frame.leaves.iter().enumerate() {
        let mut node = Node {
            id: format!("f-{index}"),
            name: format!("Leaf {index}"),
            x: f32::from(leaf.width),
            y: f32::from(leaf.height),
            width: leaf.width.into(),
            height: leaf.height.into(),
            width_mode: if leaf.fills { Sizing::Fill } else { Sizing::Fixed },
            visible: !leaf.hidden,
            fill: Some(Fill::Solid {
                color: "#2563EB".into(),
            }),
            ..Node::default()
        };
        node.flow.absolute = leaf.absolute;
        root.children.push(node.id.clone());
        document.nodes.insert(node.id.clone(), node);
    }
    document.roots.push(root.id.clone());
    document.nodes.insert(root.id.clone(), root);
    document.validate().unwrap();
    document
}

fn options(tailwind: bool) -> CodeOptions {
    CodeOptions {
        style: if tailwind {
            CodeStyle::Tailwind
        } else {
            CodeStyle::Css
        },
        ..CodeOptions::default()
    }
}

#[tear_pbt::test]
fn the_same_design_gives_the_same_code(frame: Frame, tailwind: bool) {
    let mut document = board(&frame);
    let first = code(&document, &resolve(&document), &["f"], options(tailwind)).unwrap();
    // A later revision of the same layers reads the same, so only real changes show in a diff.
    document.revision += 7;
    let again = code(&document, &resolve(&document), &["f"], options(tailwind)).unwrap();
    assert_eq!(first.markup, again.markup);
    assert_eq!(first.warnings, again.warnings);
}

#[tear_pbt::test]
fn rows_columns_and_grids_keep_their_layout(frame: Frame) {
    let document = board(&frame);
    let css = code(&document, &resolve(&document), &["f"], options(false)).unwrap();
    let has = |text: &str| css.markup.contains(text);
    match frame.flow {
        Flow::Row => assert!(has("display: flex;") && !has("flex-direction: column;")),
        Flow::Column => assert!(has("display: flex;") && has("flex-direction: column;")),
        Flow::Grid => {
            let columns = format!("repeat({},minmax(0,1fr))", frame.columns);
            assert!(has("display: grid;") && has(&columns));
        }
        Flow::Free => assert!(!has("display: flex;") && !has("display: grid;")),
    }
    let wraps = frame.wraps && matches!(frame.flow, Flow::Row | Flow::Column);
    assert_eq!(has("flex-wrap: wrap;"), wraps);

    let tailwind = code(&document, &resolve(&document), &["f"], options(true)).unwrap();
    let class = match frame.flow {
        Flow::Row | Flow::Column => "flex",
        Flow::Grid => "grid",
        Flow::Free => "relative",
    };
    let root = tailwind.markup.split("<body>").nth(1).unwrap();
    let classes = root.split("class=\"").nth(1).unwrap().split('"').next().unwrap();
    let laid_out = frame.flow != Flow::Free || frame.leaves.iter().any(|leaf| !leaf.hidden);
    assert_eq!(classes.split(' ').any(|own| own == class), laid_out);
}

#[tear_pbt::test]
fn only_layers_with_their_own_place_are_positioned(frame: Frame) {
    let document = board(&frame);
    let made = code(&document, &resolve(&document), &["f"], options(false)).unwrap();
    let free = frame.flow == Flow::Free;
    let expected: Vec<String> = frame
        .leaves
        .iter()
        .enumerate()
        .filter(|(_, leaf)| !leaf.hidden && (free || leaf.absolute))
        .map(|(index, _)| format!("f-{index}"))
        .collect();
    let reported: Vec<String> = made.report.absolute.iter().map(|layer| layer.id.clone()).collect();
    assert_eq!(reported, expected);
    // Layers with the same styles share a class, so count elements and not rules.
    assert_eq!(made.markup.contains("position: absolute;"), !expected.is_empty());
    let shown = frame.leaves.iter().filter(|leaf| !leaf.hidden).count();
    assert_eq!(made.markup.matches("<div").count(), shown + 1);
}
