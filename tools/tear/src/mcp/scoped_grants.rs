use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ink_agent::{Access, ChatAccess, GrantDuration, Level, Server};
use ink_model::{Command, DEFAULT_PAGE, Document, Patch};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use super::{Client, transport};
use crate::support::{batch, update};

// The bridge and the owner read the same clock from different threads.
static SECONDS: AtomicU64 = AtomicU64::new(0);

fn now() -> Instant {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    *START + Duration::from_secs(SECONDS.load(Ordering::SeqCst))
}

fn edit(owner: &Owner, request: &str, layer: &str) -> Value {
    json!({"request_id":request, "base_revision":owner.revision(), "label":"Rename",
        "commands":[update(layer, "name", "Edited")]})
}

fn script(request: &str, source: &str) -> Value {
    json!({"request_id":request, "label":"Update layers", "source":source})
}

pub(super) fn check(group: &str, design: &Document) -> Result<(), Failure> {
    let group = format!("{group}-scope");
    let access = Access::with_clock(now);
    let owner = Owner::new(design.clone()).map_err(transport)?;
    let server = ink_agent::serve_with(owner.clone(), &group, access.clone()).map_err(transport)?;
    let mut copy = design.clone();
    copy.id = "second".into();
    let other = Owner::new(copy).map_err(transport)?;
    let other_server =
        ink_agent::serve_with(other.clone(), &group, access.clone()).map_err(transport)?;

    let mut code = Client::connect(&group, "Code", None, None, true)?;
    let tools = code.rpc("tools/list", json!({}))?;
    let mut names: Vec<_> = tools["tools"]
        .as_array()
        .ok_or_else(|| transport(&tools))?
        .iter()
        .map(|tool| tool["name"].as_str().unwrap_or_default())
        .collect();
    names.sort_unstable();
    expect_eq!(
        "code-tools",
        names,
        ["capture", "execute", "get_state", "read_skill", "search"]
    );
    let info = code.call("get_state", json!({}))?;
    expect_eq!("code-default", info["you_can"], "edit");
    // get_state identifies the caller as "you" without exposing session ids.
    let presence = owner.snapshot().presence;
    expect_eq!("one-code-client", presence.len(), 1);
    code.session = presence[0].session.clone();
    let mut agent = Client::open(&group, "Writer", None, None)?;
    let session = agent.session.clone();
    let second = agent.tool("get_document", json!({"document_id":"second"}))?;
    expect_eq!("same-session-across-tabs", second["your_session"], session);
    expect_eq!("window-default", access.usual_level() == Level::Edit, true);

    pause(&group, &access, &owner, &other, &mut agent)?;
    standing(&access, &owner, &other, &mut agent)?;
    let outside = document(&access, &owner, &other, &mut agent, &mut code)?;
    variation(&access, &owner, &mut agent, &mut code, outside)?;
    proposal(&group, &server, &access, &owner)?;

    let folder = tempfile::tempdir().map_err(transport)?;
    let path = folder.path().join("second.ink");
    other.save_as(&path).map_err(transport)?;
    access.grant_document(&session, &other, GrantDuration::Disconnect);
    let grant = access
        .grant(&session, &other)
        .ok_or_else(|| transport("missing grant"))?;
    expect_eq!("no-deadline", grant.remaining, None::<Duration>);
    let queued = access.for_request(&session, &other);
    drop(other_server);
    expect_eq!("closed-tab", access.grant(&session, &other).is_none(), true);
    access.set_for(&session, &other, Some(Level::Edit));
    access.grant_document(&session, &other, GrantDuration::Disconnect);
    expect_eq!(
        "late-request-after-close",
        access.for_request(&session, &other).edit_permit().is_none(),
        true
    );
    let pending = batch(
        &session,
        90,
        other.revision(),
        vec![update("source", "x", 17)],
    );
    expect_eq!(
        "closed-queue",
        queued.apply_on(DEFAULT_PAGE, pending).is_err(),
        true
    );
    drop(queued);
    drop(other);
    let reopened = Owner::open(&path).map_err(transport)?;
    let _reopened =
        ink_agent::serve_with(reopened.clone(), &group, access.clone()).map_err(transport)?;
    let info = agent.tool("get_document", json!({"document_id":"second"}))?;
    expect_eq!("reopened-session", info["your_session"], session);
    expect_eq!("reopened-review", info["you_can"], "review");
    let mut write = edit(&reopened, "after-reopen", "source");
    write["document_id"] = json!("second");
    let denied = agent.tool("apply", write)?;
    expect_eq!("reopened-edit", denied["error"]["code"], "not_allowed");

    access.grant_document(&session, &owner, GrantDuration::Disconnect);
    let queued = access.for_request(&session, &owner);
    drop(agent);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.client_name(&session).is_some() && Instant::now() < deadline {
        code.call("get_state", json!({}))?;
    }
    expect_eq!("disconnected", server.client_name(&session).is_none(), true);
    access.set_usual_level(Level::Edit);
    expect_eq!(
        "disconnect-does-not-restore-default",
        access.for_request(&session, &owner).edit_permit().is_none(),
        true
    );
    expect_eq!(
        "disconnect-grant",
        access.grant(&session, &owner).is_none(),
        true
    );
    let pending = batch(
        &session,
        91,
        owner.revision(),
        vec![update("source", "x", 19)],
    );
    expect_eq!(
        "disconnected-queue",
        queued.apply_on(DEFAULT_PAGE, pending).is_err(),
        true
    );
    Ok(())
}

