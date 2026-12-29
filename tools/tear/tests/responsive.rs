//! Wrapping rows and columns, grids and size limits.

#[path = "responsive/vision.rs"]
mod vision;

use ink_model::{
    Align,
    ColumnTrack::{self, Fr, Px},
    Direction, Document, Flow, Kind, Layout, Node, Rect, Sizing,
};
use ink_scene::resolve;
use serde_json::json;
use tear_pbt::prelude::*;

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Tile {
    #[arbitrary(with = gens::u8_range(1..=80))]
    width: u8,
    #[arbitrary(with = gens::u8_range(1..=80))]
    height: u8,
    #[arbitrary(with = gens::u8_range(1..=5))]
    across: u8,
    #[arbitrary(with = gens::u8_range(1..=3))]
    down: u8,
}

#[derive(Clone, Debug, Arbitrary)]
struct Shelf {
    #[arbitrary(with = gens::u8_range(80..=250))]
    room: u8,
    #[arbitrary(with = gens::u8_range(0..=12))]
    gap: u8,
    #[arbitrary(with = gens::u8_range(0..=12))]
    line_gap: u8,
    #[arbitrary(with = gens::u8_range(0..=12))]
    padding: u8,
    #[arbitrary(with = gens::u8_range(1..=6))]
    columns: u8,
    #[arbitrary(with = gens::vec(Tile::arbitrary(), 1..=9))]
    tiles: Vec<Tile>,
}

impl Shelf {
    fn frame(&self, direction: Direction) -> Node {
        let padding = f32::from(self.padding);
        Node {
            id: "f".into(),
            kind: Kind::Frame,
            width: f32::from(self.room) + padding * 2.,
            height: 100.,
            height_mode: Sizing::Fit,
            layout: Layout {
                direction,
                gap: self.gap.into(),
                line_gap: Some(self.line_gap.into()),
                padding: [padding; 4],
                ..Layout::default()
            },
            ..Node::default()
        }
    }

    fn wrapping(&self) -> Node {
        let mut frame = self.frame(Direction::Row);
        frame.layout.wrap = true;
        frame
    }

    fn grid(&self) -> Node {
        let mut frame = self.frame(Direction::Grid);
        frame.layout.columns = Some(self.columns.into());
        frame
    }

    fn tiles(&self) -> Vec<Node> {
        let tiles = self.tiles.iter().enumerate();
        tiles
            .map(|(index, tile)| Node {
                id: format!("t{index}"),
                width: tile.width.into(),
                height: tile.height.into(),
                ..Node::default()
            })
            .collect()
    }

    fn spanning(&self) -> Vec<Node> {
        let mut nodes = self.tiles();
        for (node, tile) in nodes.iter_mut().zip(&self.tiles) {
            (node.width_mode, node.height_mode) = (Sizing::Fill, Sizing::Fill);
            node.flow.column_span = tile.across.into();
            node.flow.row_span = tile.down.into();
        }
        nodes
    }
}

fn document(mut frame: Node, children: Vec<Node>) -> Document {
    frame.children = children.iter().map(|child| child.id.clone()).collect();
    let nodes = children.into_iter().chain([frame]);
    Document {
        id: "board".into(),
        roots: vec!["f".into()],
        nodes: nodes.map(|node| (node.id.clone(), node)).collect(),
        ..Document::default()
    }
}

/// Puts the root in another frame.
fn inside(mut document: Document, mut parent: Node) -> Document {
    parent.id = "p".into();
    parent.children = std::mem::replace(&mut document.roots, vec!["p".into()]);
    document.nodes.insert("p".into(), parent);
    document
}

/// The box of the frame, then those of its children.
fn boxes(document: &Document) -> Vec<Rect> {
    document.validate().unwrap();
    let scene = resolve(document);
    let children = document.nodes["f"].children.iter().map(String::as_str);
    std::iter::once("f")
        .chain(children)
        .map(|id| scene.get(id).unwrap().local)
        .collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn same(a: Rect, b: Rect) -> bool {
    near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height)
}

fn apart(a: Rect, b: Rect) -> bool {
    let after = |a: Rect, b: Rect| a.x + a.width <= b.x + 0.05 || a.y + a.height <= b.y + 0.05;
    after(a, b) || after(b, a)
}

