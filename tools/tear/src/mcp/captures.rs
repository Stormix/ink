use super::{Client, blank, transport};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_agent::{Access, Level};
use ink_model::{Document, Fill, Kind, Node};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

fn buttons() -> Document {
    let mut doc = blank();
    let mut add = |node: Node, root: bool| {
        if root {
            doc.roots.push(node.id.clone());
        }
        doc.nodes.insert(node.id.clone(), node);
    };
    let frame = |id: &str, width, height| Node {
        id: id.into(),
        name: id.into(),
        kind: Kind::Frame,
        width,
        height,
        ..Node::default()
    };
    add(
        Node {
            component: true,
            children: vec!["face".into()],
            ..frame("button", 32., 24.)
        },
        true,
    );
    add(
        Node {
            kind: Kind::Rectangle,
            fill: Some(Fill::Solid {
                color: "#1949DF".into(),
            }),
            ..frame("face", 32., 24.)
        },
        false,
    );
    let mut row = Node {
        component: true,
        children: vec!["left".into(), "middle".into(), "right".into()],
        ..frame("row", 128., 32.)
    };
    row.design.motion = serde_json::from_value(json!({"play":{"ms":1000,"tracks":[
        {"property":"x","keys":[{"at":0,"value":10},{"at":1,"value":30}]}
    ]}}))
    .unwrap();
    add(row, true);
    for (id, x) in [("left", 0.), ("middle", 48.), ("right", 96.)] {
        add(
            Node {
                kind: Kind::Instance,
                name: "Button".into(),
                master: Some("button".into()),
                x,
                ..frame(id, 32., 24.)
            },
            false,
        );
    }
    add(
        Node {
            kind: Kind::Instance,
            master: Some("row".into()),
            x: 10.,
            ..frame("copy", 128., 32.)
        },
        true,
    );
    add(frame("large", 4001., 4000.), true);
    doc
}

fn pictures(
    client: &mut Client,
    args: Value,
    count: usize,
) -> Result<(Value, Vec<Value>), Failure> {
    let body = client.rpc("tools/call", json!({"name":"capture","arguments":args}))?;
    let content = body["content"].as_array().ok_or_else(|| transport(&body))?;
    expect_eq!("capture-images", content.len(), count + 1);
    let text = content[0]["text"]
        .as_str()
        .ok_or_else(|| transport(&body))?;
    expect_eq!("no-inline-images", text.contains("iVBOR"), false);
    let mut pictures = Vec::new();
    for image in &content[1..] {
        expect_eq!("image-after-text", image["type"], "image");
        expect_eq!("capture-format", image["mimeType"], "image/png");
        pictures.push(image["data"].clone());
    }
    Ok((serde_json::from_str(text).map_err(transport)?, pictures))
}