fn pause(
    group: &str,
    access: &Access,
    owner: &Owner,
    other: &Owner,
    agent: &mut Client,
) -> Result<(), Failure> {
    let session = agent.session.clone();
    let writer = access.for_request(&session, owner);
    let neighbour = access.for_request(&session, other);
    access.set_for("pause-reader", owner, Some(Level::Review));
    access.grant_document("pause-temporary", owner, GrantDuration::Hour);
    let temporary = access.for_request("pause-temporary", owner);
    expect_eq!("before-pause", writer.edit_permit().is_some(), true);
    expect_eq!(
        "before-pause-temporary",
        temporary.edit_permit().is_some(),
        true
    );
    access.set_paused(owner, true);
    expect_eq!("paused-document", access.paused(owner), true);
    expect_eq!("other-document-open", access.paused(other), false);
    expect_eq!("pause-stale-writer", writer.edit_permit().is_none(), true);
    expect_eq!("pause-stale-grant", temporary.edit_permit().is_none(), true);
    expect_eq!(
        "pause-keeps-neighbour",
        neighbour.edit_permit().is_some(),
        true
    );
    let blocked = agent.call("get_document", json!({}))?;
    expect_eq!("pause-read", blocked["error"]["code"], "not_allowed");
    let blocked = agent.call("apply", edit(owner, "blocked", "source"))?;
    expect_eq!("pause-write", blocked["error"]["code"], "not_allowed");
    let next = agent.tool("get_document", json!({"document_id":"second"}))?;
    expect_eq!("pause-isolated", next["your_session"], session);
    let newcomer = ink_agent::Connection::open(group, "Late joiner").map_err(transport)?;
    let documents = newcomer.documents().map_err(transport)?;
    expect_eq!("pause-discovery", documents.len(), 1);
    expect_eq!("pause-only-other", documents[0]["document_id"], "second");
    access.set_paused(owner, false);
    let resumed = agent.call("get_document", json!({}))?;
    expect_eq!("pause-keeps-session", resumed["your_session"], session);
    expect_eq!("pause-keeps-writer", resumed["you_can"], "edit");
    expect_eq!("pause-no-revival", writer.edit_permit().is_none(), true);
    expect_eq!(
        "pause-reissue",
        access.for_request(&session, owner).edit_permit().is_some(),
        true
    );
    for who in ["pause-reader", "pause-temporary"] {
        expect_eq!(
            "resume-no-upgrade",
            access.for_request(who, owner).edit_permit().is_none(),
            true
        );
    }
    Ok(())
}