/// Files from before these settings read as rows that don't wrap and layers without limits.
#[tear_pbt::test]
fn older_layouts_read_without_the_new_settings(gap: u8, absolute: bool) {
    let layout: Layout = serde_json::from_value(json!({
        "direction": "row", "gap": gap, "padding": [1, 2, 3, 4], "justify": "end", "align": "center"
    }))
    .unwrap();
    let want = Layout {
        direction: Direction::Row,
        gap: gap.into(),
        padding: [1., 2., 3., 4.],
        justify: Align::End,
        align: Align::Center,
        ..Layout::default()
    };
    prop_assert_eq!(&layout, &want);
    prop_assert!(!layout.wrap && layout.columns.is_none() && layout.tracks.is_none());
    let flow: Flow = serde_json::from_value(json!({
        "absolute": absolute, "include_stroke": false,
        "width_fallback": null, "height_fallback": null
    }))
    .unwrap();
    prop_assert_eq!(
        flow,
        Flow {
            absolute,
            ..Flow::default()
        }
    );
}

/// Layers go on a line until the next one doesn't fit, and lines are as tall as their tallest.
#[tear_pbt::test]
fn rows_wrap_what_does_not_fit(shelf: Shelf) {
    let got = boxes(&document(shelf.wrapping(), shelf.tiles()));
    let [room, gap, line_gap, padding] =
        [shelf.room, shelf.gap, shelf.line_gap, shelf.padding].map(f32::from);
    let (mut x, mut y, mut tallest) = (0., 0., 0_f32);
    for (index, tile) in shelf.tiles.iter().enumerate() {
        let [width, height] = [tile.width, tile.height].map(f32::from);
        if x > 0. && x + width > room {
            y += tallest + line_gap;
            (x, tallest) = (0., 0.);
        }
        let want = Rect {
            x: padding + x,
            y: padding + y,
            width,
            height,
        };
        prop_assert!(
            same(got[index + 1], want),
            "got {:?}, want {want:?}",
            got[index + 1]
        );
        x += width + gap;
        tallest = tallest.max(height);
    }
    prop_assert!(near(got[0].height, y + tallest + padding * 2.));
}

/// Columns wrap by the same rules, turned.
#[tear_pbt::test]
fn columns_wrap_like_rows(shelf: Shelf) {
    let row = document(shelf.wrapping(), shelf.tiles());
    let mut column = row.clone();
    for node in column.nodes.values_mut() {
        (node.width, node.height) = (node.height, node.width);
        (node.width_mode, node.height_mode) = (node.height_mode, node.width_mode);
    }
    column.nodes.get_mut("f").unwrap().layout.direction = Direction::Column;
    for (a, b) in boxes(&row).into_iter().zip(boxes(&column)) {
        let turned = Rect {
            x: b.y,
            y: b.x,
            width: b.height,
            height: b.width,
        };
        prop_assert!(same(a, turned), "{a:?} became {b:?}");
    }
}

/// Filling layers with a smallest width share each line, and never get narrower than that.
#[tear_pbt::test]
fn filling_layers_wrap_at_their_smallest_width(shelf: Shelf) {
    let mut tiles = shelf.tiles();
    for tile in &mut tiles {
        tile.width_mode = Sizing::Fill;
        tile.flow.min_width = Some(tile.width);
    }
    let least: Vec<_> = tiles.iter().map(|tile| tile.width).collect();
    let got = boxes(&document(shelf.wrapping(), tiles));
    let end = f32::from(shelf.padding) + f32::from(shelf.room);
    for (index, tile) in got[1..].iter().enumerate() {
        prop_assert!(tile.width >= least[index] - 0.05);
        let next = got.get(index + 2);
        if next.is_none_or(|next| next.x <= tile.x) {
            prop_assert!(near(tile.x + tile.width, end), "a line ends at {tile:?}");
        }
    }
}

