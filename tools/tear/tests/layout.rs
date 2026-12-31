use ink_model::{Align, Command, Direction, Document, Kind, Layout, Node, Rect, Sizing};
use ink_scene::{resolve, resolve_for_editor};
use serde_json::json;
use tear_pbt::prelude::*;

#[path = "layout/bands.rs"]
mod bands;
#[path = "layout/tidy.rs"]
mod tidy;

#[derive(Clone, Copy, Debug, PartialEq, Arbitrary)]
enum Mode {
    Fixed,
    Fit,
    Fill,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Flow {
    Row,
    Column,
    Free,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Place {
    Start,
    Center,
    End,
}

#[derive(Clone, Debug, Arbitrary)]
struct Leaf {
    #[arbitrary(with = side())]
    size: [f32; 2],
    #[arbitrary(with = side())]
    at: [f32; 2],
    fill: [bool; 2],
    #[arbitrary(with = gens::u8_range(0..=5))]
    role: u8,
}

#[derive(Clone, Debug, Arbitrary)]
struct Frame {
    flow: Flow,
    #[arbitrary(with = side())]
    size: [f32; 2],
    #[arbitrary(with = side())]
    at: [f32; 2],
    modes: [Mode; 2],
    #[arbitrary(with = gens::u8_range(0..=12))]
    gap: u8,
    #[arbitrary(with = gens::vec(gens::u8_range(0..=12), 4..=4))]
    padding: Vec<u8>,
    places: [Place; 2],
    #[arbitrary(with = gens::vec(Leaf::arbitrary(), 0..=4))]
    leaves: Vec<Leaf>,
}

fn side() -> Gen<[f32; 2]> {
    gens::vec(gens::u8_range(0..=80), 2..=2).map(|v| [v[0].into(), v[1].into()])
}

impl Leaf {
    fn hidden(&self) -> bool {
        self.role == 1
    }

    fn absolute(&self) -> bool {
        self.role == 2
    }

    fn flows(&self) -> bool {
        !self.hidden() && !self.absolute()
    }
}

fn axis(flow: Flow) -> usize {
    usize::from(matches!(flow, Flow::Column))
}

fn sizing(mode: Mode) -> Sizing {
    match mode {
        Mode::Fixed => Sizing::Fixed,
        Mode::Fit => Sizing::Fit,
        Mode::Fill => Sizing::Fill,
    }
}

fn align(place: Place) -> Align {
    match place {
        Place::Start => Align::Start,
        Place::Center => Align::Center,
        Place::End => Align::End,
    }
}

struct Board(Document);

impl Board {
    fn new() -> Self {
        Self(Document {
            id: "board".into(),
            ..Document::default()
        })
    }

    fn add(&mut self, parent: Option<&str>, node: Node) {
        match parent {
            Some(parent) => &mut self.0.nodes.get_mut(parent).unwrap().children,
            None => &mut self.0.roots,
        }
        .push(node.id.clone());
        self.0.nodes.insert(node.id.clone(), node);
    }

    fn frame(&mut self, parent: Option<&str>, id: &str, frame: &Frame) {
        let node = Node {
            id: id.into(),
            kind: Kind::Frame,
            x: frame.at[0],
            y: frame.at[1],
            width: frame.size[0],
            height: frame.size[1],
            width_mode: sizing(frame.modes[0]),
            height_mode: sizing(frame.modes[1]),
            layout: Layout {
                direction: match frame.flow {
                    Flow::Row => Direction::Row,
                    Flow::Column => Direction::Column,
                    Flow::Free => Direction::Free,
                },
                gap: frame.gap.into(),
                padding: std::array::from_fn(|i| frame.padding[i].into()),
                justify: align(frame.places[0]),
                align: align(frame.places[1]),
                ..Layout::default()
            },
            ..Node::default()
        };
        self.add(parent, node);
        for (i, leaf) in frame.leaves.iter().enumerate() {
            let mut node = Node {
                id: format!("{id}-{i}"),
                x: leaf.at[0],
                y: leaf.at[1],
                width: leaf.size[0],
                height: leaf.size[1],
                width_mode: sizing(if leaf.fill[0] {
                    Mode::Fill
                } else {
                    Mode::Fixed
                }),
                height_mode: sizing(if leaf.fill[1] {
                    Mode::Fill
                } else {
                    Mode::Fixed
                }),
                visible: !leaf.hidden(),
                ..Node::default()
            };
            node.flow.absolute = leaf.absolute();
            self.add(Some(id), node);
        }
    }

    fn boxes(&self, ids: impl IntoIterator<Item = String>) -> Vec<Rect> {
        self.0.validate().unwrap();
        let scene = resolve(&self.0);
        ids.into_iter()
            .map(|id| scene.get(&id).unwrap().local)
            .collect()
    }
}

fn alone(frame: &Frame) -> Board {
    let mut board = Board::new();
    board.frame(None, "f", frame);
    board
}

fn leaves(id: &str, frame: &Frame) -> Vec<String> {
    (0..frame.leaves.len())
        .map(|i| format!("{id}-{i}"))
        .collect()
}

fn same(a: Rect, b: Rect) -> bool {
    [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height]
        .iter()
        .all(|d| d.abs() < 0.01)
}

fn sides(r: Rect) -> [f32; 2] {
    [r.width, r.height]
}

fn starts(r: Rect) -> [f32; 2] {
    [r.x, r.y]
}

fn transpose(frame: &Frame) -> Frame {
    let flip = |[a, b]: [f32; 2]| [b, a];
    let [top, right, bottom, left] = frame.padding[..] else {
        unreachable!()
    };
    Frame {
        flow: match frame.flow {
            Flow::Row => Flow::Column,
            Flow::Column => Flow::Row,
            Flow::Free => Flow::Free,
        },
        size: flip(frame.size),
        at: flip(frame.at),
        modes: [frame.modes[1], frame.modes[0]],
        padding: vec![left, bottom, right, top],
        leaves: frame
            .leaves
            .iter()
            .map(|leaf| Leaf {
                size: flip(leaf.size),
                at: flip(leaf.at),
                fill: [leaf.fill[1], leaf.fill[0]],
                role: leaf.role,
            })
            .collect(),
        ..frame.clone()
    }
}

/// The room a row or column has inside its padding, along each axis.
fn padding(frame: &Frame) -> [[f32; 2]; 2] {
    let p = |i: usize| f32::from(frame.padding[i]);
    [[p(3), p(1)], [p(0), p(2)]]
}

fn flow_frame(mut frame: Frame, modes: [Mode; 2]) -> Frame {
    if matches!(frame.flow, Flow::Free) {
        frame.flow = Flow::Row;
    }
    frame.modes = modes;
    frame
}

/// The documented sizing and alignment rules for a frame with a set size.
#[tear_pbt::test]
fn fixed_frame_places_its_children(frame: Frame) {
    let mut frame = flow_frame(frame, [Mode::Fixed; 2]);
    frame.size = frame.size.map(|s| s + 200.);
    let pad = padding(&frame);
    let main = axis(frame.flow);
    let boxes = alone(&frame).boxes(leaves("f", &frame));
    let room = [0, 1].map(|a| frame.size[a] - pad[a][0] - pad[a][1]);
    let shown: Vec<_> = frame
        .leaves
        .iter()
        .zip(&boxes)
        .filter(|(l, _)| l.flows())
        .collect();
    let gaps = f32::from(frame.gap) * shown.len().saturating_sub(1) as f32;
    let set: f32 = shown
        .iter()
        .filter(|(l, _)| !l.fill[main])
        .map(|(l, _)| l.size[main])
        .sum();
    let fills = shown.iter().filter(|(l, _)| l.fill[main]).count();
    let left = room[main] - gaps - set;
    let slack = if fills > 0 { left.min(0.) } else { left };
    let offset = |place, space: f32| match place {
        Place::Start => 0.,
        Place::Center => space / 2.,
        Place::End => space,
    };
    let mut cursor = pad[main][0] + offset(frame.places[0], slack);
    for (leaf, at) in shown {
        let cross = 1 - main;
        let mut size = leaf.size;
        if leaf.fill[main] {
            size[main] = (left / fills as f32).max(0.);
        }
        if leaf.fill[cross] {
            size[cross] = room[cross];
        }
        let mut start = [0.; 2];
        start[main] = cursor;
        start[cross] = pad[cross][0] + offset(frame.places[1], room[cross] - size[cross]);
        cursor += size[main] + f32::from(frame.gap);
        let want = Rect {
            x: start[0],
            y: start[1],
            width: size[0],
            height: size[1],
        };
        prop_assert!(same(*at, want), "got {at:?}, want {want:?}");
    }
    for (leaf, at) in frame
        .leaves
        .iter()
        .zip(&boxes)
        .filter(|(l, _)| l.absolute())
    {
        prop_assert_eq!(starts(*at), leaf.at);
        for a in 0..2 {
            let want = if leaf.fill[a] {
                frame.size[a] - leaf.at[a]
            } else {
                leaf.size[a]
            };
            prop_assert_eq!(sides(*at)[a], want);
        }
    }
}

/// Along a `fit` row there is no space left to take, so every child keeps its own length.
#[tear_pbt::test]
fn fit_frame_keeps_child_lengths(frame: Frame) {
    let frame = flow_frame(frame, [Mode::Fit; 2]);
    let main = axis(frame.flow);
    let boxes = alone(&frame).boxes(leaves("f", &frame));
    for (leaf, at) in frame.leaves.iter().zip(boxes).filter(|(l, _)| l.flows()) {
        prop_assert!(
            (sides(at)[main] - leaf.size[main]).abs() < 0.01,
            "got {at:?} for {leaf:?}"
        );
    }
}

/// A fitted frame ends where its last child and padding do.
#[tear_pbt::test]
fn fit_frame_hugs_its_children(frame: Frame) {
    let frame = flow_frame(frame, [Mode::Fit; 2]);
    let main = axis(frame.flow);
    let pad = padding(&frame);
    let shown: Vec<_> = frame.leaves.iter().filter(|l| l.flows()).collect();
    let got = sides(alone(&frame).boxes(["f".into()])[0]);
    let gaps = f32::from(frame.gap) * shown.len().saturating_sub(1) as f32;
    let along: f32 = shown.iter().map(|l| l.size[main]).sum();
    let cross = 1 - main;
    let only_fill = shown.iter().all(|l| l.fill[cross]);
    let across = shown
        .iter()
        .filter(|l| only_fill || !l.fill[cross])
        .map(|l| l.size[cross])
        .fold(0., f32::max);
    let mut want = [0.; 2];
    want[main] = along + gaps + pad[main][0] + pad[main][1];
    want[cross] = across + pad[cross][0] + pad[cross][1];
    prop_assert!(
        (0..2).all(|a| (got[a] - want[a]).abs() < 0.01),
        "got {got:?}, want {want:?}"
    );
}

/// A filling child with nothing to fill keeps its own length, also when it is a row or column.
/// Across the frame, wider content may still stretch it.
#[tear_pbt::test]
fn nested_fill_keeps_its_length_in_a_fit_frame(outer: Frame, inner: Frame) {
    let mut outer = flow_frame(outer, [Mode::Fit; 2]);
    outer.leaves.clear();
    let mut inner = flow_frame(inner, [Mode::Fill; 2]);
    let main = axis(outer.flow);
    inner.size = inner.size.map(|s| s + 40.);
    let mut board = alone(&outer);
    board.frame(Some("f"), "g", &inner);
    let got = sides(board.boxes(["g".into()])[0]);
    prop_assert!(
        (got[main] - inner.size[main]).abs() < 0.01 && got[1 - main] > inner.size[1 - main] - 0.01,
        "got {got:?}, want {:?}",
        inner.size
    );
}

/// `fixed` uses the frame's own size wherever the frame is, even when its padding is larger.
#[tear_pbt::test]
fn fixed_frames_keep_their_size(outer: Frame, inner: Frame) {
    let mut inner = inner;
    inner.modes = [Mode::Fixed; 2];
    let mut board = alone(&outer);
    board.frame(Some("f"), "g", &inner);
    prop_assert_eq!(sides(board.boxes(["g".into()])[0]), inner.size);
}

/// A fitted frame looks the same on the page, in a free frame and in a row.
#[tear_pbt::test]
fn a_fitted_frame_does_not_depend_on_its_parent(frame: Frame, parent: Frame) {
    let mut frame = frame;
    frame.modes = [Mode::Fit; 2];
    let mut parent = parent;
    parent.modes = [Mode::Fixed; 2];
    let ids = leaves("g", &frame);
    let mut root = Board::new();
    root.frame(None, "g", &frame);
    let mut nested = alone(&parent);
    nested.frame(Some("f"), "g", &frame);
    let size = |board: &Board| sides(board.boxes(["g".into()])[0]);
    prop_assert_eq!(size(&root), size(&nested));
    for (a, b) in root.boxes(ids.clone()).into_iter().zip(nested.boxes(ids)) {
        prop_assert!(same(a, b), "page {a:?}, nested {b:?}");
    }
}

/// The same with another frame inside, whose children may fill the space it gets.
#[tear_pbt::test]
fn frames_in_a_fitted_frame_do_not_depend_on_its_parent(frame: Frame, inner: Frame, parent: Frame) {
    let mut frame = frame;
    frame.modes = [Mode::Fit; 2];
    let mut parent = parent;
    parent.modes = [Mode::Fixed; 2];
    let mut ids = leaves("g", &frame);
    ids.extend(leaves("h", &inner));
    ids.push("h".into());
    let mut root = Board::new();
    root.frame(None, "g", &frame);
    root.frame(Some("g"), "h", &inner);
    let mut nested = alone(&parent);
    nested.frame(Some("f"), "g", &frame);
    nested.frame(Some("g"), "h", &inner);
    for (id, (a, b)) in ids.iter().zip(
        root.boxes(ids.clone())
            .into_iter()
            .zip(nested.boxes(ids.clone())),
    ) {
        prop_assert!(same(a, b), "{id}: page {a:?}, nested {b:?}");
    }
}

/// A row or column that fills across a fitted frame shares the space it gets with its children.
#[tear_pbt::test]
fn stretched_frames_fill_their_children(
    widest: u8,
    own: [u8; 2],
    parent: Frame,
    on_page: bool,
    column: bool,
) {
    let cross = usize::from(!column);
    let along = |frame: Flow, turned: Flow| if column { frame } else { turned };
    let leaf = |size: f32, fill: bool| {
        let mut leaf = Leaf {
            size: [10.; 2],
            at: [0.; 2],
            fill: [false; 2],
            role: 0,
        };
        leaf.size[cross] = size;
        leaf.fill[cross] = fill;
        leaf
    };
    let bare = |flow, modes, leaves| Frame {
        flow,
        size: [10.; 2],
        at: [0.; 2],
        modes,
        gap: 0,
        padding: vec![0; 4],
        places: [Place::Start; 2],
        leaves,
    };
    let widest = 200. + f32::from(widest);
    let outer = bare(
        along(Flow::Column, Flow::Row),
        [Mode::Fit; 2],
        vec![leaf(widest, false)],
    );
    let mut modes = [Mode::Fit; 2];
    modes[cross] = Mode::Fill;
    let own = own.map(|side| f32::from(side % 100));
    let children = vec![leaf(own[0], true), leaf(own[1], true)];
    let inner = bare(along(Flow::Row, Flow::Column), modes, children);
    let mut parent = parent;
    parent.modes = [Mode::Fixed; 2];
    let mut board = if on_page {
        Board::new()
    } else {
        alone(&parent)
    };
    board.frame((!on_page).then_some("f"), "g", &outer);
    board.frame(Some("g"), "h", &inner);
    let boxes = board.boxes(["h".into(), "h-0".into(), "h-1".into()]);
    let got: Vec<_> = boxes.into_iter().map(|at| sides(at)[cross]).collect();
    let want = [widest, widest / 2., widest / 2.];
    prop_assert!(
        got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01),
        "got {got:?}, want {want:?}"
    );
}

/// Rows and columns follow the same rules.
#[tear_pbt::test]
fn swapping_axes_transposes_the_layout(outer: Frame, inner: Frame) {
    let build = |outer: &Frame, inner: &Frame| {
        let mut board = alone(outer);
        board.frame(Some("f"), "g", inner);
        let mut ids = vec!["f".into(), "g".into()];
        ids.extend(leaves("f", outer));
        ids.extend(leaves("g", inner));
        board.boxes(ids)
    };
    let turned = build(&transpose(&outer), &transpose(&inner));
    for (a, b) in build(&outer, &inner).into_iter().zip(turned) {
        let b = Rect {
            x: b.y,
            y: b.x,
            width: b.height,
            height: b.width,
        };
        prop_assert!(same(a, b), "{a:?} became {b:?}");
    }
}

/// Hidden and absolute layers never move the layers in the flow.
#[tear_pbt::test]
fn layers_outside_the_flow_leave_the_rest_still(frame: Frame, size: [u8; 2], at: [u8; 2]) {
    let frame = flow_frame(frame.clone(), frame.modes);
    let mut edited = frame.clone();
    for leaf in edited.leaves.iter_mut().filter(|l| !l.flows()) {
        leaf.size = size.map(f32::from);
        leaf.at = at.map(f32::from);
    }
    let ids = || {
        let shown = leaves("f", &frame).into_iter().zip(&frame.leaves);
        let shown = shown.filter(|(_, l)| l.flows()).map(|(id, _)| id);
        shown.chain(["f".into()]).collect::<Vec<_>>()
    };
    prop_assert_eq!(alone(&frame).boxes(ids()), alone(&edited).boxes(ids()));
}

#[tear_pbt::test]
fn drag_preview_matches_released_geometry(at: [i16; 2], angle: i16, flips: [bool; 2]) {
    let mut board = Board::new();
    let id = "photo";
    board.add(
        None,
        Node {
            id: id.into(),
            width: 1440.,
            height: 899.,
            rotation: f32::from(angle % 360),
            flip_x: flips[0],
            flip_y: flips[1],
            ..Node::default()
        },
    );
    let doc = &mut board.0;
    let original = resolve_for_editor(doc);
    let [x, y] = at.map(f32::from);
    let update = Command::Update {
        id: id.into(),
        patch: [("x".into(), json!(x)), ("y".into(), json!(y))]
            .into_iter()
            .collect(),
    };
    let preview = original
        .preview_move(doc, std::slice::from_ref(&update))
        .unwrap();
    let resize = Command::Update {
        id: id.into(),
        patch: [("width".into(), json!(320.))].into_iter().collect(),
    };
    prop_assert!(original.preview_move(doc, &[update, resize]).is_none());
    let node = doc.nodes.get_mut(id).unwrap();
    (node.x, node.y) = (x, y);
    let released = resolve_for_editor(doc);
    let shown = preview.get(id).unwrap();
    let saved = released.get(id).unwrap();
    prop_assert_eq!(shown.local, saved.local);
    prop_assert_eq!(shown.corners(), saved.corners());
    prop_assert_eq!(shown.bounds, saved.bounds);
    prop_assert_eq!(shown.reach, saved.reach);
    prop_assert_eq!(&preview.expanded().unwrap().nodes[id], &doc.nodes[id]);
    prop_assert_eq!(original.get(id).unwrap().local.x, 0.);
    prop_assert_eq!(original.expanded().unwrap().nodes[id].y, 0.);
}

#[tear_pbt::test]
fn browser_hits_stay_in_css_pixels(at: [u16; 2], scale: u8, offset: [i16; 2]) {
    let zoom = (f32::from(scale) + 1.) / 32.;
    let css = at.map(|n| f32::from(n % 4096));
    let origin = offset.map(|n| f32::from(n) / 8.);
    let screen = [origin[0] + css[0] * zoom, origin[1] + css[1] * zoom];
    let local = [screen[0] - origin[0], screen[1] - origin[1]];
    let hit = ink_agent::web::canvas::css_point(local, zoom);
    for i in 0..2 {
        prop_assert!((hit[i] - css[i]).abs() < 0.02);
    }
}

#[tear_pbt::test]
fn repeated_cards_keep_copy_and_skip_nested_matches() {
    use ink_model::Batch;
    use ink_review::lint::{check, components::convert};
    let mut board = Board::new();
    for (i, name) in ["Starter", "Team", "Studio"].iter().enumerate() {
        let id = format!("card{i}");
        board.add(
            None,
            Node {
                id: id.clone(),
                name: name.to_string(),
                kind: Kind::Frame,
                x: i as f32 * 120.,
                ..Default::default()
            },
        );
        for j in 0..3 {
            let group = format!("row{i}{j}");
            board.add(
                Some(&id),
                Node {
                    id: group.clone(),
                    kind: Kind::Group,
                    y: j as f32 * 30.,
                    ..Default::default()
                },
            );
            for col in 0..2 {
                board.add(
                    Some(&group),
                    Node {
                        id: format!("t{i}{j}{col}"),
                        kind: Kind::Text,
                        name: "Label".into(),
                        text: format!("{name} {j} {col}"),
                        x: col as f32 * 40.,
                        ..Default::default()
                    },
                );
            }
        }
    }
    let doc = board.0;
    let suggestions = |doc: &Document, scope: &[String]| {
        check(doc, scope, &[])
            .findings
            .into_iter()
            .filter_map(|f| f.component)
            .collect::<Vec<_>>()
    };
    let found = suggestions(&doc, &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].occurrences, ["card0", "card1", "card2"]);
    assert_eq!(found[0].varying_text.len(), 6);
    assert!(
        !suggestions(&doc, &doc.roots[..2])
            .iter()
            .any(|g| g.occurrences.contains(&"card0".into()))
    );
    let mut changed = doc.clone();
    changed.nodes.get_mut("card1").unwrap().radius = 10.;
    assert!(convert(&changed, &found[0]).is_err());
    let owner = ink_owner::Owner::new(doc.clone()).unwrap();
    owner
        .apply(Batch {
            author: "human".into(),
            request_id: "convert".into(),
            base_revision: 0,
            label: "Create component".into(),
            commands: convert(&doc, &found[0]).unwrap(),
        })
        .unwrap();
    let after = owner.snapshot().document;
    let expanded = after.expanded().unwrap();
    assert!(suggestions(&after, &[]).is_empty());
    assert_eq!(after.roots, doc.roots);
    for i in 1..3 {
        for j in 0..3 {
            for col in 0..2 {
                assert_eq!(
                    expanded.nodes[&format!("card{i}/row0{j}/t0{j}{col}")].text,
                    doc.nodes[&format!("t{i}{j}{col}")].text
                );
            }
        }
    }
    owner.undo("human", "undo", None, true).unwrap();
    assert_eq!(owner.snapshot().document.nodes, doc.nodes);
}

