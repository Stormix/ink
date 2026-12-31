use super::*;
use ink_engine::{Engine, HistoryStep};
use ink_model::{Asset, Kind, Node};
use serde_json::json;
use std::{sync::Arc, time::Instant};

fn create(id: &str, parent: Option<&str>, index: Option<usize>) -> Command {
    Command::Create {
        node: Node {
            id: id.into(),
            name: id.into(),
            kind: Kind::Frame,
            ..Node::default()
        },
        parent: parent.map(str::to_owned),
        index,
    }
}

fn batch(owner: &Owner, commands: Vec<Command>) -> Batch {
    Batch {
        commands,
        ..edit(owner, "agent", &format!("edit-{}", owner.revision()))
    }
}

fn update(id: &str, x: u8) -> Command {
    Command::Update {
        id: id.into(),
        patch: json!({"x": x}).as_object().unwrap().clone(),
    }
}

fn at(doc: &Document, revision: u64) -> Document {
    Document {
        revision,
        ..doc.clone()
    }
}

#[tear_pbt::test]
fn frame_restore_refuses_changed_component_dependencies() {
    let owner = Owner::new(Document::default()).unwrap();
    owner
        .apply(batch(
            &owner,
            vec![
                create("master", None, None),
                create("label", Some("master"), None),
                Command::MakeComponent {
                    id: "master".into(),
                },
                create("card", None, None),
                Command::Instantiate {
                    master: "master".into(),
                    id: "price".into(),
                    parent: Some("card".into()),
                    x: 0.,
                    y: 0.,
                },
            ],
        ))
        .unwrap();
    owner
        .apply(batch(&owner, vec![update("card", 20), update("label", 8)]))
        .unwrap();
    let versions = owner.frame_versions("card", None).unwrap();
    let preview = owner.preview_frame("card", &versions[0], None).unwrap();
    let current = owner.snapshot().document;
    for copy in [true, false] {
        let error = owner
            .apply_frame_preview(&preview, copy, "changed")
            .unwrap_err();
        assert!(error.to_string().contains("linked component"), "{error}");
        assert_eq!(current, owner.snapshot().document);
    }
}

#[tear_pbt::test]
fn selected_frame_versions_preserve_agent_work_and_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::at(dir.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner
        .apply(batch(
            &owner,
            vec![
                create("pricing", None, None),
                create("child", Some("pricing"), None),
                create("other", None, None),
            ],
        ))
        .unwrap();
    owner
        .freeze_checkpoint()
        .unwrap()
        .save("Before review", "")
        .unwrap();
    owner
        .apply(batch(&owner, vec![update("child", 25)]))
        .unwrap();
    owner
        .apply(batch(&owner, vec![update("other", 80)]))
        .unwrap();
    let versions = owner.frame_versions("pricing", Some(&library)).unwrap();
    assert_eq!(versions.len(), 2);
    assert!(versions.iter().all(|v| v.revision() == 1));
    let snapshot = owner.snapshot().document;
    let preview = owner
        .preview_frame("pricing", &versions[0], Some(&library))
        .unwrap();
    assert_eq!(preview.snapshot().document.nodes["child"].x, 0.);
    assert_eq!(snapshot, owner.snapshot().document);
    owner
        .apply(batch(&owner, vec![update("other", 90)]))
        .unwrap();
    assert!(owner.apply_frame_preview(&preview, false, "stale").is_err());
    let live = owner.snapshot().document;
    let preview = owner
        .preview_frame("pricing", &versions[0], Some(&library))
        .unwrap();
    let copy = owner.apply_frame_preview(&preview, true, "copy").unwrap();
    let with_copy = owner.snapshot().document;
    assert!(with_copy.nodes[&copy].x >= 100.);
    assert_eq!(with_copy.nodes[&with_copy.nodes[&copy].children[0]].x, 0.);
    assert_eq!(with_copy.nodes["child"].x, 25.);
    owner.undo("human", "undo-copy", None, true).unwrap();
    assert_eq!(owner.snapshot().document.nodes, live.nodes);
    let preview = owner
        .preview_frame("pricing", &versions[1], Some(&library))
        .unwrap();
    owner
        .apply_frame_preview(&preview, false, "restore-frame")
        .unwrap();
    assert_eq!(owner.snapshot().document.nodes["other"].x, 90.);
    assert_eq!(owner.snapshot().document.nodes["child"].x, 0.);
    owner.undo("human", "undo-frame", None, true).unwrap();
    assert_eq!(owner.snapshot().document.nodes, live.nodes);
    owner.redo("human", "redo-frame", None, true).unwrap();
    let path = dir.path().join("frames.ink");
    owner.save_as(&path).unwrap();
    drop(owner);
    let reopened = library.open(&Place::File(path)).unwrap();
    assert_eq!(reopened.snapshot().document.nodes["child"].x, 0.);
    assert_eq!(reopened.snapshot().document.nodes["other"].x, 90.);
    assert!(
        !reopened
            .frame_versions("pricing", Some(&library))
            .unwrap()
            .is_empty()
    );
}

