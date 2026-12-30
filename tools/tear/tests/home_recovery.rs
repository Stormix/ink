use std::fs;

use ink_model::{Batch, Command, DEFAULT_PAGE, Document, Presence};
use ink_owner::{Library, Owner, Place, RecoveryAuthor, RecoveryOriginal, Reopen};

fn edit(owner: &Owner, author: &str, name: &str) {
    owner
        .apply(Batch {
            author: author.into(),
            request_id: format!("rename-{name}"),
            base_revision: owner.revision(),
            label: "Rename page".into(),
            commands: vec![Command::RenamePage {
                id: DEFAULT_PAGE.into(),
                name: name.into(),
            }],
        })
        .unwrap();
}

fn recover(owner: Owner) -> String {
    let Reopen::Recovery(id) = owner.close_for_restart().unwrap() else {
        panic!("missing recovery")
    };
    id
}

#[test]
fn opening_a_saved_file_preserves_every_copy_and_only_the_chosen_one_is_discarded() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let path = root.path().join("proof.ink");
    let owner = library.create(Document::default()).unwrap();
    edit(&owner, "human", "Saved");
    owner.save_as(&path).unwrap();
    let saved = fs::read(&path).unwrap();
    edit(&owner, "human", "First");
    let first = recover(owner);
    let place = Place::file(&path).unwrap();
    let original = library.open(&place).unwrap();
    assert_eq!(original.snapshot().document.pages[0].name, "Saved");
    let pending = library.recoveries().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, first);
    assert_eq!(
        library.recovery_details(&pending[0]).original,
        RecoveryOriginal::Busy
    );
    edit(&original, "human", "Second");
    let second = recover(original);
    let copies = library.recoveries().unwrap();
    assert_eq!(copies.len(), 2);
    for work in &copies {
        assert_eq!(
            library.recovery_details(work).original,
            RecoveryOriginal::Unchanged
        );
    }
    library.discard_recovery(&second).unwrap();
    assert_eq!(library.recoveries().unwrap(), pending);
    let restored = library.restore(&first).unwrap();
    assert!(!restored.separate);
    assert_eq!(restored.owner.snapshot().document.pages[0].name, "First");
    assert_eq!(fs::read(path).unwrap(), saved);
}

#[test]
fn removing_a_missing_file_from_recent_keeps_its_recovery_and_moved_original() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let path = root.path().join("before.ink");
    let moved = root.path().join("after.ink");
    let owner = library.create(Document::default()).unwrap();
    edit(&owner, "human", "Saved");
    owner.save_as(&path).unwrap();
    let saved = fs::read(&path).unwrap();
    let place = Place::file(&path).unwrap();
    edit(&owner, "human", "Only in recovery");
    let id = recover(owner);
    fs::rename(&path, &moved).unwrap();

    let pending = library.recoveries().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, id);
    assert_eq!(
        library.recovery_details(&pending[0]).original,
        RecoveryOriginal::Missing
    );
    assert!(
        library
            .entries()
            .unwrap()
            .iter()
            .any(|e| e.place == place && e.missing)
    );
    assert!(library.open(&place).is_err());
    library.forget(&place).unwrap();
    assert!(library.entries().unwrap().iter().all(|e| e.place != place));
    assert_eq!(library.recoveries().unwrap(), pending);

    let restored = library.restore(&id).unwrap();
    assert!(restored.separate);
    assert!(matches!(
        restored.owner.status().place,
        Some(Place::Draft(_))
    ));
    assert_eq!(
        restored.owner.snapshot().document.pages[0].name,
        "Only in recovery"
    );
    assert!(!path.exists());
    assert_eq!(fs::read(moved).unwrap(), saved);
}

#[test]
fn only_recorded_edits_still_applied_since_the_save_are_attributed() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let path = root.path().join("proof.ink");
    let owner = library.create(Document::default()).unwrap();
    edit(&owner, "human", "Saved");
    owner.save_as(&path).unwrap();
    owner.present(Presence {
        session: "ink-session".into(),
        name: "Raven".into(),
        ..Presence::default()
    });
    edit(&owner, "human", "Mine");
    edit(&owner, "ink-session", "Agent");
    owner.undo("human", "undo-agent", None, true).unwrap();
    owner.redo("human", "redo-agent", None, true).unwrap();
    edit(&owner, "human", "Remove me");
    owner.undo("human", "undo-last", None, true).unwrap();
    let id = recover(owner);
    let work = library.recoveries().unwrap().pop().unwrap();
    let details = library.recovery_details(&work);
    assert_eq!(details.original, RecoveryOriginal::Unchanged);
    assert_eq!(
        details.changes.unwrap(),
        vec![
            RecoveryAuthor {
                author: "You".into(),
                slot: None,
                count: 1
            },
            RecoveryAuthor {
                author: "Raven".into(),
                slot: Some(0),
                count: 1
            },
        ]
    );
    let restored = library.restore(&id).unwrap().owner;
    restored.clear_activity().unwrap();
    edit(&restored, "human", "After clear");
    let id = recover(restored);
    let work = library.recoveries().unwrap().pop().unwrap();
    assert_eq!(work.id, id);
    let details = library.recovery_details(&work);
    assert_eq!(details.original, RecoveryOriginal::Unchanged);
    assert_eq!(details.changes, None);
    let reopened = library.restore(&id).unwrap();
    assert_eq!(
        reopened.owner.snapshot().document.pages[0].name,
        "After clear"
    );
}

#[test]
fn a_recovery_without_an_original_is_restored_to_a_new_persistent_draft() {
    let root = tempfile::tempdir().unwrap();
    let library = Library::at(root.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    let Some(Place::Draft(draft)) = owner.status().place else {
        panic!()
    };
    // A competing file at the draft destination makes the keeper use a recovery copy.
    let occupied = root.path().join("drafts").join(format!("{draft}.ink"));
    fs::write(&occupied, b"preserve").unwrap();
    edit(&owner, "human", "Unsaved");
    let id = recover(owner);
    let work = library.recoveries().unwrap().pop().unwrap();
    assert_eq!(work.path, None);
    let details = library.recovery_details(&work);
    assert_eq!(details.original, RecoveryOriginal::Unsaved);
    assert_eq!(details.changes, None);
    let restored = library.restore(&id).unwrap();
    assert!(restored.separate);
    let Reopen::Stored(place @ Place::Draft(_)) = restored.owner.close_for_restart().unwrap()
    else {
        panic!()
    };
    drop(restored);
    let next = library.open(&place).unwrap();
    assert_eq!(next.snapshot().document.pages[0].name, "Unsaved");
    assert_eq!(fs::read(occupied).unwrap(), b"preserve");
    assert!(library.recoveries().unwrap().is_empty());
}
