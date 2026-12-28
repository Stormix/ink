//! Layers taken out of their document, to resolve or check them without expanding all of it.

use std::collections::BTreeMap;

use ink_model::{Document, Kind, Node};

use crate::document;
use crate::record::parents;

/// Each layer needs a copy of the design system, so beyond this a full check is the better deal.
const MAX_CHANGED: usize = 32;

/// The layers `ids` as the only ones in a document, without what is inside them.
///
/// `above` names the layers around them, nearest first, whose themes they inherit. `None` when a
/// layer is missing or takes its content from elsewhere.
pub fn alone(document: &Document, ids: &[String], above: &[&str]) -> Option<Document> {
    let page = document.pages.first()?;
    let mut nodes = BTreeMap::new();
    for id in ids {
        let node = document.nodes.get(id)?;
        if node.kind == Kind::Instance || !node.design.replacements.is_empty() {
            return None;
        }
        let node = Node {
            children: Vec::new(),
            page_id: page.id.clone(),
            ..node.clone()
        };
        nodes.insert(id.clone(), node);
    }
    let mut design = document.design.clone();
    design.theme = design.base_theme();
    for node in above.iter().rev().filter_map(|id| document.nodes.get(*id)) {
        design.theme.extend(node.design.theme.clone());
    }
    Some(Document {
        pages: vec![page.clone()],
        design,
        roots: ids.to_vec(),
        nodes,
        assets: document.assets.clone(),
        ..Document::default()
    })
}

/// Validates what a valid document became.
pub fn validate(before: &Document, after: &Document) -> Result<(), String> {
    if is_contained(before, after) {
        return Ok(());
    }
    after.validate()
}

/// Whether only the looks of a few layers changed, no other layer depends on them, and they are
/// valid. False also when that takes a full validation to tell, which then words the error.
fn is_contained(before: &Document, after: &Document) -> bool {
    if before.nodes.len() != after.nodes.len()
        || before.roots != after.roots
        || before.assets != after.assets
        || document::differ(before, after)
    {
        return false;
    }
    let mut changed = Vec::new();
    for ((id, old), (other, new)) in before.nodes.iter().zip(&after.nodes) {
        if id != other {
            return false;
        }
        if old == new {
            continue;
        }
        let same_place = old.id == new.id
            && old.kind == new.kind
            && old.children == new.children
            && old.page_id == new.page_id
            && old.component == new.component
            // Decides which layers can be inside, and whether it can be in a boolean group itself.
            && old.shape.boolean == new.shape.boolean
            && old.design.theme == new.design.theme;
        // The size of all content together has a limit.
        let grew = new.text.len() > old.text.len() || anchors(new) > anchors(old);
        if !same_place || grew || changed.len() == MAX_CHANGED {
            return false;
        }
        changed.push(id);
    }
    let parents = parents(after);
    changed.into_iter().all(|id| {
        let parent = |id: &&str| parents.get(id).copied().flatten();
        let chain: Vec<&str> = std::iter::successors(Some(id.as_str()), parent).collect();
        let is_component = |id: &&str| after.nodes.get(*id).is_none_or(|node| node.component);
        !chain.iter().any(is_component)
            && alone(after, std::slice::from_ref(id), &chain[1..])
                .is_some_and(|document| document.validate().is_ok())
    })
}

fn anchors(node: &Node) -> usize {
    let contours = node.path.contours.iter();
    contours.map(|contour| contour.anchors.len()).sum()
}
