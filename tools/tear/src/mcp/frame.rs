use super::{Client, blank, transport};
use ink_agent::{Access, ChatAccess, Level};
use ink_model::{Batch, Command, Presence};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

fn designer(owner: &Owner, id: &str, text: &str) -> Result<(), Failure> {
    let revision = owner.revision();
    owner
        .apply(Batch {
            author: "designer".into(),
            request_id: format!("designer-{revision}"),
            base_revision: revision,
            label: "Edit copy".into(),
            commands: vec![Command::Update {
                id: id.into(),
                patch: serde_json::from_value(json!({"text": text})).unwrap(),
            }],
        })
        .map_err(transport)?;
    Ok(())
}

pub(super) fn check(group: &str) -> Result<(), Failure> {
    let mut doc = blank();
    doc.roots = vec!["card".into(), "badge".into()];
    doc.nodes = serde_json::from_value(json!({
        "card":{"id":"card","kind":"frame","width":260,"height":200,
            "layout":{"direction":"column","gap":8,"align":"center"},
            "children":["title","subtitle","copy"]},
        "title":{"id":"title","kind":"text","text":"First","font_weight":600,"height":32,
            "fill":{"type":"solid","color":"#202020"}},
        "subtitle":{"id":"subtitle","kind":"text","text":"Second","height":32},
        "copy":{"id":"copy","kind":"instance","master":"badge","overrides":{"mark":{"opacity":0.3}}},
        "badge":{"id":"badge","kind":"frame","component":true,"children":["mark"]},
        "mark":{"id":"mark","kind":"rectangle","name":"Badge icon"}
    })).map_err(transport)?;
    doc.design.variables = serde_json::from_value(json!({
        "roomy":{"kind":"number","values":[{"value":12}]}
    }))
    .map_err(transport)?;
    let original = doc.nodes["copy"].clone();
    let owner = Owner::new(doc).map_err(transport)?;
    owner.present(Presence {
        session: "designer".into(),
        selection: vec!["card".into()],
        human: true,
        ..Presence::default()
    });
    let group = format!("{group}-frame");
    let access = Access::default();
    access.set_usual_level(Level::Review);
    let server = ink_agent::serve_with(owner.clone(), &group, access.clone()).map_err(transport)?;
    let mut agent = Client::open(&group, "Typesetter", Some(server.pipe()), None)?;
    let frame = agent.call("read_frame", json!({}))?;
    expect_eq!("selected-frame", frame["node_id"], "card");
    expect_eq!(
        "collapsed-neighbour",
        frame["context"]["next"]["id"],
        "badge"
    );
    let source = frame["source"].as_str().ok_or_else(|| transport(&frame))?;
    expect_eq!("collapsed-instance", source.lines().count(), 4);
    expect_eq!("no-overrides-in-source", source.contains("mark"), false);
    let preview = |after: &str| {
        json!({
            "node_id":"card","base_revision":frame["base_revision"],"before":source,"after":after
        })
    };
    let unchanged = agent.call("preview_frame", preview(source))?;
    expect_eq!("no-op", unchanged["commands"], json!([]));
    let plan = server.chat(ChatAccess::Plan, "Planner");
    let mut code = Client::code(&group, "Plan", server.pipe(), Some(&plan))?;
    let dry_run = code.call(
        "execute",
        json!({
            "dry_run":true,
            "source":r#"
          const {node_id, page_id, base_revision, source} = Call("read_frame", {node_id:"card"});
          return Call("preview_frame", {
            node_id, page_id, base_revision, before:source, after:source.replace("First", "Planned")
          });
        "#
        }),
    )?;
    expect_eq!(
        "preview-from-code",
        dry_run["result"]["commands"][0]["patch"]["text"],
        "Planned"
    );
    let mut title: Value =
        serde_json::from_str(source.lines().nth(1).unwrap()).map_err(transport)?;
    let mut renamed = title.clone();
    renamed["name"] = json!("Renamed");
    let invalid = agent.call("preview_frame", preview(&renamed.to_string()))?;
    expect_eq!("read-only-name", invalid["error"]["code"], "invalid_params");
    title["text"] = json!("New\nFirst");
    let edit = preview(&title.to_string());
    let mut outside = edit.clone();
    outside["node_id"] = json!("badge");
    let denied = agent.call("preview_frame", outside)?;
    expect_eq!("frame-boundary", denied["error"]["code"], "invalid_params");
    expect_eq!("previews-read-only", owner.revision(), 0);

    designer(&owner, "subtitle", "Designer copy")?;
    let mut args = edit.clone();
    args["document_id"] = json!("board");
    let shot = agent.rpc(
        "tools/call",
        json!({"name":"preview_frame","arguments":args}),
    )?;
    expect_eq!("frame-image", shot["content"][1]["mimeType"], "image/png");
    let result: Value = serde_json::from_str(
        shot["content"][0]["text"]
            .as_str()
            .ok_or_else(|| transport(&shot))?,
    )
    .map_err(transport)?;
    expect_eq!("original-revision", result["base_revision"], 0);
    expect_eq!(
        "minimal-text-patch",
        result["commands"],
        json!([{
            "op":"update","id":"title","patch":{"text":"New\nFirst"}
        }])
    );
    let apply = |request: &str| {
        json!({
            "request_id": request, "label":"Edit title", "page_id": result["page_id"],
            "base_revision":result["base_revision"],"commands":result["commands"]
        })
    };
    let refused = agent.call("apply", apply("review"))?;
    expect_eq!("review-only", refused["error"]["code"], "not_allowed");
    access.set_level(&agent.session, Level::Edit);
    let applied = agent.call("apply", apply("title"))?;
    expect_eq!("rebased-title", applied["change"]["revision"], 2);
    let current = owner.snapshot().document;
    expect_eq!("changed-title", current.nodes["title"].text, "New\nFirst");
    expect_eq!("hidden-weight", current.nodes["title"].font_weight, 600);
    expect_eq!(
        "untouched-sibling",
        current.nodes["subtitle"].text,
        "Designer copy"
    );
    expect_eq!("untouched-overrides", current.nodes["copy"], original);
    agent.call("undo", json!({"request_id":"undo-title","target":2}))?;
    let restored = owner.snapshot().document;
    expect_eq!("undo-title", restored.nodes["title"].text, "First");
    expect_eq!(
        "undo-keeps-sibling",
        restored.nodes["subtitle"].text,
        "Designer copy"
    );
    designer(&owner, "title", "Designer title")?;
    let stale = agent.call("preview_frame", edit)?;
    expect_eq!("collision-on-preview", stale["error"]["code"], "conflict");
    let late = agent.call("apply", apply("late-title"))?;
    expect_eq!("collision-after-preview", late["error"]["code"], "conflict");
    expect_eq!(
        "designer-keeps-title",
        owner.snapshot().document.nodes["title"].text,
        "Designer title"
    );

    let mut card: Value =
        serde_json::from_str(source.lines().next().unwrap()).map_err(transport)?;
    card["layout"]["padding"] = json!([4, 8, 4, 8]);
    card["bindings"] = json!({"layout.gap":"roomy"});
    let spacing = agent.call("preview_frame", preview(&card.to_string()))?;
    let applied = agent.call("apply", json!({
        "request_id":"space", "label":"Space the card", "base_revision":spacing["base_revision"],
        "commands":spacing["commands"]
    }))?;
    expect_eq!("one-spacing-batch", applied["change"]["revision"], 5);
    let snapshot = owner.snapshot();
    let card = &snapshot.scene.get("card").unwrap().node;
    expect_eq!("bound-gap", card.layout.gap, 12.);
    expect_eq!("padding", card.layout.padding, [4., 8., 4., 8.]);
    expect_eq!(
        "hidden-alignment",
        card.layout.align,
        ink_model::Align::Center
    );
    Ok(())
}
