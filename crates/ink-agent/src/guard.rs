//! Edits that are valid for the user but not for an agent.

use ink_model::{Command, Comment, Document};
use serde_json::Value;

use crate::wire::Fault;

const STARTER: &str = "starter:";

/// Comments name their author, so they only change through the comment tool, which fills that in.
/// Deleting a page would take along what others still have to say on it.
/// A library's source is a file Ink reads on refresh, so only the user can choose one.
pub fn check(document: &Document, session: &str, commands: &[Command]) -> Result<(), Fault> {
    for command in commands {
        if let Command::DeletePage { id } = command {
            let open = |comment: &&Comment| {
                !comment.resolved && comment.session != session && comment.page(document) == id
            };
            let count = document.comments.iter().filter(open).count();
            if count > 0 {
                return Err(Fault::new(
                    "not_yours",
                    format!(
                        "others left open comments on page '{id}' ({count}); answer and resolve them first, or ask the user to delete the page"
                    ),
                ));
            }
        }
        let Command::SetDocument { patch } = command else {
            continue;
        };
        if patch.contains_key("comments") {
            return Err(Fault::new(
                "not_allowed",
                "use the comment tool to change comments",
            ));
        }
        let links = patch
            .get("design")
            .and_then(|design| design.get("libraries"))
            .and_then(Value::as_object);
        for (id, link) in links.into_iter().flatten() {
            let known = document.design.libraries.get(id);
            let Some(source) = link.get("source").and_then(Value::as_str) else {
                if link.is_null() {
                    continue;
                }
                return Err(refused(id));
            };
            if !source.starts_with(STARTER) && known.is_none_or(|known| known.source != source) {
                return Err(refused(id));
            }
        }
    }
    Ok(())
}

fn refused(id: &str) -> Fault {
    Fault::new(
        "not_allowed",
        format!("only the user can link library '{id}' to a file; ask them to add it in Ink"),
    )
}

/// Library sources can say where files are, and agents only see names.
pub fn design(document: &Document) -> Value {
    let mut design = serde_json::to_value(&document.design).unwrap_or_default();
    if let Some(links) = design.get_mut("libraries").and_then(Value::as_object_mut) {
        for link in links.values_mut() {
            let shown = link["source"].as_str().map(|source| {
                if source.starts_with(STARTER) {
                    source.to_owned()
                } else {
                    let name = source.rsplit(['/', '\\']).next().unwrap_or_default();
                    format!("file:{name}")
                }
            });
            link["source"] = shown.into();
        }
    }
    design
}