#[tear_pbt::test]
fn lint_compares_distances_and_keeps_scope(clipped: bool, extra: u8) {
    use ink_review::lint::{self, Status};

    let mut board = Board::new();
    board.add(
        None,
        Node {
            id: "frame".into(),
            kind: Kind::Frame,
            width: 120.,
            height: 100.,
            clip: clipped,
            ..Node::default()
        },
    );
    for (id, y) in [("title", 5.), ("old", 50.)] {
        board.add(
            Some("frame"),
            Node {
                id: id.into(),
                name: id.into(),
                kind: Kind::Rectangle,
                x: 62.,
                y,
                width: 60.,
                height: 20.,
                ..Node::default()
            },
        );
    }
    let doc = &mut board.0;
    let original = lint::check(doc, &[], &[]);
    let delta = 1. + f32::from(extra % 30);
    doc.nodes.get_mut("title").unwrap().x += delta;
    let changed = lint::check(doc, &[], &[]).compared(&original);
    let rule = if clipped {
        "layout.clipped"
    } else {
        "layout.overflow"
    };
    let found: Vec<_> = changed.findings.iter().filter(|f| f.rule == rule).collect();
    prop_assert_eq!(found.len(), 2);
    prop_assert_eq!(found[0].status, Status::Worsened);
    prop_assert_eq!(found[0].id.as_str(), "title");
    prop_assert_eq!(found[0].magnitude, 2. + delta);
    prop_assert_eq!(found[1].status, Status::Existing);
    let scoped = lint::check(doc, &["old".into()], &[]);
    prop_assert!(scoped.findings.iter().all(|f| f.id == "old"));
    prop_assert!(scoped.findings.iter().any(|f| f.rule == rule));
    doc.nodes.get_mut("title").unwrap().x = 0.;
    let fixed = lint::check(doc, &[], &[]).compared(&original);
    prop_assert!(
        fixed
            .findings
            .iter()
            .any(|f| f.id == "title" && f.status == Status::Resolved)
    );
    prop_assert_eq!(fixed.summary().findings, 1);
}

