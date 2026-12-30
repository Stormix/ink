use std::fs;

use ink_model::{Batch, ColumnTrack, Command, Direction, Document, Kind, Layout, Node};
use ink_owner::{Library, Place, Reopen};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[path = "../../../../crates/ink-desktop/src/edit/clip.rs"]
mod clipboard;

fn grid() -> Node {
    Node {
        id: "board".into(),
        kind: Kind::Frame,
        layout: Layout {
            direction: Direction::Grid,
            columns: Some(2),
            ..Layout::default()
        },
        ..Node::default()
    }
}

fn board() -> Document {
    let frame = grid();
    Document {
        roots: vec![frame.id.clone()],
        nodes: [(frame.id.clone(), frame)].into(),
        ..Document::default()
    }
}

#[tear_pbt::test]
fn custom_widths_are_bounded_and_exclusive(px: u16, count: u8) {
    use ColumnTrack::{Fr, Px};
    let width = f32::from(px) / 4.;
    let valid = format!("{width}px 0.125fr");
    let tracks = ColumnTrack::parse_list(&valid).unwrap();
    prop_assert_eq!(&tracks, &[Px(width), Fr(0.125)]);
    let mut node = grid();
    node.layout.tracks = Some(tracks);
    prop_assert!(node.layout.validate().is_err());
    node.layout.columns = None;
    node.layout.min_column = Some(0.);
    prop_assert!(node.layout.validate().is_err());
    node.layout.min_column = None;
    node.layout.validate().unwrap();
    node.scale(2.);
    let expected = [Px(width * 2.), Fr(0.125)];
    prop_assert_eq!(node.layout.tracks.as_deref(), Some(expected.as_slice()));
    node.layout.direction = Direction::Row;
    prop_assert!(node.layout.validate().is_err());
    node.layout.direction = Direction::Grid;
    node.layout.tracks = Some(vec![Px(0.); usize::from(count)]);
    prop_assert_eq!(node.layout.validate().is_ok(), (1..=100).contains(&count));
    for track in [
        Px(-1.),
        Px(f32::NAN),
        Px(10_000_001.),
        Fr(0.),
        Fr(-1.),
        Fr(f32::INFINITY),
        Fr(10_000_001.),
    ] {
        node.layout.tracks = Some(vec![track]);
        prop_assert!(node.layout.validate().is_err());
    }
    for bad in [
        "",
        "1fr auto",
        "-10px",
        "1fr 0fr",
        "1em",
        "1fr 1",
        "NaNpx",
        "10000001fr",
    ] {
        prop_assert!(ColumnTrack::parse_list(bad).is_none());
    }
}

#[test]
fn only_selections_with_custom_columns_need_v2() {
    use clipboard::Clip;
    let mut doc = board();
    let v1 = serde_json::to_value(&doc).unwrap();
    assert_eq!(v1["version"], 1);
    assert!(v1["nodes"]["board"]["layout"].get("tracks").is_none());
    assert_eq!(Clip::version(&doc.nodes), 1);
    let frame = doc.nodes.get_mut("board").unwrap();
    frame.layout.columns = None;
    frame.layout.tracks = ColumnTrack::parse_list("240px 1fr");
    let mut v2 = serde_json::to_value(&doc).unwrap();
    assert_eq!(v2["version"], 2);
    let opened: Document = serde_json::from_value(v2.clone()).unwrap();
    opened.validate().unwrap();
    assert_eq!(opened.nodes, doc.nodes);
    v2["version"] = json!(1);
    assert!(serde_json::from_value::<Document>(v2).is_err());
    let mut future = doc.clone();
    future.version = 3;
    assert!(future.validate().is_err());

    let clip = Clip {
        ink: Clip::version(&doc.nodes),
        source: doc.id.clone(),
        roots: doc.roots.clone(),
        nodes: doc.nodes.clone(),
        assets: Default::default(),
        motion_styles: Default::default(),
    };
    let pasted: Clip = serde_json::from_str(&serde_json::to_string(&clip).unwrap()).unwrap();
    assert_eq!(pasted.ink, 2);
    assert_eq!(pasted.nodes, doc.nodes);
    assert_eq!(super::reopened(doc).unwrap().nodes, pasted.nodes);
}