pub(super) fn check(group: &str) -> Result<(), Failure> {
    let group = format!("{group}-shots");
    let owner = Owner::new(buttons()).map_err(transport)?;
    let access = Access::default();
    let server = ink_agent::serve_with(owner.clone(), &group, access.clone()).map_err(transport)?;
    let mut editor = Client::open(&group, "Editor", Some(server.pipe()), None)?;
    let mut reader = Client::code(&group, "Review", server.pipe(), None)?;
    access.set_usual_level(Level::Review);
    access.set_level(&editor.session, Level::Edit);
    let tools = reader.rpc("tools/list", json!({}))?;
    let tools = tools["tools"].as_array().unwrap();
    expect_eq!("code-tool-count", tools.len(), 5);
    let capture = tools.iter().find(|t| t["name"] == "capture").unwrap();
    expect_eq!("capture-read", capture["annotations"]["readOnlyHint"], true);
    expect_eq!(
        "numbered-discovered",
        capture["inputSchema"]["properties"]["numbered"]["type"],
        "boolean"
    );
    let mut last = Value::Null;
    let mut middle = Value::Null;
    for scale in [1, 2] {
        let mut args =
            json!({"document_id":"board","node_id":"copy","at_ms":[0,500],"scale":scale});
        let (plain, clean) = pictures(&mut editor, args.clone(), 2)?;
        expect_eq!(
            "default-no-legend",
            plain["captures"][0].get("legend").is_none(),
            true
        );
        args["numbered"] = json!(true);
        let (marked, pairs) = pictures(&mut reader, args, 4)?;
        let views = &marked["captures"];
        expect_eq!("shared-crop", views[0]["bounds"], views[1]["bounds"]);
        for moment in 0..2 {
            expect_eq!("clean-png-unchanged", pairs[moment * 2], clean[moment]);
            expect_eq!(
                "different-overlay",
                pairs[moment * 2] != pairs[moment * 2 + 1],
                true
            );
            let shot = &views[moment];
            let legend = shot["legend"].as_array().unwrap();
            expect_eq!("nested-count", legend.len(), 7);
            let bytes = STANDARD
                .decode(pairs[moment * 2 + 1].as_str().unwrap())
                .map_err(transport)?;
            let overlay = image::load_from_memory(&bytes)
                .map_err(transport)?
                .into_rgba8();
            for (i, mark) in legend.iter().enumerate() {
                let x = mark["label"]["x"].as_f64().unwrap() as u32;
                let y = mark["label"]["y"].as_f64().unwrap() as u32;
                let digit = (2..12)
                    .any(|dy| (7..13).any(|dx| overlay.get_pixel(x + dx, y + dy).0 == [255; 4]));
                expect_eq!("visible-digit", digit, true);
                expect_eq!(
                    "badge-background",
                    overlay.get_pixel(x + 1, y + 1).0,
                    [28, 54, 158, 255]
                );
                expect_eq!("one-number-per-layer", mark["number"], i + 1);
                expect_eq!("review-only", mark["read_only"], true);
            }
            middle = legend
                .iter()
                .find(|m| m["id"] == "copy/middle/face")
                .unwrap()
                .clone();
            expect_eq!("instance-address", middle["instance_id"], "copy");
            expect_eq!("override-path", middle["override_path"], "middle/face");
            let x = middle["bounds"]["x"].as_f64().unwrap() + 8.;
            let pick = json!({"query":{"kind":"pick","capture_id":shot["capture_id"],"x":x,"y":8}});
            let hits = reader.call("capture", pick.clone())?;
            expect_eq!("frontmost-face", hits["hits"][0]["id"], middle["id"]);
            expect_eq!("second-button", hits["hits"][1]["id"], "copy/middle");
            let measured = reader.call(
                "capture",
                json!({"query":{"kind":"measure",
                "capture_id":shot["capture_id"],"first":"copy/left","second":"copy/middle"}}),
            )?;
            expect_eq!(
                "gap-in-design-units",
                measured["measurement"]["gap_x"].as_f64(),
                Some(16.)
            );
            last = pick;
        }
    }
    let script = reader.rpc("tools/call", json!({
        "name":"execute","arguments":{"document_id":"board","dry_run":true,
        "source":r#"const shot = Call("capture", {node_id:"copy", numbered:true});
            return Call("capture", {query:{kind:"measure",capture_id:shot.capture_id,first:"copy/left",second:"copy/middle"}}).measurement.gap_x;"#}
    }))?;
    let result: Value =
        serde_json::from_str(script["content"][0]["text"].as_str().unwrap()).map_err(transport)?;
    expect_eq!("program-measures", result["result"].as_f64(), Some(16.));
    expect_eq!(
        "program-pair",
        script["content"].as_array().unwrap().len(),
        3
    );
    let mut outside = last.clone();
    outside["query"]["x"] = json!(8193);
    expect_eq!(
        "outside-crop",
        reader.call("capture", outside)?["error"]["code"],
        "invalid_params"
    );
    expect_eq!(
        "other-connection",
        editor.call("capture", last.clone())?["error"]["code"],
        "stale_capture"
    );
    for args in [
        json!({"node_id":"large","numbered":true}),
        json!({"node_id":"copy","at_ms":[0,1,2,3,4,5,6,7,8],"numbered":true}),
    ] {
        expect_eq!(
            "pair-budget",
            reader.call("capture", args)?["error"]["code"],
            "invalid_params"
        );
    }
    expect_eq!("review-left-design-alone", owner.revision(), 0);
    let edit = json!({"request_id":"one-face","base_revision":0,"commands":[{
        "op":"override","id":middle["instance_id"],"target":middle["override_path"],"patch":{"width":26}
    }]});
    expect_eq!(
        "override-only-middle",
        editor.call("apply", edit)?["change"]["revision"],
        1
    );
    let scene = owner.snapshot().scene;
    for (id, width) in [
        ("copy/left/face", 32.),
        ("copy/middle/face", 26.),
        ("copy/right/face", 32.),
    ] {
        expect_eq!(
            "addressed-instance-child",
            scene.get(id).unwrap().local.width,
            width
        );
    }
    expect_eq!(
        "edited-capture",
        reader.call("capture", last)?["error"]["code"],
        "stale_capture"
    );
    Ok(())
}
