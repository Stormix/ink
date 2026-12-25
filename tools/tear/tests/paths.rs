use ink_model::{Anchor, Contour, PathData, PathEdit, Point};
use ink_paths::{edit, insert_edits, reverse, translate};
use tear_pbt::{prop_assert, prop_assert_eq};

fn point([x, y]: [i8; 2]) -> Point {
    Point {
        x: x.into(),
        y: y.into(),
    }
}

fn curve(points: [[i8; 2]; 4]) -> PathData {
    let [start, outgoing, incoming, end] = points.map(point);
    let a = Anchor {
        position: start,
        outgoing: Some(outgoing),
        ..Anchor::default()
    };
    let b = Anchor {
        position: end,
        incoming: Some(incoming),
        ..Anchor::default()
    };
    PathData {
        contours: vec![Contour {
            anchors: vec![a, b],
            closed: false,
        }],
    }
}

fn sample(anchors: &[Anchor], t: f32) -> Point {
    let a = anchors[0];
    let b = anchors[1];
    let c = a.outgoing.unwrap_or(a.position);
    let d = b.incoming.unwrap_or(b.position);
    let u = 1. - t;
    let cubic =
        |p, q, r, s| u * u * u * p + 3. * u * u * t * q + 3. * u * t * t * r + t * t * t * s;
    Point {
        x: cubic(a.position.x, c.x, d.x, b.position.x),
        y: cubic(a.position.y, c.y, d.y, b.position.y),
    }
}

// Integer controls and dyadic sample positions keep the comparisons exact in f32.
#[tear_pbt::test]
fn splitting_preserves_the_curve(points: [[i8; 2]; 4]) {
    let mut path = curve(points);
    let original = path.contours[0].anchors.clone();
    for change in insert_edits(&path, 0, 0, 0.5).unwrap() {
        edit(&mut path, &change).unwrap();
    }
    let split = &path.contours[0].anchors;
    prop_assert_eq!(split.len(), 3);
    for half in 0..2 {
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            prop_assert_eq!(
                sample(&split[half..], t),
                sample(&original, (half as f32 + t) / 2.)
            );
        }
    }
}

#[tear_pbt::test]
fn reverse_preserves_geometry(points: [[i8; 2]; 4]) {
    let mut path = curve(points);
    let original = path.clone();
    reverse(&mut path, 0).unwrap();
    for t in [0., 0.25, 0.5, 0.75, 1.] {
        prop_assert_eq!(
            sample(&path.contours[0].anchors, t),
            sample(&original.contours[0].anchors, 1. - t)
        );
    }
    reverse(&mut path, 0).unwrap();
    prop_assert_eq!(path, original);
}

#[tear_pbt::test]
fn moving_an_anchor_carries_both_handles(
    points: [[i8; 2]; 4],
    destination: [i8; 2],
    incoming: [i8; 2],
) {
    let mut path = curve(points);
    path.contours[0].anchors[0].incoming = Some(point(incoming));
    let before = path.contours[0].anchors.clone();
    let position = point(destination);
    edit(
        &mut path,
        &PathEdit::Move {
            contour: 0,
            index: 0,
            position,
        },
    )
    .unwrap();
    let after = &path.contours[0].anchors;
    prop_assert_eq!(after[0].position, position);
    prop_assert_eq!(after[1], before[1]);
    let offsets = |a: Anchor| {
        [a.incoming, a.outgoing].map(|p| {
            let p = p.unwrap();
            (p.x - a.position.x, p.y - a.position.y)
        })
    };
    prop_assert_eq!(offsets(after[0]), offsets(before[0]));
}

#[tear_pbt::test]
fn invalid_edits_are_atomic(points: [[i8; 2]; 4], extra: u8) {
    let mut path = curve(points);
    let original = path.clone();
    for change in [
        PathEdit::Delete {
            contour: 0,
            index: 2 + usize::from(extra),
        },
        PathEdit::DeleteContour {
            contour: 1 + usize::from(extra),
        },
        PathEdit::Move {
            contour: 0,
            index: 0,
            position: Point { x: f32::NAN, y: 1. },
        },
        PathEdit::AddContour {
            contour: Contour::default(),
        },
    ] {
        prop_assert!(edit(&mut path, &change).is_err());
        prop_assert_eq!(&path, &original);
    }
}

#[tear_pbt::test]
fn translation_round_trip(points: [[i8; 2]; 4], delta: [i8; 2], closed: bool) {
    let mut path = curve(points);
    path.contours[0].closed = closed;
    let original = path.clone();
    let Point { x, y } = point(delta);
    translate(&mut path, x, y);
    let moved = path.contours[0].anchors[0].position;
    prop_assert_eq!(moved.x, original.contours[0].anchors[0].position.x + x);
    prop_assert_eq!(moved.y, original.contours[0].anchors[0].position.y + y);
    translate(&mut path, -x, -y);
    prop_assert_eq!(path, original);
}