/// Limits hold for every sizing mode in every kind of parent. The smallest size wins.
#[tear_pbt::test]
fn sizes_stay_within_their_limits(shelf: Shelf, limits: [u8; 4], mode: u8, parent: u8) {
    let mode = [Sizing::Fixed, Sizing::Fit, Sizing::Fill][usize::from(mode % 3)];
    let direction = [
        Direction::Free,
        Direction::Row,
        Direction::Column,
        Direction::Grid,
    ][usize::from(parent % 4)];
    let mut frame = shelf.frame(Direction::Row);
    (frame.width_mode, frame.height_mode) = (mode, mode);
    let [min_width, max_width, min_height, max_height] = limits.map(|limit| f32::from(limit) + 30.);
    frame.flow = Flow {
        min_width: Some(min_width),
        max_width: Some(max_width),
        min_height: Some(min_height),
        max_height: Some(max_height),
        ..Flow::default()
    };
    let parent = Node {
        kind: Kind::Frame,
        width: 200.,
        height: 200.,
        layout: Layout {
            direction,
            ..Layout::default()
        },
        ..Node::default()
    };
    let got = boxes(&inside(document(frame, shelf.tiles()), parent))[0];
    for (size, min, max) in [
        (got.width, min_width, max_width),
        (got.height, min_height, max_height),
    ] {
        prop_assert!(
            size >= min - 0.05 && size <= max.max(min) + 0.05,
            "{size} is not within {min} and {max}"
        );
    }
}

/// A fitted row that reaches its largest width wraps there, as one set to that width does.
#[tear_pbt::test]
fn fitted_rows_wrap_at_their_largest_width(shelf: Shelf) {
    let set = document(shelf.wrapping(), shelf.tiles());
    let mut fitted = set.clone();
    let frame = fitted.nodes.get_mut("f").unwrap();
    frame.width_mode = Sizing::Fit;
    frame.flow.max_width = Some(frame.width);
    let (set, fitted) = (boxes(&set), boxes(&fitted));
    prop_assert!(fitted[0].width <= set[0].width + 0.05);
    for (a, b) in set[1..].iter().zip(&fitted[1..]) {
        prop_assert!(same(*a, *b), "set {a:?}, fitted {b:?}");
    }
}

/// Without spans, layer N sits in column N % columns, and rows are as tall as their tallest.
#[tear_pbt::test]
fn grids_have_equal_columns(shelf: Shelf) {
    let got = boxes(&document(shelf.grid(), shelf.tiles()));
    let [room, gap, line_gap, padding] =
        [shelf.room, shelf.gap, shelf.line_gap, shelf.padding].map(f32::from);
    let columns = usize::from(shelf.columns);
    let width = (room - gap * (columns - 1) as f32) / columns as f32;
    let mut y = padding;
    for (row, tiles) in shelf.tiles.chunks(columns).enumerate() {
        for (column, tile) in tiles.iter().enumerate() {
            let want = Rect {
                x: padding + (width + gap) * column as f32,
                y,
                width: tile.width.into(),
                height: tile.height.into(),
            };
            let got = got[1 + row * columns + column];
            prop_assert!(same(got, want), "got {got:?}, want {want:?}");
        }
        let tallest = tiles.iter().map(|tile| tile.height).max().unwrap();
        y += f32::from(tallest) + line_gap;
    }
    prop_assert!(near(got[0].height, y - line_gap + padding));
}

fn tracked(tracks: Vec<ColumnTrack>, spans: &[u16]) -> Document {
    let frame = Node {
        id: "f".into(),
        kind: Kind::Frame,
        width: 520.,
        height_mode: Sizing::Fit,
        layout: Layout {
            direction: Direction::Grid,
            tracks: Some(tracks),
            gap: 20.,
            padding: [4., 8., 4., 12.],
            ..Layout::default()
        },
        ..Node::default()
    };
    let tiles = spans.iter().enumerate().map(|(i, &column_span)| Node {
        id: format!("t{i}"),
        width_mode: Sizing::Fill,
        width: 0.,
        height: 24.,
        flow: Flow {
            column_span,
            ..Flow::default()
        },
        ..Node::default()
    });
    let mut doc = document(frame, tiles.collect());
    doc.version = 2;
    doc
}

#[tear_pbt::test(runs = 6)]
fn compare_preserves_the_sidebar_and_reports_grid_overflow(shortfall: u8) {
    let doc = tracked(vec![Px(240.), Fr(1.)], &[1, 1]);
    doc.validate().unwrap();
    let shortfall = 1. + f32::from(shortfall % 100);
    let cells = ink_review::responsive::compare(
        &doc,
        "f",
        &[520., 840., 280., 280. - shortfall],
        &[Default::default()],
        |_| 1.,
        |_, scene, _, _| Ok(["t0", "t1"].map(|id| scene.get(id).unwrap().local)),
    )
    .unwrap();
    prop_assert_eq!(cells.len(), 4);
    for (cell, width) in cells.into_iter().zip([240., 560., 0., 0.]) {
        let view = cell.result.unwrap();
        let [sidebar, content] = view.image;
        prop_assert_eq!((sidebar.x, sidebar.width), (12., 240.));
        prop_assert_eq!((content.x, content.width), (272., width));
        let overflow = view
            .report
            .findings
            .iter()
            .find(|f| f.id == "f" && f.rule == "layout.overflow");
        if cell.width < 280. {
            let finding = overflow.unwrap();
            prop_assert_eq!(finding.property.as_str(), "layout.tracks");
            prop_assert_eq!(finding.magnitude, shortfall);
        } else {
            prop_assert!(overflow.is_none());
        }
    }
}

