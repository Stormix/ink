use super::Board;
use ink_model::{
    Align, Batch, ColumnTrack, Command, DEFAULT_PAGE, Direction, Kind, Layout, Node, Point, Rect,
    Sizing, Stroke,
};
use ink_owner::Owner;
use ink_scene::resolve_for_editor;
use serde_json::json;
use tear_pbt::prelude::*;

#[path = "../../../../crates/ink-desktop/src/inspector/spacing/layout.rs"]
mod layout;
use layout::{Target, measure};

fn board(direction: Direction, gap: f32, padding: f32) -> Board {
    let mut board = Board::new();
    board.add(
        None,
        Node {
            id: "frame".into(),
            kind: Kind::Frame,
            width: 180.,
            height: 180.,
            layout: Layout {
                direction,
                gap,
                padding: [padding; 4],
                line_gap: Some(7.),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    for id in ["first", "hidden", "free", "second", "third", "fourth"] {
        let mut child = Node {
            id: id.into(),
            width: 60.,
            height: 60.,
            visible: id != "hidden",
            ..Default::default()
        };
        child.flow.absolute = id == "free";
        board.add(Some("frame"), child);
    }
    board
}

fn center(area: Rect) -> Point {
    Point {
        x: area.x + area.width / 2.,
        y: area.y + area.height / 2.,
    }
}

#[tear_pbt::test]
fn layout_bands_follow_resolved_boxes(
    column: bool,
    flip: bool,
    turn: u8,
    gap: u8,
    stroke: u8,
    fit: bool,
) {
    let gap = f32::from(gap % 10 + 1);
    let stroke = f32::from(stroke % 4 + 1);
    let direction = if column {
        Direction::Column
    } else {
        Direction::Row
    };
    let mut board = board(direction, gap, 9.);
    let frame = board.0.nodes.get_mut("frame").unwrap();
    frame.flip_x = flip;
    frame.rotation = f32::from(turn);
    frame.layout.wrap = true;
    frame.flow.include_stroke = true;
    frame.stroke = Some(Stroke {
        color: "#343434".into(),
        width: stroke,
    });
    if fit {
        if column {
            frame.width_mode = Sizing::Fit;
        } else {
            frame.height_mode = Sizing::Fit;
        }
    }
    let scene = resolve_for_editor(&board.0);
    let frame = scene.get("frame").unwrap();
    let bands = measure(&scene, frame);
    let first = scene.get("first").unwrap().local;
    let second = scene.get("second").unwrap().local;
    let third = scene.get("third").unwrap().local;
    prop_assert_eq!(first.x, 9. + stroke);
    prop_assert_eq!(first.y, 9. + stroke);
    prop_assert_eq!(bands.len(), 7);
    prop_assert_eq!(bands[0].area.height, first.y);
    prop_assert_eq!(bands[3].area.width, first.x);
    prop_assert_eq!(bands[4].target, Target::Gap);
    prop_assert_eq!(bands[5].target, Target::Lines);
    prop_assert_eq!(bands[6].target, Target::Gap);
    for band in bands.iter() {
        prop_assert!(band.hit(center(band.area)));
    }
    let along = bands[4].area;
    let across = bands[5].area;
    if column {
        prop_assert_eq!((along.y, along.height), (first.y + first.height, gap));
        prop_assert_eq!(along.y + along.height, second.y);
        prop_assert_eq!((across.x, across.width), (first.x + first.width, 7.));
        prop_assert_eq!(across.x + across.width, third.x);
    } else {
        prop_assert_eq!((along.x, along.width), (first.x + first.width, gap));
        prop_assert_eq!(along.x + along.width, second.x);
        prop_assert_eq!((across.y, across.height), (first.y + first.height, 7.));
        prop_assert_eq!(across.y + across.height, third.y);
    }
}

#[tear_pbt::test]
fn distributed_space_has_no_drag_target(around: bool, column: bool) {
    let mut board = board(
        if column {
            Direction::Column
        } else {
            Direction::Row
        },
        6.,
        8.,
    );
    let layout = &mut board.0.nodes.get_mut("frame").unwrap().layout;
    layout.wrap = true;
    layout.align = if around {
        Align::SpaceAround
    } else {
        Align::SpaceBetween
    };
    layout.justify = layout.align;
    let scene = resolve_for_editor(&board.0);
    let bands = measure(&scene, scene.get("frame").unwrap());
    prop_assert_eq!(bands.len(), 7);
    for band in &bands[4..] {
        prop_assert!(band.distributed);
        prop_assert!(!band.hit(center(band.area)));
        prop_assert!([band.area.width, band.area.height][band.axis] > 7.);
    }
}

#[tear_pbt::test]
fn gaps_touch_the_grid_track_even_when_children_do_not(gap: u8, weight: u8, center: bool) {
    let gap = f32::from(gap % 15 + 1);
    let mut board = board(Direction::Grid, gap, 10.);
    board.0.version = 2;
    let frame = board.0.nodes.get_mut("frame").unwrap();
    frame.width = 560.;
    frame.layout.justify = if center { Align::Center } else { Align::End };
    frame.layout.tracks = Some(vec![
        ColumnTrack::Px(120.),
        ColumnTrack::Fr(f32::from(weight % 3 + 1)),
        ColumnTrack::Fr(1.),
    ]);
    board.0.nodes.get_mut("first").unwrap().flow.column_span = 2;
    let scene = resolve_for_editor(&board.0);
    let frame = scene.get("frame").unwrap();
    let first = scene.get("first").unwrap().grid_cell().unwrap();
    let second = scene.get("second").unwrap();
    let cell = second.grid_cell().unwrap();
    let third = scene.get("third").unwrap().grid_cell().unwrap();
    prop_assert!(second.local.x > cell.x);
    prop_assert!(scene.get("free").unwrap().grid_cell().is_none());
    prop_assert!(scene.get("hidden").unwrap().grid_cell().is_none());
    let bands = measure(&scene, frame);
    let col = bands.iter().find(|b| b.target == Target::Gap).unwrap();
    prop_assert!((col.area.x - (first.x + first.width)).abs() < 0.001);
    prop_assert_eq!(col.area.width, gap);
    prop_assert!((col.area.x + gap - cell.x).abs() < 0.001);
    let row = bands.iter().find(|b| b.target == Target::Lines).unwrap();
    prop_assert_eq!(row.area.height, 7.);
    prop_assert_eq!(row.area.y + row.area.height, third.y);
    let mut changed = board.0.clone();
    changed.nodes.get_mut("frame").unwrap().layout.gap += 4.;
    let updated = scene.updated(&board.0, &changed).unwrap();
    prop_assert_eq!(
        updated.get("second").unwrap().grid_cell(),
        resolve_for_editor(&changed)
            .get("second")
            .unwrap()
            .grid_cell()
    );
}

#[tear_pbt::test]
fn spacing_gestures_are_disposable_and_commit_once(choice: u8, delta: u8, stale: bool) {
    let board = board(Direction::Row, 12., 8.);
    let owner = Owner::new(board.0).unwrap();
    let before = owner.snapshot();
    let start = &before.document.nodes["frame"].layout;
    let target = match choice % 6 {
        0 => Target::Gap,
        1 => Target::Lines,
        n => Target::Padding(usize::from(n - 2)),
    };
    let delta = f32::from(delta % 30 + 1);
    let motion = if matches!(target, Target::Padding(1 | 2)) {
        -delta
    } else {
        delta
    };
    let axis = match target {
        Target::Lines | Target::Padding(0 | 2) => 1,
        _ => 0,
    };
    let by = target.delta(
        axis,
        Point {
            x: motion,
            y: motion,
        },
    );
    let next = target.offset(start, by).unwrap();
    prop_assert_eq!(target.value(&next), target.value(start) + delta);
    prop_assert_eq!(target.offset(start, 0.), None);
    let batch = Batch {
        author: "human".into(),
        request_id: "layout".into(),
        base_revision: before.document.revision,
        label: "Change layout".into(),
        commands: vec![Command::Update {
            id: "frame".into(),
            patch: [("layout".into(), json!(next))].into_iter().collect(),
        }],
    };
    let mut preview = ink_engine::Engine::new((*before.document).clone()).unwrap();
    preview.apply_on(DEFAULT_PAGE, batch.clone()).unwrap();
    prop_assert_eq!(&preview.document().nodes["frame"].layout, &next);
    drop(preview);
    prop_assert_eq!(&owner.snapshot().document.nodes, &before.document.nodes);
    prop_assert!(owner.history().is_empty());
    if stale {
        owner
            .apply_on(
                DEFAULT_PAGE,
                Batch {
                    author: "agent".into(),
                    request_id: "other".into(),
                    commands: vec![Command::Update {
                        id: "frame".into(),
                        patch: [("width".into(), json!(200.))].into_iter().collect(),
                    }],
                    ..batch.clone()
                },
            )
            .unwrap();
        let other = owner.snapshot();
        prop_assert!(owner.apply_current(DEFAULT_PAGE, batch, None).is_err());
        prop_assert_eq!(&owner.snapshot().document.nodes, &other.document.nodes);
    } else {
        owner.apply_current(DEFAULT_PAGE, batch, None).unwrap();
        prop_assert_eq!(&owner.snapshot().document.nodes["frame"].layout, &next);
        prop_assert_eq!(owner.history().len(), 1);
        owner.undo("human", "undo-spacing", None, true).unwrap();
        prop_assert_eq!(&owner.snapshot().document.nodes, &before.document.nodes);
    }
}
