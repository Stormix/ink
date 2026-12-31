use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use ink_engine::TaskAction;
use ink_model::{Batch, Command, DEFAULT_PAGE, Document, Presence};
use ink_owner::{
    ACTIVITY_PALETTE, Library, Owner, Place, Reopen, SESSION_SLOTS, activity::Action, fallback_slot,
};
use tear_pbt::prelude::*;

#[path = "activity/preview.rs"]
mod preview;

#[tear_pbt::test]
fn colors_follow_connections(seed: u16) {
    let owner = Owner::new(Document::default()).unwrap();
    let connect = |session: &str| {
        owner.present(Presence {
            session: session.into(),
            name: "Agent".into(),
            ..Presence::default()
        });
        owner.session_slot(session).unwrap()
    };
    for i in 0..SESSION_SLOTS {
        prop_assert_eq!(connect(&i.to_string()), i);
    }
    let extra = format!("extra-{seed}");
    let shared = connect(&extra);
    prop_assert_eq!(shared, fallback_slot(&extra));
    let free = (shared + 1) % SESSION_SLOTS;
    owner.disconnect(&free.to_string());
    prop_assert_eq!(connect(&extra), shared);
    prop_assert_eq!(connect("next"), free);
    owner.present(Presence {
        session: "human".into(),
        human: true,
        ..Presence::default()
    });
    prop_assert_eq!(owner.session_slot("human"), None);
}

fn edit(owner: &Owner, author: &str, name: &str) -> Batch {
    Batch {
        author: author.into(),
        request_id: format!("private-request-{name}"),
        base_revision: owner.revision(),
        label: "Bearer private-token C:/private/board.ink".into(),
        commands: vec![Command::RenamePage {
            id: DEFAULT_PAGE.into(),
            name: name.into(),
        }],
    }
}

fn files(root: &Path, extension: &str) -> Vec<PathBuf> {
    fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == extension))
        .collect()
}

#[test]
fn log_captures_the_actor_and_exact_replay_order_without_request_data() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = Library::at(root).unwrap();
    let owner = library.create(Document::default()).unwrap();
    let path = root.join("board.ink");
    let agent = "private-session";
    owner.present(Presence {
        session: agent.into(),
        name: "Raven".into(),
        ..Presence::default()
    });
    let task = owner.begin_task(agent, "task").unwrap();
    let start = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    for name in ["private-first", "private-second"] {
        let batch = edit(&owner, agent, name);
        owner
            .apply_in_task(DEFAULT_PAGE, batch.clone(), Some(&task))
            .unwrap();
        owner
            .apply_in_task(DEFAULT_PAGE, batch, Some(&task))
            .unwrap();
    }
    owner.disconnect(agent);
    owner
        .replay_task("human", "undo-task", &task, 2, TaskAction::Undo, true)
        .unwrap();
    owner
        .replay_task("human", "redo-task", &task, 3, TaskAction::Redo, true)
        .unwrap();
    owner.present(Presence {
        session: "other".into(),
        name: "Bearer private-token".into(),
        ..Presence::default()
    });
    owner.apply(edit(&owner, "other", "private-third")).unwrap();
    owner.undo("human", "undo", None, true).unwrap();
    owner.redo("human", "redo", None, true).unwrap();
    owner.apply(edit(&owner, "human", "private-third")).unwrap();
    let mut invalid = edit(&owner, "human", "invalid");
    invalid.base_revision = 99;
    assert!(owner.apply(invalid).is_err());
    let log = owner.activity().unwrap();
    let e = &log.events;
    assert_eq!(e.len(), 7);
    for (i, event) in e.iter().enumerate() {
        assert!(event.time_ms >= start);
        assert_eq!(event.revision, i as u64 + 1);
        assert_eq!(event.lineage, log.lineage);
        assert!(event.pages_changed);
        assert_eq!(event.palette, ACTIVITY_PALETTE);
    }
    assert_eq!(e[0].author, "Raven");
    assert_eq!(e[0].slot, Some(0));
    assert_eq!(e[2].author, "You");
    assert_eq!(e[2].slot, None);
    assert_eq!(e[2].action, Action::Undo(vec![2, 1]));
    assert_eq!(e[3].action, Action::Redo(vec![1, 2]));
    assert_eq!(e[4].author, "Agent");
    assert_eq!(e[5].action, Action::Undo(vec![5]));
    assert_eq!(e[6].action, Action::Redo(vec![5]));
    owner.save_as(&path).unwrap();
    let raw = fs::read_to_string(&files(&root.join("activity"), "activity")[0]).unwrap();
    assert!(!raw.contains("private"));
    let design = fs::read_to_string(&path).unwrap();
    assert!(!design.contains("Raven") && !design.contains("time_ms"));
    assert!(owner.for_request(None).activity().is_err());
    assert!(owner.for_request(None).activity_stamp().is_none());
    assert!(owner.for_request(None).clear_activity().is_err());
    drop(owner);
    let reopened = library.open(&Place::file(&path).unwrap()).unwrap();
    assert_eq!(reopened.activity().unwrap().events, log.events);
}

