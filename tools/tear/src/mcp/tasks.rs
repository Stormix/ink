use super::*;
use crate::support::{batch, update};
use ink_engine::TaskAction;

impl Clients {
    pub(super) fn task_undo(&mut self) -> Result<(), Failure> {
        let owner = &self.owner;
        let [a, b] = &mut self.clients;
        let listed = a.rpc("tools/list", json!({}))?;
        for (name, read) in [("begin_task", false), ("task_preview", true)] {
            let tool = listed["tools"]
                .as_array()
                .and_then(|tools| tools.iter().find(|t| t["name"] == name))
                .ok_or_else(|| transport(name))?;
            expect_eq!("task-discovery", tool["annotations"]["readOnlyHint"], read);
        }
        let start = json!({"request_id":"task-start"});
        let begun = a.call("begin_task", start.clone())?;
        expect_eq!("same-task", a.call("begin_task", start)?, begun);
        let id = begun["task_id"].as_str().ok_or_else(|| transport(&begun))?;
        let initial = owner.snapshot().document;
        let base = initial.revision;
        let edit = |key: &str, x: i32| {
            json!({"request_id":key, "task_id":id, "base_revision":owner.revision(),
            "label":"Move source", "commands":[update("source", "x", x)]})
        };
        let first = edit("task-first", 17);
        expect_eq!(
            "foreign-task",
            b.call("apply", first.clone())?.get("error").is_some(),
            true
        );
        let one = a.call("apply", first.clone())?;
        expect_eq!("task-first", one["change"]["revision"], base + 1);
        owner
            .apply(batch(
                "user",
                310,
                owner.revision(),
                vec![update("source", "y", 47)],
            ))
            .map_err(transport)?;
        let second = json!({"request_id":"task-second", "task_id":id, "base_revision":owner.revision(),
            "label":"Rename child", "source":"Update('child', {name:'Task label'})"});
        let scripted = a.call("run_script", second)?;
        expect_eq!("task-script", scripted["change"]["revision"], base + 3);
        b.call("apply", json!({"request_id":"independent", "base_revision":owner.revision(), "commands":[update("neighbor","name","Other client")]}))?;
        a.call("apply", edit("task-third", 45))?;
        expect_eq!("task-batch-retry", a.call("apply", first)?, one);
        let preview = a.call("task_preview", json!({"task_id":id}))?;
        expect_eq!(
            "task-members",
            preview["revisions"],
            json!([base + 1, base + 3, base + 5])
        );
        expect_eq!(
            "task-layers",
            preview["affected"],
            json!(["child", "source"])
        );
        expect_eq!(
            "foreign-preview",
            b.call("task_preview", json!({"task_id":id}))?
                .get("error")
                .is_some(),
            true
        );
        let undo =
            json!({"task_id":id,"request_id":"undo-task","base_revision":preview["revision"]});
        let stale = json!({"task_id":id, "request_id":"stale-task", "base_revision":base + 3});
        expect_eq!(
            "stale-preview",
            a.call("undo", stale)?.get("error").is_some(),
            true
        );
        expect_eq!("stale-kept-all", owner.revision(), base + 5);
        expect_eq!(
            "foreign-task-undo",
            b.call("undo", undo.clone())?.get("error").is_some(),
            true
        );
        let result = a.call("undo", undo.clone())?;
        expect_eq!("task-undo-once", a.call("undo", undo)?, result);
        let removed = owner.snapshot();
        expect_eq!("one-undo-revision", removed.document.revision, base + 6);
        expect_eq!(
            "original-x",
            removed.document.nodes["source"].x,
            initial.nodes["source"].x
        );
        expect_eq!(
            "original-child",
            removed.document.nodes["child"].name,
            initial.nodes["child"].name
        );
        expect_eq!("designer-kept", removed.document.nodes["source"].y, 47.);
        expect_eq!(
            "other-kept",
            removed.document.nodes["neighbor"].name,
            "Other client"
        );
        a.call(
            "redo",
            json!({"task_id":id,"request_id":"redo-task","base_revision":owner.revision()}),
        )?;
        let redone = owner.snapshot().document;
        expect_eq!("one-redo-revision", redone.revision, base + 7);
        expect_eq!("redone-x", redone.nodes["source"].x, 45.);
        expect_eq!("redone-child", redone.nodes["child"].name, "Task label");
        expect_eq!("designer-still-kept", redone.nodes["source"].y, 47.);
        expect_eq!(
            "other-still-kept",
            redone.nodes["neighbor"].name,
            "Other client"
        );

        let later = owner
            .apply(batch(
                "user",
                311,
                owner.revision(),
                vec![update("child", "name", "Designer")],
            ))
            .map_err(transport)?;
        let before = owner.snapshot().document;
        let blocked = a.call(
            "undo",
            json!({"task_id":id, "request_id":"blocked-task","base_revision":later.revision}),
        )?;
        expect_eq!("task-dependency", blocked["error"]["code"], "conflict");
        expect_eq!("rollback-document", owner.snapshot().document, before);
        let changes = owner.task_changes(id).map_err(transport)?;
        let preview = owner
            .preview_changes(&changes, &["source".into()])
            .map_err(transport)?;
        let taken = owner
            .apply_changes("user", "task-subset", &preview)
            .map_err(transport)?;
        let subset = owner.snapshot().document;
        expect_eq!("task-subset-once", taken.revision, before.revision + 1);
        expect_eq!(
            "task-subset-x",
            subset.nodes["source"].x,
            initial.nodes["source"].x
        );
        expect_eq!("task-subset-y", subset.nodes["source"].y, 47.);
        expect_eq!(
            "task-subset-unselected",
            subset.nodes["child"].name,
            "Designer"
        );
        owner
            .undo("user", "undo-subset", Some(taken.revision), true)
            .map_err(transport)?;
        expect_eq!(
            "task-subset-roundtrip",
            owner.snapshot().document.nodes,
            before.nodes
        );
        expect_eq!(
            "rollback-history",
            owner
                .task_preview(id, &a.session)
                .map_err(transport)?
                .undone
                .is_empty(),
            true
        );
        owner
            .undo("user", "remove-dependency", Some(later.revision), true)
            .map_err(transport)?;
        self.access.set_level(&a.session, Level::Review);
        let denied = a.call(
            "undo",
            json!({"task_id":id, "request_id":"revoked-task","base_revision":owner.revision()}),
        )?;
        expect_eq!("revoked-task", denied["error"]["code"], "not_allowed");
        owner
            .replay_task(
                "user",
                "designer-undo",
                id,
                owner.revision(),
                TaskAction::Undo,
                true,
            )
            .map_err(transport)?;
        expect_eq!(
            "designer-after-revoke",
            owner.snapshot().document.nodes["source"].x,
            initial.nodes["source"].x
        );
        self.access.set_level(&a.session, Level::Edit);
        Ok(())
    }
}