#[tear_pbt::test]
fn every_mark_matches_the_actual_document(steps: [u8; 12]) {
    let owner = Owner::new(Document::default()).unwrap();
    let mut states = vec![];
    let save = |states: &mut Vec<Arc<Document>>| {
        let doc = owner.snapshot().document;
        assert_eq!(doc.revision as usize, states.len() + 1);
        states.push(doc);
    };
    owner
        .apply(batch(
            &owner,
            vec![create("a", None, None), create("b", None, None)],
        ))
        .unwrap();
    save(&mut states);
    owner
        .apply(batch(&owner, vec![update("a", steps[0].max(1))]))
        .unwrap();
    save(&mut states);
    owner.undo("human", "first-undo", None, true).unwrap();
    save(&mut states);
    owner.redo("human", "first-redo", None, true).unwrap();
    save(&mut states);
    for (i, n) in steps.into_iter().enumerate() {
        let before = owner.snapshot().document;
        let request = format!("step-{i}");
        let result = match n % 7 {
            0 => owner.undo("human", &request, None, true),
            1 => owner.redo("human", &request, None, true),
            _ if before.roots.is_empty() => {
                owner.apply(batch(&owner, vec![create(&request, None, None)]))
            }
            _ => {
                let id = &before.roots[n as usize % before.roots.len()];
                let command = match n % 7 {
                    2 => create(&request, None, Some(0)),
                    3 if before.roots.len() > 2 => Command::Delete { id: id.clone() },
                    4 => Command::Reorder {
                        id: id.clone(),
                        index: 0,
                    },
                    5 => Command::RenamePage {
                        id: DEFAULT_PAGE.into(),
                        name: request.clone(),
                    },
                    _ => update(id, n),
                };
                let mut edit = batch(&owner, vec![command]);
                edit.request_id = request;
                owner.apply(edit)
            }
        };
        if owner.revision() != before.revision {
            result.unwrap();
            save(&mut states);
        } else {
            prop_assert_eq!(&*owner.snapshot().document, &*before);
        }
    }
    let log = owner.activity().unwrap();
    prop_assert_eq!(log.events.len(), states.len());
    for (event, expected) in log.events.iter().zip(&states).take(states.len() - 1) {
        let preview = owner.preview_history(event).expect("retained revision");
        prop_assert_eq!(&preview.snapshot().document, expected);
        prop_assert_eq!(preview.head(), owner.revision());
    }
    prop_assert_eq!(owner.activity().unwrap().events, log.events);
    prop_assert_eq!(&owner.snapshot().document, states.last().unwrap());
}

