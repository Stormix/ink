//! Edits that are valid for the user but not for an agent.

use ink_model::design::starters::SCHEME as STARTER;
use ink_model::{Command, Comment, Document};
use serde_json::{Value, json};

use crate::wire::Fault;

/// Comments name their author, so they only change through the comment tool, which fills that in.
/// Deleting a page would take along what others still have to say on it.
/// A library's source is a file Ink reads on refresh, so agents choose one only through
/// `update_library`, which checks that the user allowed it.
pub fn check(document: &Document, session: &str, commands: &[Command]) -> Result<(), Fault> {
    for command in commands {
        ink_model::check_command(document, command).map_err(Fault::invalid)?;
        if let Command::DeletePage { id } = command {
            if document
                .comments
                .iter()
                .any(|c| c.decision.is_some() && (c.page_id == *id || c.page(document) == id))
            {
                return Err(Fault::new(
                    "not_yours",
                    "Only the designer can remove a page with saved decisions.",
                ));
            }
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
        format!(
            "library '{id}' cannot be linked to a file this way; use update_library with a file the user allowed"
        ),
    )
}

/// Library sources can say where files are, and agents only see names. Recipes can hold whole
/// shaders, so they are listed without what they contain.
pub fn design(document: &Document) -> Value {
    let mut design = serde_json::to_value(&document.design).unwrap_or_default();
    if let Some(links) = design.get_mut("libraries").and_then(Value::as_object_mut) {
        for link in links.values_mut() {
            hide_source(link);
        }
    }
    if let Some(recipes) = design.get_mut("recipes").and_then(Value::as_object_mut) {
        for (id, shown) in recipes {
            if let Some(recipe) = document.design.recipes.get(id) {
                *shown = json!({
                    "name": recipe.name,
                    "description": recipe.description,
                    "parts": recipe.parts,
                    "animations": recipe.motion.keys().collect::<Vec<_>>(),
                });
            }
        }
    }
    design
}

/// The same for the current value of a link in a conflict.
pub fn hide_sources(fault: &mut Fault) {
    for clash in &mut fault.conflicts {
        if clash.conflict.field.starts_with("design.libraries") {
            hide_source(&mut clash.conflict.current);
        }
    }
}

fn hide_source(link: &mut Value) {
    let shown = link["source"].as_str().map(source);
    if let Some(shown) = shown {
        link["source"] = shown.into();
    }
}

pub fn source(source: &str) -> String {
    if source.starts_with(STARTER) {
        return source.to_owned();
    }
    let name = source.rsplit(['/', '\\']).next().unwrap_or_default();
    format!("file:{name}")
}
