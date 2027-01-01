use super::*;
use ink_engine::LayerKind;

#[path = "../../../../crates/ink-desktop/src/requests/changes/selection.rs"]
mod selection;
use selection::Selection;

#[path = "../../../../crates/ink-desktop/src/requests/changes/values.rs"]
mod values;

#[test]
fn layout_review_shows_only_the_alignment_that_changed() {
    let mut engine = Engine::new(document()).unwrap();
    let edit = batch(
        "align".into(),
        0,
        vec![update("inner", json!({"layout":{"justify":"center"}}))],
    );
    engine.apply(edit).unwrap();
    let set = engine.edit_changes(1).unwrap();
    let layer = set.layers().find(|row| row.id == "inner").unwrap();
    assert_eq!(values::summary(layer), "Alignment changed");
    assert_eq!(
        values::details(&layer.properties[0]),
        vec!["Justify content   Start → Center"]
    );
}

#[tear_pbt::test]
fn replacement_undo_requires_the_same_name_and_location(same_name: bool, same_parent: bool) {
    let mut engine = Engine::new(document()).unwrap();
    let edit = batch(
        "replace".into(),
        0,
        vec![
            Command::Delete { id: "inner".into() },
            Command::Create {
                node: Node {
                    id: "replacement".into(),
                    name: if same_name { "inner" } else { "other" }.into(),
                    kind: Kind::Rectangle,
                    ..Node::default()
                },
                parent: same_parent.then(|| "outer".into()),
                index: Some(0),
            },
        ],
    );
    engine.apply(edit).unwrap();
    let set = engine.edit_changes(1).unwrap();
    let mut choices = Selection::new(&set, None);
    prop_assert!(choices.toggle("replacement"));
    prop_assert_eq!(choices.checked("inner"), same_name && same_parent);
    prop_assert_eq!(choices.count(), 1);
    let preview = engine.preview_changes(&set, &choices.ids()).unwrap();
    prop_assert_eq!(
        preview.after().nodes.contains_key("inner"),
        same_name && same_parent
    );
    prop_assert!(!preview.after().nodes.contains_key("replacement"));
    prop_assert!(choices.toggle("replacement"));
    prop_assert!(choices.ids().is_empty());
}

#[tear_pbt::test]
fn a_conflict_blocks_the_required_group_but_not_its_neighbors(value: u8) {
    let mut engine = Engine::new(document()).unwrap();
    let create = |id: &str, parent: &str| Command::Create {
        node: Node {
            id: id.into(),
            name: id.into(),
            kind: Kind::Frame,
            ..Node::default()
        },
        parent: Some(parent.into()),
        index: None,
    };
    let edit = batch(
        "group".into(),
        0,
        vec![
            create("card", "outer"),
            create("art", "card"),
            update("words", json!({"name":"New title"})),
        ],
    );
    engine.apply(edit).unwrap();
    let set = engine.edit_changes(1).unwrap();
    let mut choices = Selection::new(&set, None);
    prop_assert!(choices.toggle("art"));
    prop_assert!(choices.toggle("card"));
    prop_assert!(choices.toggle("words"));
    let all_ids = choices.ids();
    let all = engine.preview_changes(&set, &all_ids).unwrap();
    prop_assert_eq!(all.selected(), all_ids.as_slice());
    apply(
        &mut engine,
        "later",
        update("art", json!({"x":u32::from(value) + 1})),
    );
    let fresh = engine.refresh_changes(&set).unwrap();
    let mut choices = Selection::new(&fresh, Some(&choices));
    for id in ["card", "art"] {
        prop_assert!(choices.blocked.contains(id));
        prop_assert!(!choices.checked(id));
        prop_assert!(!choices.toggle(id));
    }
    prop_assert!(choices.toggle("words"));
    prop_assert!(choices.selected.is_empty());
    prop_assert!(choices.toggle("words"));
    let ids = choices.ids();
    let preview = engine.preview_changes(&fresh, &ids).unwrap();
    prop_assert_eq!(preview.selected(), ids.as_slice());
    prop_assert_eq!(ids, vec!["words".to_owned()]);
    prop_assert_eq!(
        preview.after().nodes.get("card"),
        engine.document().nodes.get("card")
    );
    prop_assert_eq!(
        preview.after().nodes.get("art"),
        engine.document().nodes.get("art")
    );
}

