use super::Board;
use ink_model::{Batch, Command, DEFAULT_PAGE, Direction, Kind, Node};
use ink_owner::Owner;
use ink_scene::{resolve_for_editor, tidy::Unavailable};
use serde_json::json;
use tear_pbt::prelude::*;

fn cards(rotation: f32, flipped: bool) -> (Board, Vec<String>) {
    let mut board = Board::new();
    board.add(
        None,
        Node {
            id: "board-frame".into(),
            kind: Kind::Frame,
            width: 900.,
            height: 700.,
            rotation,
            flip_x: flipped,
            clip: true,
            ..Default::default()
        },
    );
    for (id, x, y, width, height) in [
        ("c", 242., 28., 60., 55.),
        ("e", 135., 124., 92., 74.),
        ("b", 130., 24., 73., 60.),
        ("d", 20., 119., 72., 64.),
        ("a", 26., 26., 80., 70.),
    ] {
        board.add(
            Some("board-frame"),
            Node {
                id: id.into(),
                x,
                y,
                width,
                height,
                ..Default::default()
            },
        );
    }
    let ids = board.0.nodes["board-frame"].children.clone();
    (board, ids)
}

#[tear_pbt::test]
fn uneven_rows_have_one_spatial_order(angle: i16, flip: bool, gaps: [u8; 2]) {
    let (board, mut ids) = cards(f32::from(angle % 360), flip);
    let scene = resolve_for_editor(&board.0);
    let layout = scene.tidy(&ids).unwrap();
    ids.reverse();
    prop_assert_eq!(&layout, &scene.tidy(&ids).unwrap());
    prop_assert_eq!(layout.columns(), 3);
    let [x, y] = gaps.map(f32::from);
    let expected = [
        ("a", 20., 24.),
        ("b", 100. + x, 24.),
        ("c", 192. + 2. * x, 24.),
        ("d", 20., 94. + y),
        ("e", 100. + x, 94. + y),
    ];
    let moves = layout.offsets(3, [x, y]);
    prop_assert_eq!(moves.len(), 5);
    for ((id, offset), (want, left, top)) in moves.into_iter().zip(expected) {
        let before = scene.get(id).unwrap().local;
        prop_assert_eq!(id, want);
        prop_assert_eq!((before.x + offset.x, before.y + offset.y), (left, top));
    }
    let handles: Vec<_> = layout.handles().map(|h| (h.axis, h.divider)).collect();
    prop_assert_eq!(handles, vec![(0, 1), (0, 2), (1, 1)]);
}

#[tear_pbt::test]
fn tidy_preview_is_disposable_and_the_batch_is_atomic(cols: u8, stale: bool, reverse: bool) {
    let (board, mut ids) = cards(31., true);
    if reverse {
        ids.reverse();
    }
    let owner = Owner::new(board.0).unwrap();
    let before = owner.snapshot();
    let cols = usize::from(cols % 5) + 1;
    let layout = before.scene.tidy(&ids).unwrap();
    let commands = layout
        .offsets(cols, [14., 19.])
        .into_iter()
        .map(|(id, d)| {
            let node = &before.document.nodes[id];
            Command::Update {
                id: id.into(),
                patch: [
                    ("x".into(), json!(node.x + d.x)),
                    ("y".into(), json!(node.y + d.y)),
                ]
                .into_iter()
                .collect(),
            }
        })
        .collect();
    let batch = Batch {
        author: "human".into(),
        request_id: "tidy".into(),
        base_revision: before.document.revision,
        label: "Tidy up".into(),
        commands,
    };
    let mut preview = ink_engine::Engine::new((*before.document).clone()).unwrap();
    preview.apply_on(DEFAULT_PAGE, batch.clone()).unwrap();
    let planned = resolve_for_editor(preview.document()).tidy(&ids).unwrap();
    prop_assert_eq!(planned.columns(), cols);
    prop_assert!(
        planned
            .offsets(cols, [14., 19.])
            .iter()
            .all(|(_, d)| d.x == 0. && d.y == 0.)
    );
    prop_assert_eq!(owner.revision(), before.document.revision);
    prop_assert!(owner.history().is_empty());
    if stale {
        owner
            .apply_on(
                DEFAULT_PAGE,
                Batch {
                    author: "agent".into(),
                    request_id: "move".into(),
                    commands: vec![Command::Update {
                        id: "d".into(),
                        patch: [("x".into(), json!(51.))].into_iter().collect(),
                    }],
                    ..batch.clone()
                },
            )
            .unwrap();
        let newer = owner.snapshot();
        prop_assert!(owner.apply_current(DEFAULT_PAGE, batch, None).is_err());
        prop_assert_eq!(&owner.snapshot().document.nodes, &newer.document.nodes);
        return;
    }
    owner.apply_current(DEFAULT_PAGE, batch, None).unwrap();
    let after = owner.snapshot();
    prop_assert_eq!(&after.document.nodes, &preview.document().nodes);
    prop_assert_eq!(&after.document.roots, &before.document.roots);
    for (id, old) in &before.document.nodes {
        let changed = &after.document.nodes[id];
        let mut expected = old.clone();
        (expected.x, expected.y) = (changed.x, changed.y);
        prop_assert_eq!(&expected, changed);
    }
    owner.undo("human", "undo-tidy", None, true).unwrap();
    prop_assert_eq!(&owner.snapshot().document.nodes, &before.document.nodes);
}