#[tear_pbt::test]
fn empty_grid_tracks_report_overflow_separately_from_the_frame(extra: u8, clip: bool) {
    use ink_model::ColumnTrack::Px;
    use ink_review::layout::{self, Problem};

    let mut board = Board::new();
    board.0.version = 2;
    board.add(
        None,
        Node {
            id: "outer".into(),
            kind: Kind::Frame,
            width: 100.,
            ..Node::default()
        },
    );
    board.add(
        Some("outer"),
        Node {
            id: "grid".into(),
            kind: Kind::Frame,
            width: 200.,
            clip,
            layout: Layout {
                direction: Direction::Grid,
                tracks: Some(vec![Px(120.), Px(50.)]),
                gap: 10.,
                padding: [0., 8., 0., 12.],
                ..Layout::default()
            },
            ..Node::default()
        },
    );
    let before = resolve(&board.0);
    let amount = 1. + f32::from(extra);
    board.0.nodes.get_mut("grid").unwrap().layout.tracks = Some(vec![Px(120.), Px(50. + amount)]);
    board.0.validate().unwrap();
    let after = resolve(&board.0);
    let issues = layout::added(&before, &after);
    prop_assert_eq!(issues.len(), 1);
    prop_assert_eq!(issues[0].kind, Problem::Overflow);
    prop_assert_eq!(issues[0].id.as_str(), "grid");
    prop_assert!(issues[0].by.is_none());
    prop_assert_eq!(issues[0].past, Some([0., amount, 0., 0.]));
    let grid = board.0.nodes.get_mut("grid").unwrap();
    grid.design
        .prototype
        .insert("scroll".into(), json!("horizontal"));
    let scrolling = resolve(&board.0);
    let remaining = layout::check(&scrolling, |_| true);
    prop_assert_eq!(remaining.len(), 1);
    prop_assert_eq!(remaining[0].by.as_deref(), Some("outer"));
}

