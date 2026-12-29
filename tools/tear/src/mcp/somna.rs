use ink_agent::{Access, GrantDuration, Level};
use ink_model::{Command, Comment, Patch, Variation};
use ink_owner::{Owner, Starter};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use super::{Client, transport};
use crate::support::{batch, update};

pub(super) fn check(group: &str) -> Result<(), Failure> {
    let group = format!("{group}-somna");
    let mut document = Starter::Booking.copy().map_err(transport)?;
    document.id = "board".into();
    let owner = Owner::new(document).map_err(transport)?;
    let access = Access::default();
    access.set_usual_level(Level::Review);
    let server = ink_agent::serve_with(owner.clone(), &group, access.clone()).map_err(transport)?;
    let mut writer = Client::open(&group, "Vale", Some(server.pipe()), None)?;
    let mut reader = Client::open(&group, "Noa", Some(server.pipe()), None)?;
    let offset = ink_agent::variation_offsets(&owner.snapshot(), "booking", 1)
        .ok_or_else(|| transport("no room for booking variation"))?[0];
    let comment = Comment {
        id: "spacing".into(),
        page_id: owner.snapshot().document.nodes["booking"].page_id.clone(),
        node_id: Some("alternative".into()),
        author: "Designer".into(),
        session: "user".into(),
        text: "Adjust spacing".into(),
        request_to: Some(writer.session.clone()),
        variation: Some(Variation {
            set: "choices".into(),
            source: "booking".into(),
            direction: "Spacing".into(),
            order: 0,
            stopped: false,
        }),
        ..Default::default()
    };
    owner
        .apply(batch(
            "user",
            1,
            0,
            vec![
                Command::Duplicate {
                    id: "booking".into(),
                    new_id: "alternative".into(),
                    offset,
                },
                Command::SetDocument {
                    patch: Patch::from_iter([("comments".into(), json!([comment]))]),
                },
            ],
        ))
        .map_err(transport)?;
    expect_eq!(
        "assign-spacing",
        access.assign_variation(&writer.session, &owner, "spacing", GrantDuration::Minutes15),
        true
    );
    let claim = writer.call("set_presence", json!({"request":"spacing"}))?;
    let prefix = claim["request_id_prefix"]
        .as_str()
        .ok_or_else(|| transport(&claim))?;
    let args = json!({"node_ids":["booking","alternative"], "numbered":true});
    let review = reader.call("capture", args.clone())?;
    let edit = writer.call("capture", args)?;
    let legend = |view: &Value, index: usize| -> Result<Vec<Value>, Failure> {
        view["captures"][index]["legend"]
            .as_array()
            .cloned()
            .ok_or_else(|| transport(view))
    };
    for (view, index) in [(&review, 1), (&edit, 0)] {
        let marks = legend(view, index)?;
        expect_eq!(
            "read-only-marks",
            !marks.is_empty() && marks.iter().all(|m| m["read_only"] == true),
            true
        );
    }
    let reviewed = legend(&review, 1)?;
    let number = &reviewed
        .iter()
        .find(|m| m["name"] == "Couchette" && m["kind"] == "frame")
        .ok_or_else(|| transport("missing middle fare"))?["number"];
    let marks = legend(&edit, 1)?;
    let middle = marks
        .iter()
        .find(|m| &m["number"] == number)
        .ok_or_else(|| transport("unknown fare"))?;
    expect_eq!("editable-variation", middle["read_only"], false);
    let id = middle["id"].as_str().ok_or_else(|| transport(middle))?;
    let start = writer.call("begin_task", json!({"request_id":format!("{prefix}start")}))?;
    let task = start["task_id"].as_str().ok_or_else(|| transport(&start))?;
    for x in [117, 118, 119] {
        let receipt = writer.call(
            "apply",
            json!({"request_id":format!("{prefix}{x}"),"task_id":task,
            "base_revision":owner.revision(),"commands":[update(id,"x",x)]}),
        )?;
        expect_eq!(
            "variation-task-edit",
            receipt["change"]["revision"],
            owner.revision()
        );
        if x == 118 {
            owner
                .apply(batch(
                    "user",
                    2,
                    owner.revision(),
                    vec![update("night", "name", "Overnight")],
                ))
                .map_err(transport)?;
        }
    }
    for (action, x) in [("undo", 116.), ("redo", 119.)] {
        let preview = writer.call("task_preview", json!({"task_id":task}))?;
        expect_eq!("three-adjustments", preview["revisions"], json!([2, 3, 5]));
        let result = writer.call(action,json!({"request_id":format!("{prefix}{action}"),"task_id":task,"base_revision":preview["revision"]}))?;
        let after = owner.snapshot().document;
        expect_eq!("task-applied", result["change"]["revision"], after.revision);
        expect_eq!("spacing", after.nodes[id].x, x);
        expect_eq!("original-unchanged", after.nodes["couchette"].x, 116.);
        expect_eq!("designer-kept", after.nodes["night"].name, "Overnight");
    }
    Ok(())
}