#[test]
fn selective_undo_and_task_replays_keep_the_real_in_between_order() {
    let owner = Owner::new(Document::default()).unwrap();
    let task = owner.begin_task("agent", "task").unwrap();
    let mut states = vec![];
    for id in ["a", "b"] {
        owner
            .apply_in_task(
                DEFAULT_PAGE,
                batch(&owner, vec![create(id, None, None)]),
                Some(&task),
            )
            .unwrap();
        states.push(owner.snapshot().document);
    }
    owner
        .apply(batch(&owner, vec![create("c", None, Some(1))]))
        .unwrap();
    states.push(owner.snapshot().document);
    for (request, action) in [
        ("take-out", TaskAction::Undo),
        ("put-back", TaskAction::Redo),
    ] {
        owner
            .replay_task("human", request, &task, owner.revision(), action, true)
            .unwrap();
        states.push(owner.snapshot().document);
    }
    assert_eq!(states[2].roots, ["a", "c", "b"]);
    assert_eq!(states[3].roots, ["c"]);
    assert_eq!(states[4].roots, ["a", "b", "c"]);
    owner.undo("human", "one", Some(1), true).unwrap();
    for (event, doc) in owner.activity().unwrap().events.iter().zip(&states) {
        assert_eq!(
            &owner.preview_history(event).unwrap().snapshot().document,
            doc
        );
    }
}

#[test]
fn interleaved_page_roots_need_the_order_from_the_live_session() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner
        .apply(batch(
            &owner,
            vec![
                create("a", None, None),
                Command::CreatePage {
                    id: "page-2".into(),
                    name: "Second".into(),
                },
            ],
        ))
        .unwrap();
    for (page, id) in [("page-2", "b"), (DEFAULT_PAGE, "c")] {
        owner
            .apply_on(page, batch(&owner, vec![create(id, None, None)]))
            .unwrap();
    }
    let before = owner.snapshot().document;
    assert_eq!(before.roots, ["a", "b", "c"]);
    owner
        .apply_on(
            DEFAULT_PAGE,
            batch(&owner, vec![Command::Delete { id: "a".into() }]),
        )
        .unwrap();
    let mark = owner.activity().unwrap().events[2].clone();
    let preview = owner.preview_history(&mark).unwrap();
    assert_eq!(preview.snapshot().document, before);
    let current = owner.snapshot().document;
    let log = owner.activity().unwrap();
    let events = owner.subscribe();
    assert!(owner.restore_preview(&preview, "not-reversible").is_err());
    assert!(events.try_recv().is_err());
    assert!(Arc::ptr_eq(&owner.snapshot().document, &current));
    assert_eq!(owner.activity().unwrap().events, log.events);
    let path = temp.path().join("two-pages.ink");
    owner.save_as(&path).unwrap();
    drop(owner);
    let reopened = library.open(&Place::file(&path).unwrap()).unwrap();
    let mark = reopened.activity().unwrap().events[2].clone();
    assert!(reopened.preview_history(&mark).is_none());
}

#[test]
fn restore_appends_one_edit_and_one_undo_redo_recovers_both_mixed_designs() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    owner
        .apply(batch(
            &owner,
            vec![
                create("frame", None, None),
                create("child", Some("frame"), None),
            ],
        ))
        .unwrap();
    let before = owner.snapshot().document;
    let path = temp.path().join("live.ink");
    owner.save_as(&path).unwrap();
    let saved = fs::read(&path).unwrap();
    owner
        .apply(batch(
            &owner,
            vec![
                Command::Reparent {
                    id: "child".into(),
                    parent: None,
                    index: Some(0),
                },
                Command::Delete { id: "frame".into() },
                update("child", 100),
                Command::PutAsset {
                    id: "picture".into(),
                    asset: Asset {
                        mime: "image/png".into(),
                        data: Arc::from(&b"\x89PNG\r\n\x1a\n"[..]),
                    },
                },
                Command::CreatePage {
                    id: "second".into(),
                    name: "Second".into(),
                },
            ],
        ))
        .unwrap();
    let latest = owner.snapshot().document;
    let mark = owner.activity().unwrap().events[0].clone();
    let preview = owner.preview_history(&mark).unwrap();
    assert_eq!(preview.snapshot().document, before);
    let events = owner.subscribe();
    let change = owner.restore_preview(&preview, "restore").unwrap();
    assert_eq!(change.revision, 3);
    assert_eq!(events.try_recv().unwrap().revision, 3);
    assert!(events.try_recv().is_err());
    assert_eq!(*owner.snapshot().document, at(&before, 3));
    assert_eq!(
        owner
            .history()
            .iter()
            .map(|r| r.revision)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(owner.history().iter().all(|edit| !edit.undone));
    assert_eq!(owner.activity().unwrap().events[2].action, Action::Edit);
    owner.undo("human", "undo-restore", None, true).unwrap();
    assert_eq!(*owner.snapshot().document, at(&latest, 4));
    owner.redo("human", "redo-restore", None, true).unwrap();
    assert_eq!(*owner.snapshot().document, at(&before, 5));
    assert_eq!(fs::read(&path).unwrap(), saved);
    let log = owner.activity().unwrap();
    assert_eq!(
        owner
            .preview_history(&log.events[1])
            .unwrap()
            .snapshot()
            .document,
        latest
    );
    assert_eq!(
        owner.preview_history(&mark).unwrap().snapshot().document,
        before
    );
}