#[tear_pbt::test]
fn weighted_spans_share_the_same_edges(extra: u8) {
    let mut doc = tracked(vec![Px(40.), Fr(0.125), Fr(0.25)], &[1, 1, 1, 2, 2, 1, 100]);
    doc.nodes.get_mut("f").unwrap().width += f32::from(extra);
    doc.nodes.get_mut("t0").unwrap().flow.row_span = 2;
    let unit = (420. + f32::from(extra)) / 3.;
    for scale in [1., 2.] {
        let got = boxes(&doc);
        let expected = [
            (12., 40.),
            (72., unit),
            (92. + unit, 2. * unit),
            (72., 20. + 3. * unit),
            (12., 60. + unit),
            (92. + unit, 2. * unit),
            (12., 80. + 3. * unit),
        ];
        for (tile, (x, width)) in got[1..].iter().zip(expected) {
            prop_assert!(
                near(tile.x, scale * x) && near(tile.width, scale * width),
                "{tile:?}"
            );
        }
        if scale == 1. {
            for node in doc.nodes.values_mut() {
                node.scale(2.);
            }
        }
    }
}

#[tear_pbt::test]
fn fitted_tracks_satisfy_single_and_spanning_children(across: u8, single: u8, column: bool) {
    let mut doc = tracked(vec![Px(120.), Fr(1.), Fr(2.)], &[2, 1, 1, 1, 1]);
    doc.nodes.get_mut("f").unwrap().width_mode = Sizing::Fit;
    let (across, single) = (f32::from(across), f32::from(single));
    for (id, width) in [("t0", 140. + across), ("t1", 2. * single)] {
        let node = doc.nodes.get_mut(id).unwrap();
        node.width_mode = Sizing::Fixed;
        node.width = width;
    }
    let unit = across.max(single);
    let parent = Node {
        kind: Kind::Frame,
        width_mode: Sizing::Fit,
        height_mode: Sizing::Fit,
        layout: Layout {
            direction: if column {
                Direction::Column
            } else {
                Direction::Row
            },
            ..Layout::default()
        },
        ..Node::default()
    };
    let nested = inside(doc.clone(), parent);
    for tree in [&doc, &nested] {
        let got = boxes(tree);
        prop_assert!(near(got[0].width, 180. + 3. * unit));
        prop_assert!(near(got[2].x, 172. + unit));
        prop_assert!(near(got[3].width, 120.));
        prop_assert!(near(got[4].width, unit));
        prop_assert!(near(got[5].width, 2. * unit));
    }
    prop_assert!(near(
        resolve(&nested).get("p").unwrap().local.width,
        180. + 3. * unit
    ));
    doc.nodes.get_mut("f").unwrap().flow.max_width = Some(150.);
    let limited = boxes(&doc);
    prop_assert_eq!(limited[0].width, 150.);
    prop_assert_eq!(limited[3].width, 120.);
    prop_assert_eq!(limited[4].width, 0.);
    prop_assert_eq!(limited[5].width, 0.);
}

/// Layers over several columns or rows never overlap, leave the grid or move ahead of others.
#[tear_pbt::test]
fn spanning_layers_keep_apart(shelf: Shelf) {
    let got = boxes(&document(shelf.grid(), shelf.spanning()));
    let padding = f32::from(shelf.padding);
    let (frame, tiles) = (got[0], &got[1..]);
    for (index, tile) in tiles.iter().enumerate() {
        prop_assert!(tile.x >= padding - 0.05 && tile.y >= padding - 0.05);
        prop_assert!(tile.x + tile.width <= frame.width - padding + 0.05);
        prop_assert!(tile.y + tile.height <= frame.height - padding + 0.05);
        for later in &tiles[index + 1..] {
            prop_assert!(apart(*tile, *later), "{tile:?} overlaps {later:?}");
            prop_assert!(later.y >= tile.y - 0.05, "{later:?} is above {tile:?}");
        }
    }
}