#[tear_pbt::test]
fn lint_targets_use_the_project_minimum(size: u8) {
    use ink_model::{Term, Variable, VariableKind};
    use ink_review::lint;
    let mut board = Board::new();
    let width = f32::from(size % 64) + 1.;
    let mut node = Node {
        id: "control".into(),
        kind: Kind::Frame,
        width,
        height: 60.,
        ..Node::default()
    };
    node.design.interactions = serde_json::from_value(json!({
        "click": {"actions": [{"type":"go","to":"missing"}]}
    }))
    .unwrap();
    board.add(None, node);
    let doc = &mut board.0;
    let initial = lint::check(doc, &[], &[]);
    prop_assert!(
        initial
            .coverage
            .iter()
            .any(|c| c.check == "target.small" && c.skipped.is_some())
    );
    prop_assert!(
        initial
            .findings
            .iter()
            .any(|f| f.rule == "reference.invalid" && f.interaction == "click")
    );
    doc.design.variables.insert(
        "size/target/min".into(),
        Variable::new(VariableKind::Number, Term::Number(44.)),
    );
    let measured = lint::scene(doc, &resolve(doc), &[]);
    let target = measured.findings.iter().find(|f| f.rule == "target.small");
    prop_assert_eq!(
        target.map(|f| f.magnitude),
        (width < 44.).then_some(44. - width)
    );
}