#[test]
fn home_reads_only_the_saved_log_and_clear_invalidates_it_without_a_design_change() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.present(Presence {
        session: "one".into(),
        name: "Raven".into(),
        ..Presence::default()
    });
    owner.apply(edit(&owner, "one", "first")).unwrap();
    let path = temp.path().join("board.ink");
    owner.save_as(&path).unwrap();
    let entries = library.entries().unwrap();
    let place = &entries[0].place;
    let stamp = library.activity_stamp(place).unwrap();
    let saved = owner.activity().unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(owner.activity_stamp(), Some((1, saved.lineage)));
    owner.apply(edit(&owner, "human", "not saved")).unwrap();

    let summary = library.saved_activity(place).unwrap();
    assert_eq!(summary.events, saved.events);
    assert_eq!(summary.lineage, saved.lineage);
    assert_eq!(library.activity_stamp(place), Some(stamp));
    assert_eq!(library.entries().unwrap(), entries);
    let revision = owner.revision();
    assert_eq!(owner.activity_stamp(), Some((revision, saved.lineage)));
    owner.clear_activity().unwrap();
    assert_eq!(owner.revision(), revision);
    assert_ne!(owner.activity_stamp().unwrap().1, saved.lineage);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(library.activity_stamp(place), None);
    assert!(library.saved_activity(place).is_none());
}

#[test]
fn home_can_scrub_saved_edits_without_opening_or_changing_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.apply(edit(&owner, "agent", "first")).unwrap();
    owner.apply(edit(&owner, "human", "second")).unwrap();
    let path = temp.path().join("board.ink");
    owner.save_as(&path).unwrap();
    let place = Place::file(&path).unwrap();
    let bytes = fs::read(&path).unwrap();
    let entries = library.entries().unwrap();
    let events = library.saved_activity(&place).unwrap().events;
    for (event, name) in events.iter().zip(["first", "second"]) {
        let image = library.saved_preview(&place, event).unwrap();
        assert_eq!(image.document.revision, event.revision);
        assert_eq!(image.document.pages[0].name, name);
        assert!(image.presence.is_empty());
        assert!(image.history.is_empty());
    }
    assert_eq!(events.len(), 2);
    assert_eq!(library.entries().unwrap(), entries);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    owner.clear_activity().unwrap();
    assert!(library.saved_preview(&place, &events[0]).is_none());
    assert!(library.saved_preview(&place, &events[1]).is_none());
}