#[tear_pbt::test]
fn checking_a_layer_only_previews_the_current_decision(value: u8) {
    let mut engine = Engine::new(document()).unwrap();
    let edit = batch(
        "review".into(),
        0,
        vec![
            update("inner", json!({"x": u32::from(value) + 1})),
            update("words", json!({"name": "Changed"})),
        ],
    );
    engine.apply(edit).unwrap();
    let set = engine.edit_changes(1).unwrap();
    let mut choices = Selection::new(&set, None);
    prop_assert!(!choices.checked("inner") && !choices.checked("words"));
    prop_assert!(choices.toggle("inner"));
    prop_assert!(choices.checked("inner"));
    prop_assert!(!choices.checked("words"));
    let preview = engine.preview_changes(&set, &choices.ids()).unwrap();
    prop_assert_eq!(preview.selected(), &["inner".to_string()]);
    prop_assert_eq!(preview.before(), &engine.shared_document());
    apply(&mut engine, "unrelated", update("inner", json!({"y": 17})));
    prop_assert!(
        engine
            .apply_changes("editor", "stale", &preview, false, None)
            .is_err()
    );
    let set = engine.refresh_changes(&set).unwrap();
    let mut choices = Selection::new(&set, Some(&choices));
    prop_assert_eq!(choices.ids(), vec!["inner".to_string()]);
    let next = engine.preview_changes(&set, &choices.ids()).unwrap();
    prop_assert_eq!(next.after().nodes["inner"].y, 17.);
    prop_assert!(choices.toggle("inner"));
    prop_assert!(choices.ids().is_empty());
    prop_assert!(engine.preview_changes(&set, &choices.ids()).is_err());
    prop_assert!(choices.toggle("inner"));
    apply(&mut engine, "overlap", update("inner", json!({"x": 400})));
    let set = engine.refresh_changes(&set).unwrap();
    let mut choices = Selection::new(&set, Some(&choices));
    prop_assert!(choices.ids().is_empty());
    prop_assert!(!choices.toggle("inner"));
    prop_assert!(choices.toggle("words"));
    let preview = engine.preview_changes(&set, &choices.ids()).unwrap();
    let before = engine.shared_document();
    let applied = engine
        .apply_changes("editor", "revert", &preview, false, None)
        .unwrap();
    prop_assert_eq!(engine.document().nodes["inner"].x, 400.);
    engine
        .undo("editor", "restore", Some(applied.revision), false)
        .unwrap();
    prop_assert_eq!(engine.document(), &at(&before, before.revision + 2));
}

#[tear_pbt::test]
fn reversing_a_live_subset_preserves_other_slots_and_checks_scope(value: u8) {
    let mut engine = Engine::new(document()).unwrap();
    let edit = batch(
        "live".into(),
        0,
        vec![
            move_to("words", Some("outer")),
            update("inner", json!({"x": u32::from(value) + 1})),
        ],
    );
    engine.apply(edit).unwrap();
    let changes = engine.edit_changes(1).unwrap();
    let whole = engine
        .preview_changes(&changes, &["words".into(), "inner".into()])
        .unwrap();
    prop_assert_eq!(whole.after().as_ref(), &at(&document(), 2));
    apply(&mut engine, "later", update("inner", json!({"y": 39})));
    prop_assert!(
        engine
            .apply_changes("person", "stale", &whole, true, None)
            .is_err()
    );
    let before = engine.shared_document();
    let preview = engine.preview_changes(&changes, &["words".into()]).unwrap();
    prop_assert!(
        engine
            .apply_changes("other", "foreign", &preview, false, None)
            .is_err()
    );
    prop_assert!(
        engine
            .apply_changes("editor", "frame", &preview, false, Some("outer"))
            .is_err()
    );
    prop_assert_eq!(engine.document(), before.as_ref());
    let change = engine
        .apply_changes("person", "subset", &preview, true, None)
        .unwrap();
    prop_assert_eq!(change.revision, 3);
    prop_assert_eq!(&engine.document().nodes["inner"], &before.nodes["inner"]);
    prop_assert_eq!(&engine.document().roots, &document().roots);
    prop_assert_eq!(
        &engine.document().nodes["outer"],
        &document().nodes["outer"]
    );
    prop_assert!(engine.history().all(|edit| !edit.undone));
    engine.undo("person", "restore", Some(3), false).unwrap();
    prop_assert_eq!(engine.document(), &at(&before, 4));
    engine.undo("editor", "undo-live", Some(1), false).unwrap();
    let redo = engine.edit_changes(1).unwrap();
    prop_assert!(!redo.reversing());
    let restored = engine
        .preview_changes(&redo, &["words".into(), "inner".into()])
        .unwrap();
    prop_assert_eq!(restored.after().as_ref(), &at(&before, 6));
}