#[tear_pbt::test]
fn review_uses_the_same_rotated_clips_and_scroll_exceptions(angle: u8, scrolling: bool) {
    use ink_review::{capture, clip::Clips, layout};
    let mut board = Board::new();
    let mut frame = Node {
        id: "viewport".into(),
        kind: Kind::Frame,
        x: 30.,
        y: 50.,
        rotation: f32::from(angle % 90),
        clip: true,
        ..Node::default()
    };
    if scrolling {
        frame
            .design
            .prototype
            .insert("scroll".into(), json!("vertical"));
    }
    board.add(None, frame);
    for (id, y) in [("edge", 80.), ("gone", 140.), ("hidden", 10.)] {
        board.add(
            Some("viewport"),
            Node {
                id: id.into(),
                x: 20.,
                y,
                width: 40.,
                height: 40.,
                visible: id != "hidden",
                ..Node::default()
            },
        );
    }
    let scene = resolve_for_editor(&board.0);
    let clips = Clips::new(&scene);
    prop_assert!(clips.get("gone").unwrap().full);
    let edge = clips.get("edge").unwrap();
    prop_assert!(!edge.full);
    let warnings = layout::check(&scene, |_| true);
    prop_assert_eq!(warnings.len(), if scrolling { 0 } else { 2 });
    let crop = scene.get("viewport").unwrap().bounds;
    let legend = capture::marks(&scene, Some("viewport"), crop, 1.);
    prop_assert_eq!(legend.marks.len(), 2);
    let mark = &legend.marks[1];
    let shown = edge.visible.unwrap();
    prop_assert_eq!(mark.id.as_str(), "edge");
    prop_assert!((mark.bounds.x + crop.x - shown.x).abs() < 0.001);
    prop_assert!((mark.bounds.width - shown.width).abs() < 0.001);
    let pair = capture::measure(&scene, None, crop, "viewport", "edge").unwrap();
    prop_assert!(pair.first_contains_second);
    prop_assert!(pair.gap_x < 0. && pair.gap_y < 0. && pair.overlap.is_some());
    prop_assert!(capture::measure(&scene, None, crop, "viewport", "gone").is_none());
}