#[test]
fn home_rejects_replaced_designs_and_damaged_activity() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.apply(edit(&owner, "human", "first")).unwrap();
    let path = temp.path().join("board.ink");
    owner.save_as(&path).unwrap();
    drop(owner);
    let place = Place::file(&path).unwrap();
    let events = library.saved_activity(&place).unwrap().events;
    let original = fs::read_to_string(&path).unwrap();
    let replacement = original.replace("first", "other");
    assert_ne!(replacement, original);
    assert_eq!(replacement.len(), original.len());
    fs::write(&path, replacement).unwrap();
    assert!(library.saved_activity(&place).is_none());
    assert!(library.saved_preview(&place, &events[0]).is_none());

    fs::write(&path, original).unwrap();
    assert_eq!(library.saved_activity(&place).unwrap().events.len(), 1);
    let log = files(&temp.path().join("activity"), "activity")
        .pop()
        .unwrap();
    let damaged = fs::read_to_string(&log).unwrap().replace("You", "Sam");
    fs::write(&log, &damaged).unwrap();
    assert!(library.saved_activity(&place).is_none());
    assert_eq!(fs::read_to_string(log).unwrap(), damaged);
    fs::remove_file(path).unwrap();
    assert_eq!(library.activity_stamp(&place), None);
}

#[test]
fn copies_and_reused_revisions_never_inherit_discarded_edits() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = Library::at(root).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.apply(edit(&owner, "human", "first")).unwrap();
    let Reopen::Stored(draft) = owner.close_for_restart().unwrap() else {
        panic!()
    };
    drop(owner);
    let owner = library.open(&draft).unwrap();
    assert_eq!(owner.activity().unwrap().events.len(), 1);
    let snapshot = owner
        .freeze_checkpoint()
        .unwrap()
        .save("Saved", "")
        .unwrap();
    let fresh = library.restore_checkpoint(&snapshot.id).unwrap();
    assert!(fresh.activity().unwrap().events.is_empty());
    let copy = owner.save_copy(root, "copy").unwrap();
    let separate = library.open(&Place::File(copy.path)).unwrap();
    assert!(separate.activity().unwrap().events.is_empty());
    owner.save_as(&root.join("first.ink")).unwrap();
    let path = owner.rename("Second", "human", "rename").unwrap().unwrap();
    let place = Place::File(path.clone());
    let saved = owner.activity().unwrap();
    assert!(saved.events[1].renamed);
    owner.apply(edit(&owner, "agent", "discard-me")).unwrap();
    owner.close().unwrap();
    assert!(!owner.discard_revision(2).unwrap());
    owner.discard().unwrap();
    assert_eq!(owner.activity().unwrap().events, saved.events);
    drop(owner);
    let owner = library.open(&place).unwrap();
    owner.apply(edit(&owner, "human", "replacement")).unwrap();
    let log = owner.activity().unwrap();
    assert_eq!(log.events.len(), 3);
    assert_eq!(log.events[2].revision, 3);
    assert_eq!(log.events[2].author, "You");
    let mut external = ink_owner::read_saved(&path).unwrap();
    external.name = "External".into();
    external.revision = 0;
    fs::write(&path, serde_json::to_vec(&external).unwrap()).unwrap();
    owner.reload().unwrap();
    let after = owner.activity().unwrap();
    assert_eq!(after.events, saved.events);
    assert_ne!(after.lineage, saved.lineage);
    let summary = library.saved_activity(&place).unwrap();
    assert_eq!(summary.events, after.events);
    assert_eq!(summary.lineage, after.lineage);
    let recoveries = library.recoveries().unwrap();
    assert_eq!(recoveries.len(), 1);
    let recovered = library.restore(&recoveries[0].id).unwrap();
    assert!(recovered.separate);
    assert_eq!(recovered.owner.activity().unwrap().events, log.events);
    drop(owner);
    let owner = library.open(&place).unwrap();
    owner.apply(edit(&owner, "human", "reuse")).unwrap();
    let reused = owner.activity().unwrap();
    assert_eq!(reused.events[0].revision, reused.events[2].revision);
    assert_ne!(reused.events[0].lineage, reused.events[2].lineage);
}

