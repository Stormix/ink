use ink_model::{Align, Direction, Document, Kind, Layout, Node, Rect, Sizing};
use ink_scene::resolve;
use tear_pbt::prelude::*;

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
/// Known bug: on the page or in a free frame, several filling children share the width equally.
#[tear_pbt::test(failure_dir = "none")]
#[should_panic(expected = "Minimal counterexample")]
fn known_bug_fit_frame_evens_out_filling_children(frame: Frame) {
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

/// The same rule with at most one filling child.
#[tear_pbt::test]
fn fit_frame_keeps_child_lengths(frame: Frame) {
    let mut frame = flow_frame(frame, [Mode::Fit; 2]);
    let main = axis(frame.flow);
    for leaf in frame.leaves.iter_mut().skip(1) {
        leaf.fill[main] = false;
    }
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
/// Known bug: a row or column shrinks to its content instead.
#[tear_pbt::test(failure_dir = "none")]
#[should_panic(expected = "Minimal counterexample")]
fn known_bug_nested_fill_shrinks_in_a_fit_frame(outer: Frame, inner: Frame) {
    let mut outer = flow_frame(outer, [Mode::Fit; 2]);
    outer.leaves.clear();
    let mut inner = flow_frame(inner, [Mode::Fixed; 2]);
    let main = axis(outer.flow);
    inner.modes[main] = Mode::Fill;
    inner.size = inner.size.map(|s| s + 40.);
    let mut board = alone(&outer);
    board.frame(Some("f"), "g", &inner);
    let got = sides(board.boxes(["g".into()])[0]);
    prop_assert!(
        (got[main] - inner.size[main]).abs() < 0.01,
        "got {got:?}, want {:?}",
        inner.size
    );
}

fn nested_fixed_size(outer: &Frame, inner: &Frame) -> [f32; 2] {
    let mut board = alone(outer);
    board.frame(Some("f"), "g", inner);
    sides(board.boxes(["g".into()])[0])
}

/// `fixed` uses the frame's own size wherever the frame is.
#[tear_pbt::test]
fn fixed_frames_keep_their_size(outer: Frame, inner: Frame) {
    let mut inner = inner;
    inner.modes = [Mode::Fixed; 2];
    inner.size = inner.size.map(|s| s + 24.);
    prop_assert_eq!(nested_fixed_size(&outer, &inner), inner.size);
}

/// Known bug: padding wider than a fixed frame makes it grow, but only inside a row or column.
#[tear_pbt::test(failure_dir = "none")]
#[should_panic(expected = "Minimal counterexample")]
fn known_bug_padding_grows_a_nested_fixed_frame(outer: Frame, inner: Frame) {
    let mut inner = inner;
    inner.modes = [Mode::Fixed; 2];
    prop_assert_eq!(nested_fixed_size(&outer, &inner), inner.size);
}

/// A fitted frame looks the same on the page, in a free frame and in a row.
#[tear_pbt::test]
fn a_fitted_frame_does_not_depend_on_its_parent(frame: Frame, parent: Frame) {
    let mut frame = frame;
    frame.modes = [Mode::Fit; 2];
    // Several filling children hit known_bug_fit_frame_evens_out_filling_children.
    let main = axis(frame.flow);
    for leaf in frame.leaves.iter_mut().skip(1) {
        leaf.fill[main] = false;
    }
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