#[tear_pbt::test]
fn pixel_pick_respects_mask_and_canvas_order(x: u8, locked: bool) {
    use ink_model::{MaskMode, Point};
    let mut board = Board::new();
    board.add(
        None,
        Node {
            id: "frame".into(),
            kind: Kind::Frame,
            x: 40.,
            ..Node::default()
        },
    );
    let mut mask = Node {
        id: "mask".into(),
        width: 50.,
        ..Node::default()
    };
    mask.appearance.mask = Some(MaskMode::Shape);
    board.add(Some("frame"), mask);
    board.add(
        Some("frame"),
        Node {
            id: "top".into(),
            locked,
            ..Node::default()
        },
    );
    let scene = resolve_for_editor(&board.0);
    let area = scene.get("frame").unwrap().bounds;
    let x = f32::from(x % 100) + 0.5;
    let point = Point {
        x: area.x + x,
        y: 25.,
    };
    let hits: Vec<_> =
        ink_review::capture::pick(&scene, Some("frame"), area, 2., Point { x: x * 2., y: 50. })
            .unwrap()
            .map(|item| item.node.id.as_str())
            .collect();
    prop_assert_eq!(hits[0], scene.hit(point).unwrap().node.id.as_str());
    prop_assert_eq!(hits.contains(&"top"), x < 50. && !locked);
    prop_assert!(!hits.contains(&"mask"));
    let legend = ink_review::capture::marks(&scene, Some("frame"), area, 2.);
    prop_assert_eq!(legend.marks.len(), 2);
    prop_assert_eq!(legend.marks[1].bounds.width, 100.);
}