#[test]
fn columns_in_overrides_and_states_also_require_v2() {
    let custom = json!({"layout":{"direction":"grid","tracks":[{"px":120},{"fr":1}]}});
    let mut node = grid();
    node.design
        .prototype
        .insert("in:Hover".into(), custom.clone());
    assert!(node.needs_v2());
    node.design.prototype.clear();
    let patch = custom.as_object().unwrap().clone();
    node.overrides.insert("card".into(), patch);
    assert!(node.needs_v2());
    node.overrides.clear();
    assert!(!node.needs_v2());
}

#[tear_pbt::test(runs = 4)]
fn upgrading_an_existing_file_requires_a_current_local_choice() {
    super::check_saved_design((bool::arbitrary(), u8::arbitrary()), check_upgrade);
}

fn check_upgrade((copy, px): (bool, u8)) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Layout.ink");
    let library = Library::at(&folder.path().join("library")).unwrap();
    let owner = library.create(board()).unwrap();
    owner.save_as(&file).unwrap();
    let original = fs::read(&file).unwrap();
    let tracks = vec![ColumnTrack::Px(f32::from(px)), ColumnTrack::Fr(1.)];
    owner
        .apply(Batch {
            author: "human".into(),
            request_id: "columns".into(),
            base_revision: owner.revision(),
            label: "Custom columns".into(),
            commands: vec![Command::Update {
                id: "board".into(),
                patch: [(
                    "layout".into(),
                    json!({"direction":"grid", "tracks": tracks}),
                )]
                .into_iter()
                .collect(),
            }],
        })
        .unwrap();
    let first = owner.revision();
    prop_assert_eq!(owner.status().upgrade, Some(first));
    prop_assert!(owner.save().is_err());
    prop_assert!(owner.save_as(&file).is_err());
    {
        let permit = owner
            .issue_permit("helper", None, None, std::time::Instant::now)
            .unwrap();
        let helper = owner.for_request(Some(permit.clone()));
        prop_assert!(owner.for_request(None).save_as_v2(first).is_err());
        prop_assert!(helper.save().is_err());
        prop_assert!(helper.save_as_v2(first).is_err());
        permit.revoke();
        prop_assert!(helper.save().is_err());
        prop_assert!(helper.save_as_v2(first).is_err());
    }
    owner.undo("human", "undo", None, true).unwrap();
    prop_assert_eq!(owner.status().upgrade, None);
    prop_assert_eq!(owner.snapshot().document.version, 1);
    owner.redo("human", "redo", None, true).unwrap();
    prop_assert!(owner.save_as_v2(first).is_err());
    owner.set_autosave(true);
    let Reopen::Recovery(id) = owner.close_for_restart().unwrap() else {
        panic!("autosave upgraded the original")
    };
    drop(owner);
    prop_assert_eq!(fs::read(&file).unwrap(), original.clone());
    let owner = library.restore(&id).unwrap().owner;
    prop_assert_eq!(owner.status().upgrade, Some(owner.revision()));
    prop_assert_eq!(owner.snapshot().document.version, 2);
    let saved = if copy {
        let path = folder.path().join("Layout v2.ink");
        owner.save_as(&path).unwrap();
        prop_assert_eq!(fs::read(&file).unwrap(), original);
        path
    } else {
        owner.save_as_v2(owner.revision()).unwrap();
        file
    };
    prop_assert_eq!(owner.status().upgrade, None);
    owner.save().unwrap();
    drop(owner);
    let stored: Value = serde_json::from_slice(&fs::read(&saved).unwrap()).unwrap();
    prop_assert_eq!(&stored["version"], &json!(2));
    let owner = library.open(&Place::File(saved)).unwrap();
    let opened = owner.snapshot().document;
    prop_assert_eq!(opened.nodes["board"].layout.tracks.as_ref(), Some(&tracks));
    owner.undo("human", "undo-reopened", None, true).unwrap();
    prop_assert_eq!(owner.snapshot().document.version, 1);
    owner.redo("human", "redo-reopened", None, true).unwrap();
    prop_assert_eq!(owner.snapshot().document.version, 2);
    prop_assert_eq!(owner.status().upgrade, None);
}
