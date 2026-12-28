//! Width profiles, brushes, arrowheads and wiggles come from the path and the settings alone.

use ink_model::{
    Anchor, ArrowKind, Arrowhead, BooleanOp, Brush, BrushKind, Cap, Contour, Document, Join, Kind,
    Node, PathData, Point, Rect, Stroke, StrokeAlign, WidthPoint, Wiggle,
};
use serde_json::json;
use std::collections::BTreeMap;
use tear_pbt::prelude::*;

const SIDE: usize = 160;
const VIEW: Rect = Rect {
    x: 0.,
    y: 0.,
    width: 160.,
    height: 160.,
};

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Line {
    /// An open curve, an open corner, a closed curve, a rectangle or an ellipse.
    #[arbitrary(with = gens::u8_range(0..=4))]
    kind: u8,
    #[arbitrary(with = gens::u8_range(2..=12))]
    width: u8,
    #[arbitrary(with = gens::u8_range(0..=2))]
    align: u8,
    #[arbitrary(with = gens::u8_range(0..=2))]
    cap: u8,
    #[arbitrary(with = gens::u8_range(0..=2))]
    join: u8,
    #[arbitrary(with = gens::u8_range(0..=40))]
    bend: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Art {
    /// None, nib, bristle or dots.
    #[arbitrary(with = gens::u8_range(0..=3))]
    brush: u8,
    #[arbitrary(with = gens::u8_range(0..=5))]
    arrow: u8,
    #[arbitrary(with = gens::u8_range(0..=20))]
    start: u8,
    #[arbitrary(with = gens::u8_range(0..=20))]
    end: u8,
    #[arbitrary(with = gens::u8_range(0..=8))]
    wiggle: u8,
    #[arbitrary(with = gens::u8_range(8..=60))]
    length: u8,
    #[arbitrary(with = gens::u8_range(0..=10))]
    uneven: u8,
    dashed: bool,
    seed: u8,
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Corner {
    #[arbitrary(with = gens::u8_range(0..=100))]
    left: u8,
    #[arbitrary(with = gens::u8_range(0..=100))]
    top: u8,
}

fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn anchor(at: Point, incoming: Option<Point>, outgoing: Option<Point>) -> Anchor {
    Anchor {
        position: at,
        incoming,
        outgoing,
        smooth: false,
    }
}

impl Line {
    fn open(self) -> bool {
        self.kind < 2
    }

    /// In a box of 80 by 80 at 40, 40.
    fn node(self) -> Node {
        let bend = f32::from(self.bend);
        let anchors = match self.kind {
            0 => vec![
                anchor(point(0., 40.), None, Some(point(20., 40. - bend))),
                anchor(point(80., 40.), Some(point(60., 40. + bend)), None),
            ],
            1 => vec![
                anchor(point(0., 80.), None, None),
                anchor(point(40., 0.), None, None),
                anchor(point(80., 80.), None, None),
            ],
            2 => vec![
                anchor(point(0., 0.), None, Some(point(30., bend))),
                anchor(point(80., 0.), Some(point(50., bend)), None),
                anchor(point(40., 80.), None, None),
            ],
            _ => vec![],
        };
        let mut node = Node {
            id: "line".into(),
            name: "line".into(),
            kind: match self.kind {
                3 => Kind::Rectangle,
                4 => Kind::Ellipse,
                _ => Kind::Path,
            },
            x: 40.,
            y: 40.,
            width: 80.,
            height: 80.,
            stroke: Some(Stroke {
                color: "#204080".into(),
                width: self.width.into(),
            }),
            ..Node::default()
        };
        if !anchors.is_empty() {
            node.path = PathData {
                contours: vec![Contour {
                    anchors,
                    closed: self.kind == 2,
                }],
            };
            node.view_box = Some(Rect {
                x: 0.,
                y: 0.,
                width: 80.,
                height: 80.,
            });
        }
        let style = &mut node.appearance.stroke;
        let aligns = [
            StrokeAlign::Center,
            StrokeAlign::Inside,
            StrokeAlign::Outside,
        ];
        style.align = Some(aligns[if self.open() { 0 } else { self.align.into() }]);
        style.cap = [Cap::Butt, Cap::Round, Cap::Square][usize::from(self.cap)];
        style.join = [Join::Miter, Join::Round, Join::Bevel][usize::from(self.join)];
        node
    }

    fn with(self, art: Art) -> Node {
        let mut node = self.node();
        let style = &mut node.appearance.stroke;
        let at = |at: f32, width: f32| WidthPoint { at, width };
        style.width_profile = Some(vec![
            at(0., f32::from(art.start) / 10.),
            at(0.5, 1.),
            at(1., f32::from(art.end) / 10.),
        ]);
        let brushes = [BrushKind::Nib, BrushKind::Bristle, BrushKind::Dots];
        style.brush = art.brush.checked_sub(1).map(|kind| Brush {
            seed: art.seed.into(),
            ..Brush::new(brushes[usize::from(kind)])
        });
        let arrows = [
            ArrowKind::Line,
            ArrowKind::Triangle,
            ArrowKind::Circle,
            ArrowKind::Diamond,
            ArrowKind::Bar,
        ];
        style.end_arrow = art.arrow.checked_sub(1).map(|kind| Arrowhead {
            kind: arrows[usize::from(kind)],
            size: 3.,
        });
        style.wiggle = (art.wiggle > 0).then(|| Wiggle {
            size: art.wiggle.into(),
            length: art.length.into(),
            uneven: f32::from(art.uneven) / 10.,
            seed: art.seed.into(),
            ..Wiggle::default()
        });
        if art.dashed {
            style.dashes = vec![14., 9.];
        }
        node
    }
}

fn document(mut node: Node) -> Document {
    let mut doc = Document::default();
    node.page_id = doc.pages[0].id.clone();
    doc.roots.push(node.id.clone());
    doc.nodes.insert(node.id.clone(), node);
    doc
}

fn draw(doc: &Document, view: Rect, scale: f32) -> Vec<u8> {
    ink_scene::raster(doc, &ink_scene::resolve(doc), view, scale).unwrap()
}

fn alphas(pixels: &[u8]) -> Vec<u8> {
    pixels.chunks_exact(4).map(|pixel| pixel[3]).collect()
}

/// How many pixels differ by more than `slack` in coverage.
fn differing(a: &[u8], b: &[u8], slack: u8) -> usize {
    assert_eq!(a.len(), b.len());
    let pairs = a.iter().zip(b);
    pairs.filter(|(a, b)| a.abs_diff(**b) > slack).count()
}

/// The outline worked out here has to agree with the one an ordinary stroke gets.
#[tear_pbt::test]
fn an_even_profile_looks_like_a_plain_stroke(line: Line) {
    let plain = document(line.node());
    let mut node = line.node();
    let at = |at: f32, width: f32| WidthPoint { at, width };
    node.appearance.stroke.width_profile = Some(vec![at(0., 1.), at(1., 1.000_001)]);
    prop_assert!(!node.appearance.stroke.art().is_empty());
    let (a, b) = (draw(&plain, VIEW, 1.), draw(&document(node), VIEW, 1.));
    let count = differing(&alphas(&a), &alphas(&b), 48);
    prop_assert!(count <= 8, "{count} pixels differ");
}

#[tear_pbt::test]
fn a_taper_only_takes_away(line: Line, art: Art) {
    let plain = document(line.node());
    let mut node = line.node();
    let at = |at: f32, width: f32| WidthPoint { at, width };
    let ends = [art.start, art.end].map(|end| f32::from(end.min(9)) / 10.);
    node.appearance.stroke.width_profile =
        Some(vec![at(0., ends[0]), at(0.5, 1.), at(1., ends[1])]);
    let whole = alphas(&draw(&plain, VIEW, 1.));
    let thin = alphas(&draw(&document(node.clone()), VIEW, 1.));
    // The pen and the filled outline use different edge approximations. Check
    // containment to a quarter of a pixel, including at the join of a closed path.
    let side = SIDE * 4;
    let reference = alphas(&draw(&plain, VIEW, 4.));
    let tapered = alphas(&draw(&document(node), VIEW, 4.));
    for (i, &coverage) in tapered.iter().enumerate() {
        if coverage <= reference[i] {
            continue;
        }
        let neighbors = [i - side, i - 1, i + 1, i + side];
        prop_assert!(
            neighbors.iter().any(|&j| reference[j] >= coverage),
            "taper extends beyond the stroke at ({}, {})",
            i % side,
            i / side
        );
    }
    let sum = |alphas: &[u8]| alphas.iter().map(|alpha| u64::from(*alpha)).sum::<u64>();
    prop_assert!(sum(&thin) < sum(&whole));
    prop_assert!(sum(&thin) > 0);
}

/// Scaling a layer and zooming in on it give the same picture.
#[tear_pbt::test]
fn strokes_scale_with_their_layer(line: Line, art: Art) {
    let node = line.with(art);
    let mut large = node.clone();
    for side in [
        &mut large.x,
        &mut large.y,
        &mut large.width,
        &mut large.height,
    ] {
        *side *= 2.;
    }
    large.stroke.as_mut().unwrap().width *= 2.;
    large.appearance.scale(2.);
    let view = Rect {
        width: 320.,
        height: 320.,
        ..VIEW
    };
    let zoomed = alphas(&draw(&document(node), VIEW, 2.));
    let scaled = alphas(&draw(&document(large), view, 1.));
    let count = differing(&zoomed, &scaled, 24);
    prop_assert!(count <= 12, "{count} pixels differ");
}

/// The canvas draws in tiles, and none of them may cut a stroke off.
#[tear_pbt::test]
fn pieces_match_the_whole(line: Line, art: Art, corner: Corner) {
    let doc = document(line.with(art));
    let whole = alphas(&draw(&doc, VIEW, 1.));
    let part = Rect {
        x: corner.left.into(),
        y: corner.top.into(),
        width: 60.,
        height: 60.,
    };
    let piece = alphas(&draw(&doc, part, 1.));
    let [left, top] = [corner.left, corner.top].map(usize::from);
    let cut: Vec<u8> = (top..top + 60)
        .flat_map(|y| whole[y * SIDE + left..y * SIDE + left + 60].to_vec())
        .collect();
    let count = differing(&piece, &cut, 4);
    prop_assert!(count <= 6, "{count} pixels differ");
}

#[tear_pbt::test]
fn everything_painted_is_within_reach(line: Line, art: Art) {
    let doc = document(line.with(art));
    let scene = ink_scene::resolve(&doc);
    let reach = scene.get("line").unwrap().reach;
    prop_assert!(
        [reach.x, reach.y, reach.width, reach.height]
            .iter()
            .all(|v| v.is_finite())
    );
    let pixels = alphas(&draw(&doc, VIEW, 1.));
    for (at, _) in pixels.iter().enumerate().filter(|(_, alpha)| **alpha > 0) {
        let (x, y) = ((at % SIDE) as f32, (at / SIDE) as f32);
        prop_assert!(x + 1. >= reach.x - 0.01 && x <= reach.x + reach.width + 0.01);
        prop_assert!(y + 1. >= reach.y - 0.01 && y <= reach.y + reach.height + 0.01);
    }
}

/// A pointed head ends on the last anchor, also on a line that wiggles.
#[tear_pbt::test]
fn a_triangle_points_at_the_end(art: Art) {
    let line = Line {
        kind: 0,
        width: 6,
        align: 0,
        cap: 0,
        join: 0,
        bend: 0,
    };
    let mut node = line.with(Art { brush: 0, ..art });
    node.appearance.stroke.end_arrow = Some(Arrowhead {
        kind: ArrowKind::Triangle,
        size: 4.,
    });
    let pixels = alphas(&draw(&document(node), VIEW, 1.));
    let row = |x: usize| (0..SIDE).filter(|y| pixels[y * SIDE + x] > 127).count();
    prop_assert!((121..SIDE).all(|x| row(x) == 0));
    prop_assert!(row(102) >= 14, "{}", row(102));
}

/// A boolean group strokes its outline like the path it flattens into.
#[tear_pbt::test]
fn a_boolean_group_matches_its_path(line: Line, art: Art) {
    let shape = Line {
        kind: 3 + line.kind % 2,
        ..line
    };
    let look = shape.with(art);
    let bare = |id: &str, x: f32| Node {
        id: id.into(),
        name: id.into(),
        x,
        y: 0.,
        width: 60.,
        height: 80.,
        kind: look.kind,
        page_id: "page-1".into(),
        ..Node::default()
    };
    let mut group = Node {
        id: "line".into(),
        name: "line".into(),
        kind: Kind::Group,
        children: vec!["a".into(), "b".into()],
        ..look.clone()
    };
    group.shape.boolean = Some(BooleanOp::Union);
    let mut doc = document(group.clone());
    let page = doc.pages[0].id.clone();
    let mut nodes = BTreeMap::new();
    for mut child in [bare("a", 0.), bare("b", 20.)] {
        child.page_id = page.clone();
        nodes.insert(child.id.clone(), child.clone());
        doc.nodes.insert(child.id.clone(), child);
    }
    nodes.insert(group.id.clone(), group.clone());
    let flat = ink_paths::flatten(&nodes, &group, false).unwrap();
    prop_assert_eq!(flat.appearance.stroke.art(), group.appearance.stroke.art());
    let together = alphas(&draw(&doc, VIEW, 1.));
    let alone = alphas(&draw(&document(flat), VIEW, 1.));
    prop_assert!(together.iter().any(|alpha| *alpha > 0));
    let count = differing(&together, &alone, 48);
    prop_assert!(count <= 12, "{count} pixels differ");
}

/// On a path that grows bit by bit, an uneven line changes bit by bit and never jumps.
#[tear_pbt::test]
fn a_moving_path_keeps_its_wiggle(art: Art, turn: Corner) {
    let line = |height: f32| {
        let mut node = Line {
            kind: 4,
            width: 4,
            align: 0,
            cap: 0,
            join: 0,
            bend: 0,
        }
        .node();
        node.height = height;
        node.appearance.stroke.wiggle = Some(Wiggle {
            size: art.wiggle.into(),
            length: art.length.into(),
            seed: art.seed.into(),
            ..Wiggle::default()
        });
        alphas(&draw(&document(node), VIEW, 1.))
    };
    let height = 40. + f32::from(turn.left) / 2.;
    let count = differing(&line(height), &line(height + 0.02), 64);
    prop_assert!(count <= 4, "{count} pixels jumped");
}

#[tear_pbt::test]
fn exports_stay_vector(line: Line, art: Art) {
    let doc = document(line.with(Art { start: 5, ..art }));
    let scene = ink_scene::resolve(&doc);
    let svg = ink_scene::svg(&doc, &scene, None).unwrap();
    prop_assert!(svg.contains("<path"));
    let html = ink_scene::html(&doc, &scene, &[]).unwrap().markup;
    for text in [&svg, &html] {
        prop_assert!(!text.contains("<image") && !text.contains("NaN") && !text.contains("inf"));
        prop_assert!(
            !text.contains("stroke-width"),
            "written as an ordinary stroke"
        );
    }
}

#[tear_pbt::test]
fn settings_are_saved_and_checked(line: Line, art: Art) {
    let bare = serde_json::to_value(line.node()).unwrap();
    for key in [
        "width_profile",
        "brush",
        "start_arrow",
        "end_arrow",
        "wiggle",
    ] {
        prop_assert!(bare["appearance"]["stroke"].get(key).is_none());
    }
    let node = line.with(art);
    let saved = serde_json::to_string(&node).unwrap();
    prop_assert_eq!(&serde_json::from_str::<Node>(&saved).unwrap(), &node);
    prop_assert!(node.appearance.validate().is_ok());
    let patch = |stroke: serde_json::Value| {
        let look = json!({ "stroke": stroke });
        node.patched(&ink_model::Patch::from_iter([(
            "appearance".to_owned(),
            look,
        )]))
        .unwrap()
        .appearance
    };
    prop_assert!(patch(json!({})).stroke.art().is_empty());
    let named = patch(json!({"wiggle": {}, "brush": null, "end_arrow": {"kind": "bar"}}));
    prop_assert_eq!(named.stroke.wiggle, Some(Wiggle::default()));
    prop_assert!(named.validate().is_ok());
    for wrong in [
        json!({"width_profile": []}),
        json!({"width_profile": [{"at": 0.5, "width": 1}, {"at": 0.5, "width": 2}]}),
        json!({"width_profile": [{"at": 0, "width": -1}, {"at": 1, "width": 1}]}),
        json!({"brush": {"kind": "bristle", "bristles": 1}}),
        json!({"brush": {"kind": "dots", "spacing": 0}}),
        json!({"end_arrow": {"size": 0}}),
        json!({"wiggle": {"length": 0}}),
        json!({"wiggle": {"uneven": 2}}),
    ] {
        prop_assert!(patch(wrong).validate().is_err());
    }
}
