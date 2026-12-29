use ink_model::{Batch, Command, Document, Kind};
use ink_owner::{Library, Owner, Reopen, Starter};
use serde_json::json;
use tear_pbt::prelude::*;

#[test]
fn somna_entries_share_the_download_and_play_its_recording() {
    let download: Document =
        serde_json::from_slice(include_bytes!("../../../../apps/web/public/Somna-v1.ink")).unwrap();
    for starter in [Starter::Booking, Starter::Night, Starter::Cabin] {
        let mut copy = starter.copy().unwrap();
        assert_ne!(copy.id, download.id);
        assert_eq!(copy.revision, 0);
        assert_eq!(starter.target(&copy), Some(starter.frame()));
        copy.id.clone_from(&download.id);
        copy.revision = download.revision;
        assert_eq!(copy, download);
    }
    let owner = Owner::new(download).unwrap();
    let snapshot = owner.snapshot();
    let checks = ink_scene::play::replay_all(&snapshot.document, &snapshot.scene);
    assert!(!checks.is_empty());
    assert!(checks.iter().all(|check| check.passed), "{checks:?}");
}

// Each trial persists two independent drafts and reopens them from disk.
#[tear_pbt::test(profile = "nightly", runs = 100)]
fn starter_copies_keep_separate_edits(pick: u8, number: u16) {
    let starter = Starter::ALL[usize::from(pick) % Starter::ALL.len()];
    let folder = tempfile::tempdir().unwrap();
    let library = Library::at(folder.path()).unwrap();
    let first = library.create(starter.copy().unwrap()).unwrap();
    let second = library.create(starter.copy().unwrap()).unwrap();
    let original = second.snapshot().document;
    let before = first.snapshot().document;
    prop_assert_ne!(&before.id, &original.id);
    let text = original
        .nodes
        .values()
        .find(|node| node.kind == Kind::Text)
        .unwrap();
    let replacement = format!("Edited {number}");
    first
        .apply(Batch {
            author: "human".into(),
            request_id: "edit".into(),
            base_revision: first.revision(),
            label: "Edit text".into(),
            commands: vec![Command::Update {
                id: text.id.clone(),
                patch: ink_model::Patch::from_iter([("text".into(), json!(replacement))]),
            }],
        })
        .unwrap();
    let edited = first.snapshot().document;
    prop_assert_eq!(&edited.nodes[&text.id].text, &replacement);
    let close = |owner: Owner| {
        let Reopen::Stored(place) = owner.close_for_restart().unwrap() else {
            panic!("expected a stored draft")
        };
        place
    };
    let a = close(first);
    let b = close(second);
    prop_assert_ne!(&a, &b);
    prop_assert_eq!(library.open(&a).unwrap().snapshot().document, edited);
    prop_assert_eq!(library.open(&b).unwrap().snapshot().document, original);
}

#[test]
fn starters_skip_missing_and_hidden_frames() {
    let mut doc = Starter::Night.copy().unwrap();
    doc.roots.retain(|root| root != "night");
    assert_eq!(Starter::Night.target(&doc), Some("booking"));
    doc.nodes.get_mut("booking").unwrap().visible = false;
    assert_eq!(Starter::Night.target(&doc), Some("cabin"));
    doc.roots.clear();
    assert_eq!(Starter::Night.target(&doc), None);
    let player = Starter::Player.copy().unwrap();
    assert_eq!(Starter::Player.target(&player), Some("player"));
    assert_eq!(player.nodes["cover"].name, "Cover");
}