fn standing(
    access: &Access,
    owner: &Owner,
    other: &Owner,
    agent: &mut Client,
) -> Result<(), Failure> {
    let session = agent.session.clone();
    access.set_usual_level(Level::Review);
    expect_eq!(
        "connected-edit",
        access.level_for(&session, owner) == Level::Edit,
        true
    );
    let review = access.for_request("new-reader", owner);
    access.set_usual_level(Level::Edit);
    expect_eq!(
        "connected-review",
        access.level_for("new-reader", other) == Level::Review,
        true
    );
    expect_eq!(
        "new-editor",
        access.level_for("new-editor", other) == Level::Edit,
        true
    );
    let duplicate = Owner::new((*owner.snapshot().document).clone()).map_err(transport)?;
    access.set_for("new-reader", owner, Some(Level::Edit));
    expect_eq!(
        "same-id-review",
        access.level_for("new-reader", &duplicate) == Level::Review,
        true
    );
    expect_eq!("stale-review", review.edit_permit().is_none(), true);
    expect_eq!(
        "next-request-edit",
        access
            .for_request("new-reader", owner)
            .edit_permit()
            .is_some(),
        true
    );

    let pending = access.for_request(&session, owner);
    let unaffected = access.for_request(&session, other);
    access.set_for(&session, owner, Some(Level::Review));
    let before = owner.snapshot().document;
    let mut write = edit(owner, "standing-review", "source");
    write["document_id"] = json!(before.id);
    let denied = agent.tool("apply", write)?;
    expect_eq!("next-edit-refused", denied["error"]["code"], "not_allowed");
    expect_eq!(
        "other-still-editable",
        unaffected.edit_permit().is_some(),
        true
    );
    expect_eq!(
        "switch-designs",
        access.level_for(&session, other) == Level::Edit,
        true
    );
    access.set_for(&session, owner, Some(Level::Edit));
    let late = batch(
        &session,
        79,
        before.revision,
        vec![update("source", "x", 17)],
    );
    expect_eq!(
        "standing-stale",
        pending.apply_on(DEFAULT_PAGE, late).is_err(),
        true
    );
    expect_eq!("standing-atomic", owner.snapshot().document, before);
    expect_eq!(
        "standing-fresh",
        access.for_request(&session, owner).edit_permit().is_some(),
        true
    );
    Ok(())
}