#[test]
fn incoming_edit_stays_live_and_the_frozen_version_opens_as_an_independent_draft() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = Owner::new(Document::default()).unwrap();
    owner.apply(edit(&owner, "human", "first")).unwrap();
    let original = owner.snapshot().document;
    owner.apply(edit(&owner, "human", "second")).unwrap();
    let mark = owner.activity().unwrap().events[0].clone();
    let reader = owner.clone();
    let event = mark.clone();
    let preview = std::thread::spawn(move || reader.preview_history(&event).unwrap())
        .join()
        .unwrap();
    let agent = owner.for_request(owner.issue_permit("agent", None, None, Instant::now));
    assert!(agent.preview_history(&mark).is_none());
    assert!(agent.restore_preview(&preview, "denied").is_err());
    agent.apply(edit(&agent, "agent", "incoming")).unwrap();
    let current = owner.snapshot();
    let log = owner.activity().unwrap();
    let status = owner.status();
    let events = owner.subscribe();
    assert_eq!(current.document.pages[0].name, "incoming");
    assert_eq!(preview.snapshot().document, original);
    assert!(preview.snapshot().presence.is_empty());
    assert!(preview.snapshot().changes.is_empty());
    assert!(preview.snapshot().history.is_empty());
    assert!(owner.restore_preview(&preview, "bring-back").is_err());
    assert!(library.draft_from_preview(&preview, " ").is_err());
    let draft = library.draft_from_preview(&preview, "Earlier").unwrap();
    let copy = draft.snapshot().document;
    assert_ne!(copy.id, original.id);
    assert_eq!(copy.revision, 0);
    assert_eq!(copy.name, "Earlier");
    assert_eq!(copy.pages, original.pages);
    assert!(draft.history().is_empty() && draft.activity().unwrap().events.is_empty());
    assert!(matches!(draft.status().place, Some(Place::Draft(_))));
    assert_ne!(draft.status().place, status.place);
    let place = draft.status().place.unwrap();
    drop(draft);
    let draft = library.open(&place).unwrap();
    assert_eq!(draft.snapshot().document, copy);
    draft.apply(edit(&draft, "human", "draft-only")).unwrap();
    assert!(events.try_recv().is_err());
    assert!(Arc::ptr_eq(&owner.snapshot().document, &current.document));
    assert_eq!(owner.status(), status);
    assert_eq!(owner.activity().unwrap().events, log.events);
    assert_eq!(owner.history().len(), current.history.len());
    let reviewed = owner.preview_history(&mark).unwrap();
    owner.restore_preview(&reviewed, "bring-back").unwrap();
    assert_eq!(*owner.snapshot().document, at(&original, 4));
    assert_eq!(draft.snapshot().document.pages[0].name, "draft-only");
}