#[path = "../../../crates/ink-desktop/src/inspector/spacing/geometry.rs"]
mod spacing;

#[tear_pbt::test]
fn distribute_edge_gaps(vertical: bool, sizes: [u8; 4], gaps: [u8; 3], anchor: u8, exact: u8) {
    use spacing::{Axis, Run};

    let axis = if vertical {
        Axis::Vertical
    } else {
        Axis::Horizontal
    };
    let mut at = -120.;
    let ids = ["d", "a", "c", "b"];
    let layers = std::array::from_fn::<_, 4, _>(|i| {
        let size = 1. + f32::from(sizes[i]);
        let rect = Rect {
            x: at,
            y: at,
            width: size,
            height: size,
        };
        at += size + f32::from(gaps.get(i).copied().unwrap_or_default());
        (ids[i], rect)
    });
    let run = Run::new(axis, layers.iter().rev().copied());
    let average = gaps.iter().copied().map(f32::from).sum::<f32>() / 3.;
    let key = ids[usize::from(anchor) % ids.len()];
    let exact = f32::from(exact) / 2.;
    for (fixed, gap) in [(None, None), (Some(key), None), (Some(key), Some(exact))] {
        let moves = run.offsets(fixed, gap);
        let mut result = layers;
        for (id, delta) in moves {
            prop_assert_ne!(id, fixed.unwrap_or(ids[0]));
            if fixed.is_none() {
                prop_assert_ne!(id, ids[3]);
            }
            prop_assert_eq!(if vertical { delta.x } else { delta.y }, 0.);
            let rect = &mut result.iter_mut().find(|(name, _)| *name == id).unwrap().1;
            rect.x += delta.x;
            rect.y += delta.y;
        }
        let expected = gap.unwrap_or(average);
        for pair in result.windows(2) {
            let (a, b) = (pair[0].1, pair[1].1);
            let actual = if vertical {
                b.y - a.y - a.height
            } else {
                b.x - a.x - a.width
            };
            prop_assert!((actual - expected).abs() < 0.0002);
        }
        let spaced = Run::new(axis, result.into_iter());
        if gap.is_some() {
            prop_assert_eq!(spaced.common_gap(), gap);
            prop_assert!(spaced.offsets(fixed, gap).is_empty());
        }
    }
}

#[tear_pbt::test]
fn exact_gap_orders_aligned_layers_by_the_other_axis(vertical: bool, size: u8, gap: u8) {
    use spacing::{Axis, Run};

    let size = 1. + f32::from(size);
    let gap = f32::from(gap);
    let axis = if vertical {
        Axis::Vertical
    } else {
        Axis::Horizontal
    };
    let mut second = Rect {
        width: size,
        height: size,
        ..Rect::default()
    };
    let first = second;
    if vertical {
        second.x = size;
    } else {
        second.y = size;
    }
    let run = Run::new(axis, [("a", second), ("b", first)].into_iter());
    let moves = run.offsets(Some("a"), Some(gap));
    prop_assert_eq!(moves.len(), 1);
    let (id, delta) = moves[0];
    prop_assert_eq!(id, "b");
    prop_assert_eq!(if vertical { delta.y } else { delta.x }, -size - gap);
}