fn document(
    access: &Access,
    owner: &Owner,
    other: &Owner,
    agent: &mut Client,
    code: &mut Client,
) -> Result<u64, Failure> {
    let session = agent.session.clone();
    access.grant_document(&session, owner, GrantDuration::Hour);
    access.grant_document(&code.session, other, GrantDuration::Hours4);
    expect_eq!(
        "four-hours",
        access.grant(&code.session, other).and_then(|g| g.remaining),
        Some(Duration::from_secs(14400))
    );
    let grant = access
        .grant(&session, owner)
        .ok_or_else(|| transport("missing grant"))?;
    expect_eq!("document-active", grant.active, true);
    expect_eq!("whole-document", grant.variation, None::<String>);
    expect_eq!("one-hour", grant.remaining, Some(Duration::from_secs(3600)));
    let duplicate = Owner::new((*owner.snapshot().document).clone()).map_err(transport)?;
    expect_eq!(
        "same-id-new-owner",
        access.level_for(&session, &duplicate) == Level::Review,
        true
    );
    expect_eq!("other-tab", access.grant(&session, other).is_none(), true);
    let mut outside = edit(other, "wrong-tab", "source");
    outside["document_id"] = json!("second");
    let denied = agent.tool("apply", outside)?;
    expect_eq!(
        "no-rights-in-other-tab",
        denied["error"]["code"],
        "not_allowed"
    );
    let info = agent.call("get_document", json!({}))?;
    expect_eq!("return-to-granted-tab", info["you_can"], "edit");
    let copy = agent.call(
        "save_copy",
        json!({"request_id":"no-folder", "folder":"unshared", "file_name":"copy.ink"}),
    )?;
    expect_eq!(
        "document-does-not-share-folders",
        copy["error"]["code"],
        "not_allowed"
    );

    // Pin the same permission the server captures before waiting for the owner.
    let queued = access.for_request(&session, owner);
    let before = owner.snapshot().document;
    let events = owner.subscribe();
    // Pause at the same tool round trip that Code Mode handles inside its bridge.
    let mut waiting = script(
        "waiting",
        "Call('get_document', {}); Update('source', {x: 97});",
    );
    waiting["replies"] = json!([]);
    let pending = agent.call("run_script", waiting.clone())?;
    expect_eq!(
        "script-waiting",
        pending["error"]["code"],
        "tool_call_pending"
    );
    let call = &pending["error"]["details"]["call"];
    expect_eq!("waiting-read", call["tool"], "get_document");
    waiting["replies"] = json!([{"call":call,"outcome":{"Ok":info}}]);
    let request = batch(
        &session,
        80,
        before.revision,
        vec![update("source", "x", 34), update("neighbor", "name", "New")],
    );
    access.revoke(&session);
    access.grant_document(&session, owner, GrantDuration::Hour);
    let resumed = agent.call("run_script", waiting)?;
    expect_eq!("stale-script", resumed["error"]["code"], "not_allowed");
    expect_eq!(
        "stale-generation",
        queued.apply_on(DEFAULT_PAGE, request.clone()).is_err(),
        true
    );
    expect_eq!("no-partial-write", owner.snapshot().document, before);
    expect_eq!("no-stale-event", events.try_recv().is_err(), true);
    access
        .for_request(&session, owner)
        .apply_on(DEFAULT_PAGE, request)
        .map_err(transport)?;
    expect_eq!("fresh-generation", owner.revision(), before.revision + 1);
    expect_eq!(
        "one-fresh-event",
        events.try_recv().map_err(transport)?.revision,
        owner.revision()
    );

    let old = access.for_request(&session, owner);
    SECONDS.fetch_add(3599, Ordering::SeqCst);
    let request = edit(owner, "in-time", "child");
    let receipt = agent.call("apply", request.clone())?;
    expect_eq!(
        "last-second",
        receipt["change"]["revision"],
        before.revision + 2
    );
    let before = owner.snapshot().document;
    SECONDS.fetch_add(1, Ordering::SeqCst);
    let late = batch(
        &session,
        81,
        before.revision,
        vec![update("child", "x", 12)],
    );
    expect_eq!(
        "queued-at-deadline",
        old.apply_on(DEFAULT_PAGE, late).is_err(),
        true
    );
    expect_eq!(
        "expired-review",
        access.level_override(&session) == Some(Level::Review),
        true
    );
    expect_eq!("expired-retry", agent.call("apply", request)?, receipt);
    let denied = agent.call("apply", edit(owner, "late", "source"))?;
    expect_eq!("expired-edit", denied["error"]["code"], "not_allowed");
    let undo = agent.call(
        "undo",
        json!({"request_id":"expired-undo", "target":before.revision}),
    )?;
    expect_eq!("expired-undo", undo["error"]["code"], "not_allowed");
    expect_eq!(
        "expired-save",
        agent.call("save_document", json!({}))?["error"]["code"],
        "not_allowed"
    );
    expect_eq!("expired-atomic", owner.snapshot().document, before);
    let comment = agent.call(
        "comment",
        json!({"request_id":"review-note", "action":"add",
        "node_id":"source", "text":"Check this heading"}),
    )?;
    expect_eq!(
        "review-can-comment",
        comment["comment_id"].is_string(),
        true
    );
    let reviewed = owner.snapshot().document;

    let info = code.call("get_state", json!({}))?;
    expect_eq!("code-other-tab-review", info["you_can"], "review");
    let read = code.call(
        "execute",
        script("code-read", "return Call('get_document', {}).you_can;"),
    )?;
    expect_eq!("code-read-review", read["result"], "review");
    let source = "Update('source', {name:'Second agent'});";
    let denied = code.call("execute", script("code-denied", source))?;
    expect_eq!("code-edit-denied", denied["error"]["code"], "not_allowed");
    expect_eq!("code-atomic", owner.snapshot().document, reviewed);
    let mut allowed = script("code-allowed", source);
    allowed["document_id"] = json!("second");
    let revision = other.revision();
    let result = code.tool("execute", allowed)?;
    expect_eq!("code-allowed", result["change"]["revision"], revision + 1);
    expect_eq!(
        "other-client-keeps-editing",
        other.snapshot().document.nodes["source"].name,
        "Second agent"
    );
    Ok(before.revision)
}