#[test]
fn discarded_revisions_reopened_files_and_reloads_cannot_reuse_a_preview() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::at(temp.path()).unwrap();
    let owner = library.create(Document::default()).unwrap();
    let path = temp.path().join("lineage.ink");
    owner.apply(edit(&owner, "human", "saved")).unwrap();
    owner.save_as(&path).unwrap();
    owner.apply(edit(&owner, "human", "discarded")).unwrap();
    owner.apply(edit(&owner, "human", "last")).unwrap();
    let discarded = owner.activity().unwrap().events[1].clone();
    let preview = owner.preview_history(&discarded).unwrap();
    owner.discard().unwrap();
    assert!(owner.restore_preview(&preview, "discard").is_err());
    drop(owner);
    let place = Place::file(&path).unwrap();
    let owner = library.open(&place).unwrap();
    owner.apply(edit(&owner, "human", "replacement")).unwrap();
    owner.apply(edit(&owner, "human", "same head")).unwrap();
    let log = owner.activity().unwrap();
    assert_eq!(log.lineage, discarded.lineage);
    assert_eq!(log.events[1].revision, discarded.revision);
    assert_eq!(owner.revision(), preview.head());
    let live = owner.snapshot().document;
    assert!(owner.preview_history(&discarded).is_none());
    assert!(owner.restore_preview(&preview, "stale").is_err());
    assert!(Arc::ptr_eq(&owner.snapshot().document, &live));
    let fresh = owner.preview_history(&log.events[1]).unwrap();
    owner.save().unwrap();
    drop(owner);
    let owner = library.open(&place).unwrap();
    assert!(owner.restore_preview(&fresh, "other-owner").is_err());
    let reopened = owner.activity().unwrap();
    let fresh = owner.preview_history(&reopened.events[1]).unwrap();
    assert_eq!(fresh.snapshot().document.pages[0].name, "replacement");
    owner.reload().unwrap();
    assert_ne!(owner.activity().unwrap().lineage, reopened.lineage);
    let live = owner.snapshot().document;
    assert!(owner.restore_preview(&fresh, "reload").is_err());
    assert!(
        owner
            .preview_history(&owner.activity().unwrap().events[1])
            .is_none()
    );
    assert!(Arc::ptr_eq(&owner.snapshot().document, &live));
    owner.apply(edit(&owner, "human", "after reload")).unwrap();
    owner.apply(edit(&owner, "human", "new head")).unwrap();
    let now = owner.activity().unwrap();
    let preview = owner.preview_history(&now.events[3]).unwrap();
    owner.clear_activity().unwrap();
    let live = owner.snapshot().document;
    assert!(owner.restore_preview(&preview, "cleared").is_err());
    assert!(Arc::ptr_eq(&owner.snapshot().document, &live));
    assert!(owner.activity().unwrap().events.is_empty());
}

#[test]
fn gaps_ambiguous_events_and_missing_edits_are_unavailable() {
    use HistoryStep::*;
    let mut engine = Engine::new(Document::default()).unwrap();
    for n in 1..=3 {
        engine
            .apply(Batch {
                author: "human".into(),
                request_id: n.to_string(),
                label: String::new(),
                commands: vec![update_page(n)],
                base_revision: n - 1,
            })
            .unwrap();
    }
    assert!(
        engine
            .history_reader()
            .rebuild(&[(1, Edit), (3, Edit)])
            .is_none()
    );
    assert!(
        engine
            .history_reader()
            .rebuild(&[(2, Edit), (2, Edit), (3, Edit)])
            .is_none()
    );
    assert!(
        engine
            .history_reader()
            .rebuild(&[(2, Edit), (3, Undo(&[1]))])
            .is_none()
    );
    let mut saved = serde_json::to_value(engine.save_history().unwrap()).unwrap();
    let mut mismatched = engine.document().clone();
    mismatched.pages[0].name = "lost the latest edit".into();
    let mut wrong = Engine::new(mismatched).unwrap();
    assert!(wrong.restore_history(serde_json::from_value(saved.clone()).unwrap()));
    assert!(
        wrong
            .history_reader()
            .rebuild(&[(2, Edit), (3, Edit)])
            .is_none()
    );
    saved["edits"].as_array_mut().unwrap().remove(1);
    let mut opened = Engine::resume(engine.shared_document());
    assert!(opened.restore_history(serde_json::from_value(saved).unwrap()));
    assert!(
        opened
            .history_reader()
            .rebuild(&[(1, Edit), (2, Edit), (3, Edit)])
            .is_none()
    );
    assert_eq!(opened.document(), engine.document());
}

fn update_page(n: u64) -> Command {
    Command::RenamePage {
        id: DEFAULT_PAGE.into(),
        name: n.to_string(),
    }
}