#[tear_pbt::test]
fn task_rows_span_members_but_never_absorb_intervening_edits(value: u8, conflict: bool) {
    let mut engine = Engine::new(document()).unwrap();
    let task = engine.begin_task("editor", "issue", "task".into()).unwrap();
    let part = |engine: &mut Engine, request: &str, cmd| {
        let edit = batch(request.into(), engine.document().revision, vec![cmd]);
        engine.apply_task(DEFAULT_PAGE, edit, &task, None).unwrap();
    };
    part(&mut engine, "one", update("inner", json!({"x": 1})));
    let old = engine.task_changes(&task).unwrap();
    apply(&mut engine, "designer", update("inner", json!({"y": 88})));
    part(
        &mut engine,
        "two",
        update("words", json!({"name": "Title"})),
    );
    let x = u32::from(value) + 2;
    part(&mut engine, "three", update("inner", json!({"x": x})));
    prop_assert!(engine.preview_changes(&old, &["inner".into()]).is_err());
    let changes = engine.task_changes(&task).unwrap();
    let row = changes.layers().find(|r| r.id == "inner").unwrap();
    prop_assert_eq!(row.kind, LayerKind::Changed);
    prop_assert_eq!(row.properties.len(), 1);
    let property = &row.properties[0];
    prop_assert_eq!(property.field.as_str(), "x");
    prop_assert_eq!(property.before.as_ref().unwrap().as_f64(), Some(0.));
    prop_assert_eq!(
        property.after.as_ref().unwrap().as_f64(),
        Some(f64::from(x))
    );
    let all = ["inner".into(), "words".into()];
    let whole = engine.preview_changes(&changes, &all).unwrap();
    let mut reference = Engine::resume(engine.shared_document());
    prop_assert!(reference.restore_history(engine.save_history().unwrap()));
    reference
        .replay_task("editor", "all", &task, 4, TaskAction::Undo, false, None)
        .unwrap();
    prop_assert_eq!(whole.after().as_ref(), reference.document());
    if conflict {
        apply(
            &mut engine,
            "rename",
            update("words", json!({"name": "Mine"})),
        );
        let rows = engine.refresh_changes(&changes).unwrap();
        prop_assert!(
            rows.layers()
                .any(|r| r.id == "words" && !r.conflicts.is_empty())
        );
        prop_assert!(engine.preview_changes(&changes, &all).is_err());
    }
    let before = engine.shared_document();
    let subset = engine.preview_changes(&changes, &["inner".into()]).unwrap();
    let receipt = engine
        .apply_changes("editor", "partial", &subset, false, None)
        .unwrap();
    prop_assert_eq!(receipt.revision, before.revision + 1);
    prop_assert_eq!(engine.document().nodes["inner"].x, 0.);
    prop_assert_eq!(engine.document().nodes["inner"].y, 88.);
    prop_assert_eq!(&engine.document().nodes["words"], &before.nodes["words"]);
    prop_assert!(
        engine
            .task_preview(&task, "editor")
            .unwrap()
            .undone
            .is_empty()
    );
    engine
        .undo("editor", "restore", Some(receipt.revision), false)
        .unwrap();
    prop_assert_eq!(engine.document(), &at(&before, before.revision + 2));
}

#[tear_pbt::test]
fn child_selection_follows_the_frame_and_only_its_shared_values(value: u8) {
    let mut engine = Engine::new(document()).unwrap();
    let create = |id: &str, kind: Kind, parent: Option<&str>| Command::Create {
        node: Node {
            id: id.into(),
            name: id.into(),
            kind,
            ..Node::default()
        },
        parent: parent.map(str::to_owned),
        index: None,
    };
    let design = json!({"design":{"variables":{
        "base":{"kind":"color","values":[{"value":"#0047FF"}]},
        "brand":{"kind":"color","values":[{"value":{"alias":"base"}}]},
        "other":{"kind":"color","values":[{"value":"#C8102E"}]}
    }}});
    let edit = batch(
        "frames".into(),
        0,
        vec![
            Command::SetDocument {
                patch: design.as_object().unwrap().clone(),
            },
            create("card", Kind::Frame, None),
            create("art", Kind::Rectangle, Some("card")),
            update(
                "art",
                json!({"x":value,"design":{"bindings":{"fill":"brand"}}}),
            ),
            update("words", json!({"design":{"bindings":{"fill":"other"}}})),
        ],
    );
    engine.apply(edit).unwrap();
    let made = engine.shared_document();
    let changes = engine.edit_changes(1).unwrap();
    let row = changes.layers().find(|r| r.id == "art").unwrap();
    prop_assert_eq!(row.kind, LayerKind::Created);
    prop_assert!(
        row.shared
            .iter()
            .any(|name| name == "design.variables.base")
    );
    let mut choices = Selection::new(&changes, None);
    prop_assert!(choices.toggle("card"));
    prop_assert!(choices.checked("art"));
    prop_assert!(!choices.checked("words"));
    prop_assert_eq!(choices.ids(), vec!["art".to_owned(), "card".to_owned()]);
    let preview = engine.preview_changes(&changes, &["card".into()]).unwrap();
    prop_assert_eq!(preview.selected(), &["art".to_owned(), "card".to_owned()]);
    engine
        .apply_changes("editor", "revert", &preview, false, None)
        .unwrap();
    let left = engine.document();
    prop_assert!(!left.nodes.contains_key("card") && !left.nodes.contains_key("art"));
    prop_assert_eq!(&left.nodes["words"], &made.nodes["words"]);
    prop_assert!(left.design.variables.contains_key("other"));
    prop_assert_eq!(left.design.variables.len(), 1);
    prop_assert_eq!(left.validate(), Ok(()));
    engine.undo("editor", "restore", Some(2), false).unwrap();
    prop_assert_eq!(engine.document(), &at(&made, 3));
}