fn target(owner: &Owner, session: &str) -> Result<(), Failure> {
    let mut comments = owner.snapshot().document.comments.clone();
    let pin = comments
        .iter_mut()
        .find(|c| c.id == "pin-0")
        .ok_or_else(|| transport("missing pin-0"))?;
    pin.request_to = Some(session.into());
    let pins = Command::SetDocument {
        patch: Patch::from_iter([("comments".into(), json!(comments))]),
    };
    let revision = owner.revision();
    owner
        .apply(batch("designer", revision as usize, revision, vec![pins]))
        .map_err(transport)?;
    Ok(())
}

fn claim(agent: &mut Client) -> Result<String, Failure> {
    let result = agent.call("set_presence", json!({"request":"pin-0"}))?;
    result["request_id_prefix"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| transport(result))
}

fn variation(
    access: &Access,
    owner: &Owner,
    agent: &mut Client,
    code: &mut Client,
    outside: u64,
) -> Result<(), Failure> {
    let session = agent.session.clone();
    target(owner, &session)?;
    let assign = || access.assign_variation(&session, owner, "pin-0", GrantDuration::Minutes15);
    expect_eq!("assign", assign(), true);
    let pending = access
        .grant(&session, owner)
        .ok_or_else(|| transport("missing assignment"))?;
    expect_eq!("pending-pin", pending.variation.as_deref(), Some("pin-0"));
    expect_eq!("pending-not-active", pending.active, false);
    let offered = agent.call("list_comments", json!({"available":true}))?;
    expect_eq!(
        "only-assigned-offered",
        offered["comments"].as_array().map(Vec::len),
        Some(1)
    );
    expect_eq!("offered-pin", offered["comments"][0]["id"], "pin-0");
    let visible = agent.call("list_comments", json!({"comment_id":"pin-1"}))?;
    expect_eq!(
        "unassigned-pin-visible",
        visible["comments"][0]["id"],
        "pin-1"
    );
    expect_eq!(
        "quarter-hour",
        pending.remaining,
        Some(Duration::from_secs(900))
    );
    let before = owner.snapshot().document;
    let denied = agent.call("apply", edit(owner, "pending", "copy-0"))?;
    expect_eq!("pending-no-edit", denied["error"]["code"], "not_allowed");
    let wrong = agent.call("set_presence", json!({"request":"pin-1"}))?;
    expect_eq!("wrong-pin", wrong["error"]["code"], "not_allowed");
    let prefix = claim(agent)?;
    expect_eq!(
        "active-pin",
        access.grant(&session, owner).is_some_and(|g| g.active),
        true
    );
    expect_eq!("claim-retry", claim(agent)?, prefix);
    let denied = agent.call("apply", edit(owner, "no-prefix", "copy-0"))?;
    expect_eq!("missing-prefix", denied["error"]["code"], "not_allowed");
    let child = &before.nodes["copy-0"].children[0];
    for (suffix, command) in [
        (
            "into",
            json!({"op":"reparent","id":"child","parent":"copy-0"}),
        ),
        ("out", json!({"op":"reparent","id":child,"parent":"source"})),
        (
            "shared",
            json!({"op":"set_document","patch":{"design":{"variables":{
                "color/ground":{"kind":"color","values":[{"value":"#0047FF"}]}
            }}}}),
        ),
    ] {
        let request = json!({"request_id":format!("{prefix}{suffix}"), "base_revision":before.revision,
            "commands":[update("copy-0", "name", "Edited"), command]});
        let result = agent.call("apply", request)?;
        expect_eq!(suffix, result["error"]["code"], "rejected");
    }
    let denied = agent.call(
        "run_script",
        script(
            &format!("{prefix}outside"),
            "Update('copy-0',{x:42}); Update('source',{x:74});",
        ),
    )?;
    expect_eq!("script-boundary", denied["error"]["code"], "rejected");
    expect_eq!("variation-atomic", owner.snapshot().document, before);
    let valid = script(
        &format!("{prefix}inside"),
        "Update('copy-0',{name:'Inside'});",
    );
    let receipt = agent.call("run_script", valid.clone())?;
    expect_eq!(
        "variation-script",
        receipt["change"]["revision"],
        before.revision + 1
    );
    expect_eq!(
        "variation-result",
        owner.snapshot().document.nodes["copy-0"].name,
        "Inside"
    );
    let inside = owner.revision();
    let denied = agent.call(
        "undo",
        json!({"request_id":format!("{prefix}outside-undo"),"target":outside}),
    )?;
    expect_eq!("outside-undo", denied["error"]["code"], "rejected");
    for (op, expected) in [("undo", inside + 1), ("redo", inside + 2)] {
        let result = agent.call(
            op,
            json!({"request_id":format!("{prefix}{op}"), "target":inside}),
        )?;
        expect_eq!(op, result["change"]["revision"], expected);
    }
    expect_eq!(
        "variation-save",
        agent.call("save_document", json!({}))?["error"]["code"],
        "not_allowed"
    );
    let folder = tempfile::tempdir().map_err(transport)?;
    let alias = access.allow_copies(folder.path()).map_err(transport)?;
    let copy = agent.call(
        "save_copy",
        json!({"request_id":format!("{prefix}copy"),
        "folder":alias, "file_name":"copy.ink"}),
    )?;
    expect_eq!("variation-no-copy", copy["error"]["code"], "not_allowed");
    expect_eq!(
        "no-file-written",
        folder.path().join("copy.ink").exists(),
        false
    );
    access.revoke_copies(folder.path());
    let before = owner.snapshot().document;
    SECONDS.fetch_add(900, Ordering::SeqCst);
    let denied = agent.call("apply", edit(owner, &format!("{prefix}late"), "copy-0"))?;
    expect_eq!("expired-claim", denied.get("error").is_some(), true);
    expect_eq!(
        "claim-expired-review",
        access.level_for(&session, owner) == Level::Review,
        true
    );
    expect_eq!(
        "expired-prefix",
        owner.variation_prefix(&session),
        None::<String>
    );
    expect_eq!("claim-again", assign(), true);
    let fresh = claim(agent)?;
    expect_eq!("new-prefix", fresh != prefix, true);
    let denied = agent.call("apply", edit(owner, &format!("{prefix}old"), "copy-0"))?;
    expect_eq!("obsolete-prefix", denied["error"]["code"], "not_allowed");
    expect_eq!("completed-retry", agent.call("run_script", valid)?, receipt);
    expect_eq!("no-replayed-edit", owner.snapshot().document, before);

    target(owner, &code.session)?;
    let denied = agent.call("apply", edit(owner, &format!("{fresh}old"), "copy-0"))?;
    expect_eq!("reassigned-pin", denied.get("error").is_some(), true);
    expect_eq!(
        "former-recipient",
        access.level_for(&session, owner) == Level::Review,
        true
    );
    expect_eq!("assignment-ended", access.has_grant(&session), false);
    expect_eq!("wrong-recipient", assign(), false);
    let assigned =
        access.assign_variation(&code.session, owner, "pin-0", GrantDuration::Disconnect);
    expect_eq!("new-recipient", assigned, true);
    let pickup = code.call(
        "execute",
        script("pickup", "After('set_presence', {request:'pin-0'});"),
    )?;
    let result = &pickup["after"][0]["result"];
    let key = result["request_id_prefix"]
        .as_str()
        .ok_or_else(|| transport(&pickup))?;
    let info = code.call("get_state", json!({}))?;
    expect_eq!("code-claim", info["request_id_prefix"], key);
    let reply = code.call(
        "execute",
        script(
            &format!("{key}reply"),
            "After('comment', {action:'reply',comment_id:'pin-0',text:'Done'});",
        ),
    )?;
    expect_eq!(
        "code-complete",
        reply["after"][0]["result"]["comment_id"],
        "pin-0"
    );
    expect_eq!(
        "completion-review",
        access.level_for(&code.session, owner) == Level::Review,
        true
    );
    expect_eq!(
        "completion-release",
        owner.variation_prefix(&code.session),
        None::<String>
    );
    expect_eq!("completion-ended", access.has_grant(&code.session), false);
    let denied = code.call(
        "execute",
        script("after-reply", "Update('copy-0', {x:23});"),
    )?;
    expect_eq!(
        "no-edit-after-completion",
        denied["error"]["code"],
        "not_allowed"
    );
    Ok(())
}

