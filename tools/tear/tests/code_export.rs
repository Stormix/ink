//! HTML with real layout: the same design gives the same code, rows and columns become flex, and
//! only layers that Ink places by their own position are positioned in the page.

#[path = "large_files/board.rs"]
mod shared;

use std::{fs, io::Cursor, path::Path};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{
    Asset, ColumnTrack, Command, Comment, DEFAULT_PAGE, Direction, Document, DocumentFont, Fill,
    Kind, Layout, Node, Sizing,
};
use ink_owner::{Library, Owner, ready::read_folder};
use ink_review::handoff::Target;
use ink_scene::{CodeOptions, CodeStyle, code, resolve, screenshot::Settings};
use serde_json::json;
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
            width_mode: if leaf.fills {
                Sizing::Fill
            } else {
                Sizing::Fixed
            },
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
    let classes = root
        .split("class=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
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
    let reported: Vec<String> = made
        .report
        .absolute
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    assert_eq!(reported, expected);
    // Layers with the same styles share a class, so count elements and not rules.
    assert_eq!(
        made.markup.contains("position: absolute;"),
        !expected.is_empty()
    );
    let shown = frame.leaves.iter().filter(|leaf| !leaf.hidden).count();
    assert_eq!(made.markup.matches("<div").count(), shown + 1);
}

#[test]
fn an_agent_can_replace_a_capped_grid_and_export_its_tracks() {
    let mut document = board(&Frame {
        flow: Flow::Grid,
        wraps: false,
        gap: 8,
        padding: 0,
        columns: 3,
        leaves: vec![Leaf {
            width: 10,
            height: 10,
            fills: true,
            absolute: false,
            hidden: false,
        }],
    });
    document.nodes.get_mut("f").unwrap().layout.min_column = Some(80.);
    document.nodes.get_mut("f-0").unwrap().flow.column_span = 3;
    let owner = Owner::new(document).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let group = format!(
        "tear-grid-{}-{}",
        std::process::id(),
        name.trim_start_matches('.')
    );
    let _server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();
    let export = |styles: &str| {
        let file = agent
            .call(
                "export",
                json!({ "document_id": "board", "node_ids": ["f"], "format": "html", "styles": styles }),
            )
            .unwrap();
        String::from_utf8(STANDARD.decode(file["data"].as_str().unwrap()).unwrap()).unwrap()
    };
    assert!(
        export("css")
            .contains("repeat(auto-fill,minmax(min(100%,max(80px,(100% - 16px) / 3)),1fr))")
    );
    assert!(export("tailwind").contains(
        "grid-cols-[repeat(auto-fill,minmax(min(100%,max(80px,(100%_-_16px)_/_3)),1fr))]"
    ));

    let tracks = json!([{ "px": 240.0 }, { "fr": 1.0 }]);
    let update = |request: &str, layout: serde_json::Value| {
        agent.call(
            "apply",
            json!({
                "document_id": "board", "request_id": request, "base_revision": owner.revision(),
                "label": "Set grid columns",
                "commands": [{ "op": "update", "id": "f", "patch": { "layout": layout } }],
            }),
        )
    };
    let before = owner.revision();
    for field in ["columns", "min_column"] {
        let mut layout = json!({ "direction": "grid", "tracks": tracks });
        layout[field] = json!(2);
        assert!(update(field, layout).is_err());
        assert_eq!(owner.revision(), before);
    }
    update("sidebar", json!({ "direction": "grid", "tracks": tracks })).unwrap();
    let tree = agent
        .call(
            "inspect",
            json!({ "document_id": "board", "node_ids": ["f"] }),
        )
        .unwrap();
    assert_eq!(tree["nodes"][0]["layout"]["tracks"], tracks);
    let css = export("css");
    assert!(css.contains("grid-template-columns: 240px minmax(0,1fr);"));
    assert!(css.contains("grid-column: 1 / -1;"));
    let tailwind = export("tailwind");
    assert!(tailwind.contains("grid-cols-[240px_minmax(0,1fr)]"));
    assert!(tailwind.contains("col-span-full"));
}

#[test]
fn fractions_share_all_remaining_space_even_when_their_sum_is_below_one() {
    use ColumnTrack::{Fr, Px};

    let mut document = board(&Frame {
        flow: Flow::Grid,
        wraps: false,
        gap: 0,
        padding: 0,
        columns: 3,
        leaves: vec![],
    });
    document.version = 2;
    let layout = &mut document.nodes.get_mut("f").unwrap().layout;
    layout.columns = None;
    layout.tracks = Some(vec![Fr(0.125), Px(20.5), Fr(0.375)]);
    document.validate().unwrap();
    let scene = resolve(&document);
    let css = code(&document, &scene, &["f"], options(false)).unwrap();
    assert!(
        css.markup
            .contains("minmax(0,0.25fr) 20.5px minmax(0,0.75fr)")
    );
    let tailwind = code(&document, &scene, &["f"], options(true)).unwrap();
    assert!(
        tailwind
            .markup
            .contains("grid-cols-[minmax(0,0.25fr)_20.5px_minmax(0,0.75fr)]")
    );
}

fn image_asset(color: [u8; 3]) -> Asset {
    let image = image::RgbImage::from_pixel(2, 2, image::Rgb(color));
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Asset {
        mime: "image/png".into(),
        data: bytes.into_inner().into(),
    }
}

