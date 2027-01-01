use ink_model::Kind;
use ink_review::lint;
use ink_scene::film::Cancel;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Member, read};
use crate::wire::Fault;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Request {
    roots: Vec<String>,
    starts: Vec<String>,
}

pub(super) fn run(member: &Member, request: Request, cancel: &Cancel) -> Result<Value, Fault> {
    let Request { roots, starts } = request;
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