/// A smallest column width gives as many columns as fit, up to the number set.
#[tear_pbt::test]
fn grids_use_the_columns_that_fit(shelf: Shelf, least: u8) {
    let least = least % 120 + 1;
    let mut frame = shelf.grid();
    frame.layout.min_column = Some(least.into());
    let mut tiles = shelf.tiles();
    for tile in &mut tiles {
        tile.width_mode = Sizing::Fill;
    }
    let got = boxes(&document(frame, tiles));
    let [room, gap, least] = [shelf.room, shelf.gap, least].map(f32::from);
    let needs = |columns: u8| least * f32::from(columns) + gap * f32::from(columns - 1);
    let columns = (1..=shelf.columns)
        .rev()
        .find(|columns| needs(*columns) <= room)
        .unwrap_or(1);
    let width = (room - gap * f32::from(columns - 1)) / f32::from(columns);
    for tile in &got[1..] {
        prop_assert!(
            near(tile.width, width),
            "got {tile:?}, want a width of {width}"
        );
    }
}

/// A fitted grid looks the same on the page and in any frame.
#[tear_pbt::test]
fn fitted_grids_do_not_depend_on_their_parent(shelf: Shelf, column: bool, spans: bool) {
    let mut frame = shelf.grid();
    frame.width_mode = Sizing::Fit;
    let tiles = if spans {
        shelf.spanning()
    } else {
        shelf.tiles()
    };
    let alone = document(frame, tiles);
    let parent = Node {
        kind: Kind::Frame,
        width: 90.,
        height: 90.,
        layout: Layout {
            direction: if column {
                Direction::Column
            } else {
                Direction::Row
            },
            ..Layout::default()
        },
        ..Node::default()
    };
    let nested = inside(alone.clone(), parent);
    for (a, b) in boxes(&alone).into_iter().zip(boxes(&nested)) {
        prop_assert!(same(a, b), "page {a:?}, nested {b:?}");
    }
}

/// Scaling every layer scales the whole arrangement.
#[tear_pbt::test]
fn scaling_keeps_the_arrangement(shelf: Shelf, grid: bool) {
    let frame = if grid { shelf.grid() } else { shelf.wrapping() };
    let mut document = document(frame, shelf.tiles());
    let before = boxes(&document);
    for node in document.nodes.values_mut() {
        node.scale(2.);
    }
    for (a, b) in before.into_iter().zip(boxes(&document)) {
        let want = Rect {
            x: a.x * 2.,
            y: a.y * 2.,
            width: a.width * 2.,
            height: a.height * 2.,
        };
        prop_assert!(same(b, want), "got {b:?}, want {want:?}");
    }
}

fn meter(extra: u8, live_dark: bool) -> Document {
    use ink_model::{Term, Theme, ThemedValue, Variable, VariableKind};

    let frame = Node {
        id: "f".into(),
        name: "Meter".into(),
        kind: Kind::Frame,
        x: 60.,
        y: 80.,
        width: 768.,
        height: 80.,
        ..Node::default()
    };
    let track = Node {
        id: "track".into(),
        name: "Track".into(),
        width: 320.,
        y: 24.,
        height: 32.,
        ..Node::default()
    };
    let mark = Node {
        id: "mark".into(),
        name: "Mark".into(),
        width: 10.,
        height: 10.,
        ..Node::default()
    };
    let mut doc = document(frame, vec![track, mark]);
    let dark = Theme::from([("mode".into(), "dark".into())]);
    doc.design
        .themes
        .insert("mode".into(), vec!["light".into(), "dark".into()]);
    if live_dark {
        doc.design.theme = dark.clone();
    }
    let themed = |kind, light, value| {
        let mut var = Variable::new(kind, light);
        var.values.push(ThemedValue {
            theme: dark.clone(),
            value,
        });
        var
    };
    doc.design.variables.insert(
        "length".into(),
        themed(
            VariableKind::Number,
            Term::Number(320.),
            Term::Number(390. + f32::from(extra)),
        ),
    );
    doc.design.variables.insert(
        "ink".into(),
        themed(
            VariableKind::Color,
            Term::Text("#11554F".into()),
            Term::Text("#87EDC6".into()),
        ),
    );
    for id in ["mark", "track"] {
        let node = doc.nodes.get_mut(id).unwrap();
        node.design.bindings.insert("fill".into(), "ink".into());
    }
    doc.nodes
        .get_mut("track")
        .unwrap()
        .design
        .bindings
        .insert("width".into(), "length".into());
    doc.nodes
        .get_mut("mark")
        .unwrap()
        .design
        .theme
        .insert("mode".into(), "light".into());
    doc
}