fn handoff_board() -> Document {
    let mut doc = shared::board();
    doc.nodes.get_mut("a").unwrap().name = "Checkout".into();
    doc.nodes.get_mut("b-text").unwrap().text = "Private sibling".into();
    doc.nodes.get_mut("c-text").unwrap().text = "Private page".into();
    doc.comments.push(Comment {
        id: "request".into(),
        author: "Designer".into(),
        session: "human".into(),
        node_id: Some("a".into()),
        text: "Private discussion".into(),
        ..Comment::default()
    });
    for (layer, id, rgb) in [
        ("a-box", "cover", [10, 20, 30]),
        ("c-box", "private-image", [40, 50, 60]),
    ] {
        doc.assets.insert(id.into(), image_asset(rgb));
        doc.nodes.get_mut(layer).unwrap().fill = Some(Fill::Image {
            asset: id.into(),
            fit: Default::default(),
        });
    }
    let font = include_bytes!("../../../crates/ink-desktop/assets/fonts/FamiljenGrotesk.ttf");
    doc.assets.insert(
        "typeface".into(),
        Asset {
            mime: "font/ttf".into(),
            data: font.as_slice().into(),
        },
    );
    let family = "Familjen Grotesk";
    doc.fonts.push(DocumentFont {
        asset: "typeface".into(),
        family: family.into(),
        weight: 400,
        file: "C:/Private/fonts/Family.ttf".into(),
        ..DocumentFont::default()
    });
    doc.nodes.get_mut("a-text").unwrap().font_family = family.into();
    doc.validate().unwrap();
    doc
}

#[test]
fn a_handoff_tracks_shared_sources_but_ignores_unrelated_page_edits() {
    let doc = handoff_board();
    let (target, _) = Target::freeze(
        &doc,
        &resolve(&doc),
        DEFAULT_PAGE,
        "a",
        "checkout-v1".into(),
        Settings::default(),
    )
    .unwrap();
    let current_after = |edit: fn(&mut Document)| {
        let mut edited = doc.clone();
        edited.revision += 1;
        edit(&mut edited);
        edited.validate().unwrap();
        target.current(&edited, &resolve(&edited))
    };
    assert!(current_after(|d| {
        d.nodes.get_mut("c-text").unwrap().text.push('!');
        d.assets.insert("private-image".into(), image_asset([0; 3]));
    }));
    assert!(!current_after(|d| {
        d.nodes.get_mut("card-label").unwrap().text.push('!');
    }));
    assert!(!current_after(|d| {
        d.assets.insert("cover".into(), image_asset([0; 3]));
    }));
    assert!(!current_after(|d| {
        // Change the font file without changing the family, asset ID or glyphs.
        let font = d.assets.get_mut("typeface").unwrap();
        let mut bytes = font.data.to_vec();
        bytes.extend([0; 4]);
        font.data = bytes.into();
    }));
}

fn exported_files(folder: &Path) -> Vec<Vec<u8>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(exported_files(&path));
        } else {
            files.push(fs::read(path).unwrap());
        }
    }
    files
}

#[test]
fn a_handoff_exports_only_frozen_content_and_permitted_assets() {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(&folder.path().join("library")).unwrap();
    let doc = handoff_board();
    let owner = library.create(doc.clone()).unwrap();
    let target = owner
        .mark_ready(DEFAULT_PAGE, "a", owner.revision(), Settings::default())
        .unwrap();
    let id = &target.handoff_id;
    let (_, reference) = owner.handoff(id).unwrap();
    let replacement = image_asset([99, 88, 77]);
    owner
        .apply_on(
            DEFAULT_PAGE,
            shared::batch(
                "replace".into(),
                owner.revision(),
                vec![Command::PutAsset {
                    id: "cover".into(),
                    asset: replacement.clone(),
                }],
            ),
        )
        .unwrap();
    let export = folder.path().join("checkout");
    owner.export_handoff(id, &export).unwrap();
    assert!(owner.export_handoff(id, &export).is_err());
    let (saved, bytes) = read_folder(&export).unwrap();
    assert_eq!(saved.version, 1);
    assert_eq!(&saved, target.as_ref());
    assert_eq!(bytes, reference);
    assert_eq!(saved.content.assets().collect::<Vec<_>>(), ["cover"]);
    let summary = saved.summary();
    assert!(summary.contains("Checkout"));
    let manifest = fs::read_to_string(export.join("handoff.json")).unwrap();
    assert!(manifest.contains("Familjen Grotesk"));
    for secret in [
        "Private sibling",
        "Private page",
        "Private discussion",
        "private-image",
        "C:/Private",
    ] {
        assert!(
            !summary.contains(secret) && !manifest.contains(secret),
            "{secret}"
        );
    }
    let files = exported_files(&export);
    let present = |asset: &Asset| {
        files
            .iter()
            .any(|file| file.as_slice() == asset.data.as_ref())
    };
    assert!(present(&doc.assets["cover"]));
    assert!(!present(&replacement));
    assert!(!present(&doc.assets["private-image"]));
    assert!(!present(&doc.assets["typeface"]));
    fs::write(export.join("reference.png"), b"broken image").unwrap();
    assert!(read_folder(&export).is_err());
}
