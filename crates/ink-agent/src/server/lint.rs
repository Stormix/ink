use ink_model::Kind;
use ink_review::lint;
use ink_scene::film::Cancel;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Member, chat, read};
use crate::wire::Fault;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Request {
    roots: Vec<String>,
    starts: Vec<String>,
    proposal: Option<String>,
    proposal_version: Option<String>,
}

pub(super) fn run(member: &Member, request: Request, cancel: &Cancel) -> Result<Value, Fault> {
    let Request {
        roots,
        starts,
        proposal,
        proposal_version,
    } = request;
    let pending = match &member.chat {
        Some(chat) => chat.lint_proposal(proposal.as_deref())?,
        None => None,
    };
    if let Some(edit) = pending {
        if !roots.is_empty() || !starts.is_empty() {
            return Err(Fault::invalid(
                "A proposal checks the whole document. Omit roots and starts.",
            ));
        }
        let version = edit.version.to_string();
        if proposal_version.is_some_and(|wanted| wanted != version) {
            return Err(chat::decided());
        }
        let result = json!({
            "document_id": member.owner().snapshot().document.id,
            "revision": edit.revision,
            "proposal": edit.id,
            "proposal_version": version,
            "findings": edit.lint.findings,
            "coverage": edit.lint.coverage,
        });
        if member.host.owner.revision() != edit.revision {
            return Err(Fault::new("conflict", chat::STALE));
        }
        if !edit.valid() {
            return Err(chat::decided());
        }
        return Ok(result);
    }
    if proposal.is_some() || proposal_version.is_some() {
        return Err(Fault::invalid(
            "Use a pending proposal ID in the chat that created it.",
        ));
    }
    let snapshot = member.owner().snapshot();
    let document = &snapshot.document;
    for id in &roots {
        read::node_page(&snapshot, id, None)?;
    }
    for id in &starts {
        if !document.roots.contains(id)
            || !document
                .nodes
                .get(id)
                .is_some_and(|node| node.kind == Kind::Frame)
        {
            return Err(Fault::invalid(format!(
                "Choose a top-level frame as a prototype start instead of '{id}'."
            )));
        }
    }
    let report = lint::check_with_cancel(document, &roots, &starts, cancel);
    if cancel.is_cancelled() {
        return Err(Fault::new("cancelled", "The design check stopped."));
    }
    let result = json!({
        "document_id": document.id,
        "revision": document.revision,
        "roots": roots,
        "starts": starts,
        "findings": report.findings,
        "coverage": report.coverage,
    });
    if member.owner().revision() != document.revision {
        return Err(Fault::new(
            "conflict",
            "The design changed during the check. Run lint again.",
        ));
    }
    Ok(result)
}