/// The same review-only capture used by clients must render every setting it reports.
#[tear_pbt::test(runs = 6)]
fn compare_resolves_before_resize(seed: u8, live_dark: bool) {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use ink_model::{Camera, Presence};

    let extra = 2 + seed % 60;
    let owner = ink_owner::Owner::new(meter(extra, live_dark)).unwrap();
    let designer = Presence {
        session: "designer".into(),
        human: true,
        selection: vec!["track".into()],
        camera: Camera {
            x: 128.,
            y: -60.,
            zoom: 1.75,
        },
        ..Presence::default()
    };
    owner.present(designer.clone());
    let before = owner.snapshot();
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let group = format!(
        "tear-responsive-{}-{}",
        std::process::id(),
        name.trim_start_matches('.')
    );
    let access = ink_agent::Access::default();
    access.set_usual_level(ink_agent::Level::Review);
    let _server = ink_agent::serve_with(owner.clone(), &group, access).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();
    let ask = |widths: Vec<u32>, themes: serde_json::Value| {
        agent.call(
            "capture",
            json!({
                "document_id":"board", "node_id":"f", "scale":1,
                "responsive":{"widths":widths, "themes":themes}
            }),
        )
    };
    let response = ask(vec![390, 768], json!([{"mode":"light"},{"mode":"dark"}])).unwrap();
    let captures = response["captures"].as_array().unwrap();
    prop_assert_eq!(captures.len(), 4);
    prop_assert_eq!(&response["skipped"], &json!([]));
    let light = [17, 85, 79, 255];
    for (i, capture) in captures.iter().enumerate() {
        let width = [390, 768][i % 2];
        let mode = if i < 2 { "light" } else { "dark" };
        prop_assert_eq!(&capture["revision"], &json!(before.document.revision));
        prop_assert_eq!(&capture["index"], &json!(i));
        prop_assert_eq!(
            &capture["label"],
            &json!(format!("{width} px · mode {mode}"))
        );
        prop_assert_eq!(&capture["theme"]["mode"], &json!(mode));
        prop_assert_eq!(&capture["frame_theme"]["mode"], &json!(mode));
        prop_assert_eq!(&capture["overrides"][0]["id"], &json!("mark"));
        prop_assert_eq!(&capture["overrides"][0]["theme"]["mode"], &json!("light"));
        let png = STANDARD.decode(capture["png"].as_str().unwrap()).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgba8();
        prop_assert_eq!(image.dimensions(), (width, 80));
        prop_assert_eq!(image.get_pixel(4, 4).0, light);
        prop_assert_eq!(
            image.get_pixel(4, 30).0,
            if i < 2 { light } else { [135, 237, 198, 255] }
        );
        prop_assert_eq!(image.get_pixel(380, 30).0[3], if i < 2 { 0 } else { 255 });
        let issues: Vec<_> = capture["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["rule"] == "layout.overflow")
            .collect();
        prop_assert_eq!(issues.len(), usize::from(i == 2));
        if i == 2 {
            prop_assert_eq!(&issues[0]["id"], &json!("track"));
            prop_assert_eq!(issues[0]["magnitude"].as_f64(), Some(f64::from(extra)));
        }
    }

    let limits = ask((50..67).collect(), json!([{}])).unwrap();
    prop_assert_eq!(limits["captures"].as_array().unwrap().len(), 16);
    prop_assert_eq!(&limits["skipped"][0]["index"], &json!(16));
    let mixed = ask(vec![8193, 390], json!([{"mode":"missing"},{}])).unwrap();
    prop_assert_eq!(mixed["skipped"].as_array().unwrap().len(), 3);
    prop_assert_eq!(&mixed["captures"][0]["index"], &json!(3));
    prop_assert!(mixed["skipped"][2]["reason"].is_string());
    let empty = ask(vec![], json!([{}]));
    prop_assert!(empty.is_err());
    let after = owner.snapshot();
    prop_assert_eq!(&after.document, &before.document);
    prop_assert!(std::sync::Arc::ptr_eq(&before.history, &after.history));
    prop_assert!(after.presence.contains(&designer));
}
