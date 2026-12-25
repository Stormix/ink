use std::collections::{BTreeMap, HashSet};

use ink_model::{DEFAULT_PAGE, Document};

use crate::document;

pub const PAGES: &str = "pages";

/// An ordered list that edits can insert into and rearrange.
///
/// Pages sort before layers. `set_members` relies on that when a layer moves from one to the other.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum List {
    /// The layers directly on a page.
    Page(String),
    /// The children of a layer.
    Layer(String),
    /// Pages, slides, comments or another ordered part of the document.
    Document(String),
}

/// The IDs in a list, or `None` when its page or layer does not exist.
pub fn members(doc: &Document, list: &List) -> Option<Vec<String>> {
    match list {
        List::Page(page) => doc
            .has_page(page)
            .then(|| on_page(doc, page).cloned().collect()),
        List::Layer(id) => doc.nodes.get(id).map(|node| node.children.clone()),
        List::Document(name) if name == PAGES => {
            Some(doc.pages.iter().map(|page| page.id.clone()).collect())
        }
        List::Document(name) => document::Parts::read(doc).lists.remove(name),
    }
}

fn on_page<'a>(doc: &'a Document, page: &'a str) -> impl Iterator<Item = &'a String> {
    doc.roots
        .iter()
        .filter(move |id| doc.nodes.get(*id).is_some_and(|node| node.page_id == page))
}

/// Every page's own layers, in order. Pages without any are left out.
pub fn by_page(doc: &Document) -> BTreeMap<&str, Vec<String>> {
    let mut pages: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for id in &doc.roots {
        if let Some(node) = doc.nodes.get(id) {
            pages.entry(&node.page_id).or_default().push(id.clone());
        }
    }
    pages
}

/// Adds a layer to a list, at the end without an index. Fails with the length when it is too short.
pub fn insert(
    doc: &mut Document,
    list: &List,
    index: Option<usize>,
    id: &str,
) -> Result<(), usize> {
    match list {
        List::Page(page) => {
            let at = match index {
                None => doc.roots.len(),
                Some(index) => {
                    let places: Vec<_> = doc
                        .roots
                        .iter()
                        .enumerate()
                        .filter(|(_, id)| {
                            let node = doc.nodes.get(*id);
                            node.is_some_and(|node| node.page_id == *page)
                        })
                        .map(|(at, _)| at)
                        .collect();
                    match places.get(index) {
                        Some(at) => *at,
                        None if index == places.len() => doc.roots.len(),
                        None => return Err(places.len()),
                    }
                }
            };
            doc.roots.insert(at, id.into());
        }
        List::Layer(parent) => {
            let siblings = &mut doc.nodes.get_mut(parent).ok_or(0usize)?.children;
            let at = index.unwrap_or(siblings.len());
            if at > siblings.len() {
                return Err(siblings.len());
            }
            siblings.insert(at, id.into());
        }
        List::Document(_) => return Err(0),
    }
    if let Some(node) = doc.nodes.get_mut(id) {
        // Only roots name their page.
        node.page_id = match list {
            List::Page(page) => page.clone(),
            _ => DEFAULT_PAGE.into(),
        };
    }
    Ok(())
}

pub fn remove(doc: &mut Document, list: &List, id: &str) {
    match list {
        List::Page(_) => doc.roots.retain(|other| other != id),
        List::Layer(parent) => {
            if let Some(node) = doc.nodes.get_mut(parent) {
                node.children.retain(|other| other != id);
            }
        }
        List::Document(_) => {}
    }
}

/// Replaces the layers of a page or the children of a layer, and moves each to the right page.
pub fn set_members(doc: &mut Document, list: &List, ids: Vec<String>) {
    let page = match list {
        List::Page(page) => {
            let listed: HashSet<&str> = ids.iter().map(String::as_str).collect();
            let mut at = None;
            let mut roots = Vec::with_capacity(doc.roots.len() + 1);
            for id in std::mem::take(&mut doc.roots) {
                let node = doc.nodes.get(&id);
                if listed.contains(id.as_str()) || node.is_none_or(|node| node.page_id == *page) {
                    at.get_or_insert(roots.len());
                } else {
                    roots.push(id);
                }
            }
            let at = at.unwrap_or(roots.len());
            roots.splice(at..at, ids.iter().cloned());
            doc.roots = roots;
            page
        }
        // Only roots name their page.
        List::Layer(_) => DEFAULT_PAGE,
        List::Document(_) => return,
    };
    for id in &ids {
        if let Some(node) = doc.nodes.get_mut(id)
            && node.page_id != page
        {
            node.page_id = page.into();
        }
    }
    if let List::Layer(id) = list
        && let Some(node) = doc.nodes.get_mut(id)
    {
        node.children = ids;
    }
}