#[tear_pbt::test]
fn spacing_refuses_the_whole_incompatible_selection(angle: u8) {
    let (mut board, ids) = cards(f32::from(angle), false);
    let check = |board: &Board| resolve_for_editor(&board.0).tidy(&ids);
    for id in ["a", "board-frame"] {
        board.0.nodes.get_mut(id).unwrap().locked = true;
        prop_assert_eq!(check(&board), Err(Unavailable::Locked));
        board.0.nodes.get_mut(id).unwrap().locked = false;
    }
    let scene = resolve_for_editor(&board.0);
    prop_assert_eq!(
        scene.tidy(&["a".into(), "board-frame".into()]),
        Err(Unavailable::Parents)
    );
    prop_assert_eq!(
        scene.tidy(&["a".into(), "instance/child".into()]),
        Err(Unavailable::Virtual)
    );
    board
        .0
        .nodes
        .get_mut("board-frame")
        .unwrap()
        .layout
        .direction = Direction::Row;
    prop_assert_eq!(check(&board), Err(Unavailable::Flow));
    for id in &ids {
        board.0.nodes.get_mut(id).unwrap().flow.absolute = true;
    }
    prop_assert!(check(&board).is_ok());
}

#[tear_pbt::test]
fn gaps_use_visible_rotated_extents(angle: i16) {
    let (mut board, _) = cards(f32::from(angle % 360), true);
    let a = board.0.nodes.get_mut("a").unwrap();
    a.rotation = 90.;
    a.x = -15.;
    a.y = 25.;
    let scene = resolve_for_editor(&board.0);
    let pair = scene.tidy(&["b".into(), "a".into()]).unwrap();
    prop_assert_eq!(pair.columns(), 2);
    // a spans -10..60 after rotation, and the frame clips it to 0..60.
    prop_assert!((pair.gaps()[0] - 70.).abs() < 0.001);
    let moves = pair.offsets(2, [10., 0.]);
    prop_assert!((moves[1].1.x + 60.).abs() < 0.001);
    board.0.nodes.get_mut("a").unwrap().x = -200.;
    let scene = resolve_for_editor(&board.0);
    prop_assert_eq!(
        scene.tidy(&["a".into(), "b".into()]),
        Err(Unavailable::Hidden)
    );
}

#[tear_pbt::test]
fn spacing_excludes_masks_and_fully_masked_cards(flipped: bool) {
    let (mut board, _) = cards(0., flipped);
    let mask = board.0.nodes.get_mut("c").unwrap();
    mask.appearance.mask = Some(ink_model::MaskMode::Shape);
    mask.x = 40.;
    mask.width = 120.;
    let scene = resolve_for_editor(&board.0);
    prop_assert_eq!(
        scene.tidy(&["c".into(), "a".into()]),
        Err(Unavailable::Hidden)
    );
    prop_assert_eq!(
        scene.tidy(&["e".into(), "a".into()]),
        Err(Unavailable::Hidden)
    );
    let layout = scene.tidy(&["b".into(), "a".into()]).unwrap();
    prop_assert_eq!(layout.gaps(), [24., 0.]);
}