#[test]
fn oversized_undo_does_not_hide_activity_and_clear_preserves_work() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = Library::at(root).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.apply(edit(&owner, "human", "first")).unwrap();
    let path = root.join("saved.ink");
    owner.save_as(&path).unwrap();
    let saved = owner.activity().unwrap();
    drop(owner);
    let history = files(&root.join("history"), "history").pop().unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(history)
        .unwrap()
        .set_len(256 * 1024 * 1024 + 1)
        .unwrap();
    let place = Place::file(&path).unwrap();
    let owner = library.open(&place).unwrap();
    assert!(owner.history().is_empty());
    assert_eq!(owner.activity().unwrap().events, saved.events);
    owner.apply(edit(&owner, "human", "second")).unwrap();
    let Reopen::Recovery(id) = owner.close_for_restart().unwrap() else {
        panic!()
    };
    let logs = root.join("activity");
    assert_eq!(files(&logs, "activity").len(), 2);
    owner.clear_activity().unwrap();
    assert!(files(&logs, "activity").is_empty());
    assert!(owner.activity().unwrap().events.is_empty());
    drop(owner);
    let restored = library.restore(&id).unwrap().owner;
    assert_eq!(restored.snapshot().document.pages[0].name, "second");
    assert!(restored.activity().unwrap().events.is_empty());
    restored.undo("human", "undo", None, true).unwrap();
    restored.save().unwrap();
    drop(restored);
    let owner = library.open(&place).unwrap();
    let log = owner.activity().unwrap();
    assert_eq!(log.events.len(), 1);
    assert_eq!(log.events[0].action, Action::Undo(vec![2]));
}

#[test]
fn opening_the_library_expires_closed_activity_and_deleting_a_draft_retires_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = Library::at(root).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner.apply(edit(&owner, "human", "old")).unwrap();
    owner.apply(edit(&owner, "human", "recent")).unwrap();
    let Reopen::Stored(Place::Draft(id)) = owner.close_for_restart().unwrap() else {
        panic!()
    };
    drop(owner);
    let path = files(&root.join("activity"), "activity").pop().unwrap();
    let file = fs::read_to_string(&path).unwrap();
    let (header, payload) = file.split_once('\n').unwrap();
    let mut header: serde_json::Value = serde_json::from_str(header).unwrap();
    let mut log: ink_owner::activity::Log = serde_json::from_str(payload).unwrap();
    let day = 86400 * 1000;
    std::sync::Arc::get_mut(&mut log.events[0]).unwrap().time_ms -= 91 * day;
    std::sync::Arc::get_mut(&mut log.events[1]).unwrap().time_ms -= 89 * day;
    header["oldest_ms"] = log.events[0].time_ms.into();
    let payload = serde_json::to_string(&log).unwrap();
    // Keep the on-disk v1 checksum valid while moving the edit times back.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for chunk in payload.as_bytes().chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        hash = (hash ^ u64::from_le_bytes(word))
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .rotate_left(29);
    }
    header["checksum"] = serde_json::json!([payload.len(), hash]);
    let aged = format!("{header}\n{payload}");
    fs::write(&path, &aged).unwrap();
    let summary = library.saved_activity(&Place::Draft(id.clone())).unwrap();
    assert_eq!(summary.events.len(), 1);
    assert_eq!(summary.events[0], log.events[1]);
    assert_eq!(fs::read_to_string(&path).unwrap(), aged);
    let library = Library::at(root).unwrap();
    let file = fs::read_to_string(&path).unwrap();
    let kept: ink_owner::activity::Log =
        serde_json::from_str(file.split_once('\n').unwrap().1).unwrap();
    assert_eq!(kept.events.len(), 1);
    assert_eq!(kept.events[0], log.events[1]);
    let owner = library.open(&Place::Draft(id.clone())).unwrap();
    assert_eq!(owner.activity().unwrap().events, kept.events);
    drop(owner);
    library.delete_draft(&id).unwrap();
    assert!(!path.exists());
}