fn proposal(group: &str, server: &Server, access: &Access, owner: &Owner) -> Result<(), Failure> {
    let unused = server.chat(ChatAccess::Edit, "Unused");
    let id = unused.session().to_owned();
    access.grant_document(&id, owner, GrantDuration::Disconnect);
    let pending = access.for_request(&id, owner);
    drop(unused);
    expect_eq!("unused-grant-removed", access.has_grant(&id), false);
    expect_eq!(
        "unused-override-removed",
        access.level_override(&id).is_none(),
        true
    );
    expect_eq!(
        "unused-permit-revoked",
        pending.edit_permit().is_none(),
        true
    );

    access.set_usual_level(Level::Review);
    let chat = server.chat(ChatAccess::AskToEdit, "Reviewer");
    access.set_usual_level(Level::Edit);
    expect_eq!("before-first-join", chat.level() == Level::Review, true);
    let mut client = Client::open(group, "Chat", Some(server.pipe()), Some(&chat))?;
    expect_eq!("after-first-join", chat.level() == Level::Review, true);
    let denied = client.call("apply", edit(owner, "before-grant", "neighbor"))?;
    expect_eq!(
        "chat-default-denied",
        denied["error"]["code"],
        "not_allowed"
    );
    access.grant_document(chat.session(), owner, GrantDuration::Disconnect);
    let before = owner.snapshot().document;
    let result = client.call("apply", edit(owner, "queued-chat", "neighbor"))?;
    expect_eq!("still-needs-approval", result["committed"], false);
    let pending = chat
        .take_proposals()
        .pop()
        .ok_or_else(|| transport(result))?;
    expect_eq!("valid-proposal", pending.valid(), true);
    access.revoke(chat.session());
    access.grant_document(chat.session(), owner, GrantDuration::Disconnect);
    expect_eq!("stale-proposal", pending.apply().is_err(), true);
    expect_eq!("proposal-atomic", owner.snapshot().document, before);
    chat.revoke();
    expect_eq!("chat-revoked", chat.level() == Level::Review, true);
    expect_eq!(
        "chat-grant-cleared",
        access.has_grant(chat.session()),
        false
    );
    let expired = client.call("apply", edit(owner, "after-revoke", "neighbor"))?;
    expect_eq!("chat-closed", expired["error"]["code"], "not_allowed");
    expect_eq!("chat-closed-atomic", owner.snapshot().document, before);
    Ok(())
}
