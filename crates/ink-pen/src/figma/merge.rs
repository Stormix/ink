//! Brings what changed in Figma into a design that people also edit in Ink.
//!
//! Ink keeps each page as Figma sent it last. Only what differs between that and the newest version
//! is applied. Where both sides changed the same thing, or one deleted what the other changed, Ink
//! keeps what it has and a [`Clash`] says what taking the other version would do.

use super::{
    live::Sent,
    outgoing::{adopt, same_fills},
    tree::{self, Tree},
};
use ink_model::{Command, Document, Kind, Node, Patch, SECTIONS, Sizing};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, to_value};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

/// What bringing in a page does, and what it leaves for a person to decide.
#[derive(Default)]
pub struct Plan {
    pub commands: Vec<Command>,
    pub clashes: Vec<Clash>,
}

impl Plan {
    /// How many layers it changes, not counting what is inside new ones.
    pub fn count(&self) -> usize {
        let mut new = BTreeSet::new();
        let mut found = BTreeSet::new();
        for command in &self.commands {
            let id = match command {
                Command::Create { node, parent, .. } => {
                    let is_inside = parent.as_ref().is_some_and(|parent| new.contains(parent));
                    new.insert(&node.id);
                    if is_inside {
                        continue;
                    }
                    &node.id
                }
                Command::Update { id, .. }
                | Command::Delete { id }
                | Command::Reparent { id, .. }
                | Command::Reorder { id, .. }
                | Command::RenamePage { id, .. }
                | Command::MakeComponent { id }
                | Command::UnmakeComponent { id } => id,
                _ => continue,
            };
            found.insert(id);
        }
        found.len()
    }
}

/// Something that both sides changed since the last time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clash {
    /// The layer, or the page when only its name is in question.
    pub id: String,
    pub name: String,
    pub about: About,
    /// The edits that take over the version that Ink didn't keep.
    pub other: Vec<Command>,
}

impl Clash {
    /// Whether an answer to one of them is an answer to the other.
    pub fn is_about_same(&self, other: &Self) -> bool {
        let is_same = match (&self.about, &other.about) {
            (About::Property { part, .. }, About::Property { part: other, .. }) => part == other,
            (one, other) => std::mem::discriminant(one) == std::mem::discriminant(other),
        };
        self.id == other.id && is_same
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum About {
    /// Each side's values, by the path of the property.
    Property {
        part: String,
        before: Patch,
        ink: Patch,
        figma: Patch,
    },
    /// The frame that a layer is in.
    Parent,
    /// The order of the layers in a frame.
    Order,
    /// Figma made the layer into something of another kind.
    Kind,
    DeletedInFigma,
    DeletedInInk,
}

/// The page as Figma has it now, as far as Ink was told. Layers that never came are left out.
pub fn latest(before: Option<&Document>, sent: &Sent) -> Document {
    let mut after = sent.document.clone();
    let (Some(before), Some(order)) = (before, &sent.order) else {
        return after;
    };
    for root in &before.roots {
        if order.contains(root) && !sent.document.nodes.contains_key(root) {
            keep(before, root, &mut after);
        }
    }
    let is_there = |id: &&String| before.roots.contains(id) || sent.document.roots.contains(id);
    after.roots = order
        .iter()
        .filter(is_there)
        .filter(|id| after.nodes.contains_key(*id))
        .cloned()
        .collect();
    after
}

/// Takes over a layer that was not sent. What moved out of it into one that was is there already.
fn keep(before: &Document, id: &str, after: &mut Document) {
    let Some(node) = before.nodes.get(id) else {
        return;
    };
    let mut node = node.clone();
    node.children.retain(|id| !after.nodes.contains_key(id));
    for child in &node.children {
        keep(before, child, after);
    }
    after.nodes.insert(id.into(), node);
}

/// Whether a question from an earlier sync still waits for an answer.
pub fn is_open(clash: &Clash, before: &Document, after: &Document, here: &Document) -> bool {
    let id = clash.id.as_str();
    let (own, new) = (here.nodes.get(id), after.nodes.get(id));
    match &clash.about {
        About::Property { .. } => clash.other.iter().all(|command| match command {
            Command::Update { patch, .. } => {
                let Some(((own, new), last)) = own.zip(new).zip(before.nodes.get(id)) else {
                    return false;
                };
                let (own, new, last) = (value(own), value(new), value(last));
                let whole = json!(patch);
                let paths = paths(patch);
                paths.iter().all(|path| at(&last, path) == at(&new, path))
                    && paths.iter().any(|path| at(&own, path) != at(&whole, path))
            }
            Command::RenamePage { name, .. } => {
                let is_named = |document: &Document| {
                    let mut pages = document.pages.iter();
                    pages.any(|page| page.id == id && page.name == *name)
                };
                is_named(after) && !is_named(here)
            }
            _ => false,
        }),
        About::DeletedInFigma => own.is_some() && new.is_none(),
        About::DeletedInInk => own.is_some() && new.is_some(),
        About::Kind => own.zip(new).is_some_and(|(own, new)| own.kind != new.kind),
        About::Parent => {
            own.is_some() && new.is_some() && {
                let parent = |document: &Document| {
                    let mut nodes = document.nodes.values();
                    let parent = nodes.find(|node| node.children.iter().any(|child| child == id));
                    parent.map(|parent| parent.id.clone())
                };
                parent(here) != parent(after)
            }
        }
        About::Order => {
            let last = before.nodes.get(id);
            own.is_some() && last.zip(new).is_some_and(|(a, b)| a.children == b.children)
        }
    }
}

/// A layer and everything in it.
pub fn subtree<'a>(document: &'a Document, root: &'a str) -> Vec<&'a str> {
    let mut found = vec![];
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(node) = document.nodes.get(id) {
            found.push(id);
            stack.extend(node.children.iter().map(String::as_str));
        }
    }
    found
}

pub(super) type Parent = Option<String>;

fn roots<'a>(document: &'a Document, page: &str) -> impl Iterator<Item = &'a String> {
    let on_page = move |id: &&String| {
        let node = document.nodes.get(*id);
        node.is_some_and(|node| node.page_id == page)
    };
    document.roots.iter().filter(on_page)
}

/// Every layer on a page. Only the ones directly on it are sure to name it.
fn on_page<'a>(document: &'a Document, page: &str) -> impl Iterator<Item = &'a Node> {
    roots(document, page)
        .flat_map(|root| subtree(document, root))
        .map(|id| &document.nodes[id])
}

fn parents(document: &Document, page: &str) -> BTreeMap<String, Parent> {
    let mut found: BTreeMap<_, _> = roots(document, page).map(|id| (id.clone(), None)).collect();
    for node in on_page(document, page) {
        let children = node.children.iter();
        found.extend(children.map(|child| (child.clone(), Some(node.id.clone()))));
    }
    found
}

pub(super) fn members<'a>(document: &'a Document, parent: &Parent) -> &'a [String] {
    match parent {
        None => &document.roots,
        Some(id) => document.nodes.get(id).map_or(&[], |node| &node.children),
    }
}

/// Brings `here` from Figma's last version of a page to its newest one. Without a last version, the
/// page becomes what Figma has.
pub fn plan(before: Option<&Document>, after: &Document, here: &Document) -> Result<Plan, String> {
    let page = after.pages.first().ok_or("The Figma page is missing")?;
    let shown = here.pages.iter().find(|shown| shown.id == page.id);
    // Whoever deleted the page in Ink and sends it again wants it back.
    let before = before.filter(|_| shown.is_some());
    // Figma may have a layer from Ink although nobody heard that it took it. Its version is then
    // the last one, and whatever Ink has beyond that stays.
    let own = parents(here, &page.id);
    let mut known = before.map(Cow::Borrowed);
    if let Some(known) = &mut known {
        for id in after.nodes.keys().filter(|id| own.contains_key(*id)) {
            if !known.nodes.contains_key(id) {
                adopt(known.to_mut(), after, id);
            }
        }
    }
    let before = known.as_deref();
    let mut out = vec![];
    let mut clashes = vec![];
    match shown {
        None => out.push(Command::CreatePage {
            id: page.id.clone(),
            name: page.name.clone(),
        }),
        Some(shown) => {
            let last = before.map_or(&shown.name, |before| &before.pages[0].name);
            if *last != page.name && shown.name != page.name {
                let rename = Command::RenamePage {
                    id: page.id.clone(),
                    name: page.name.clone(),
                };
                if *last == shown.name {
                    out.push(rename);
                } else {
                    let name = |name: &str| Patch::from_iter([("name".to_owned(), json!(name))]);
                    clashes.push(Clash {
                        id: page.id.clone(),
                        name: shown.name.clone(),
                        about: About::Property {
                            part: "name".into(),
                            before: name(last),
                            ink: name(&shown.name),
                            figma: name(&page.name),
                        },
                        other: vec![rename],
                    });
                }
            }
        }
    }
    let new = |id: &&String| !here.assets.contains_key(*id);
    for id in after.assets.keys().filter(new) {
        out.push(Command::PutAsset {
            id: id.clone(),
            asset: after.assets[id].clone(),
        });
    }

    let mut merge = Merge {
        before,
        after,
        was: before.map(|before| parents(before, &page.id)),
        parents: own,
        lists: BTreeMap::new(),
        replaced: BTreeSet::new(),
        kept: BTreeSet::new(),
        out,
        clashes,
    };
    merge.list(here, &page.id);
    merge.replace(here);
    merge.arrange(here, &None);
    merge.update(here);
    merge.delete(here);
    let mut commands = merge.out;
    if !commands.is_empty() {
        commands.insert(0, Command::DocumentScope);
    }
    Ok(Plan {
        commands,
        clashes: merge.clashes,
    })
}

struct Merge<'a> {
    before: Option<&'a Document>,
    after: &'a Document,
    /// Where Figma had each layer last time.
    was: Option<BTreeMap<String, Parent>>,
    /// Where each layer is in Ink once the edits so far are made.
    parents: BTreeMap<String, Parent>,
    lists: BTreeMap<Parent, Vec<String>>,
    /// Layers the edits so far made or made again.
    replaced: BTreeSet<String>,
    /// Layers that stay the way they are in Ink until someone decides.
    kept: BTreeSet<String>,
    out: Vec<Command>,
    clashes: Vec<Clash>,
}

impl Merge<'_> {
    fn list(&mut self, here: &Document, page: &str) {
        self.lists
            .insert(None, roots(here, page).cloned().collect());
        for node in on_page(here, page) {
            let id = Some(node.id.clone());
            self.lists.insert(id, node.children.clone());
        }
    }

    fn clash(&mut self, node: &Node, about: About, other: Vec<Command>) {
        self.clashes.push(Clash {
            id: node.id.clone(),
            name: node.name.clone(),
            about,
            other,
        });
    }

    fn last(&self, id: &str) -> Option<&Node> {
        self.before?.nodes.get(id)
    }

    /// Whether anything in a layer is no longer the way Figma sent it last.
    fn is_changed(&self, document: &Document, id: &str) -> bool {
        subtree(document, id).into_iter().any(|id| {
            let node = &document.nodes[id];
            self.last(id).is_none_or(|last| !is_same(last, node))
        })
    }

    /// Makes a layer with everything in it, for one that Ink has nothing of.
    fn build(&self, id: &str, parent: Parent, index: Option<usize>, out: &mut Vec<Command>) {
        let node = Node {
            children: vec![],
            ..self.after.nodes[id].clone()
        };
        out.push(Command::Create {
            node,
            parent,
            index,
        });
        for child in &self.after.nodes[id].children {
            self.build(child, Some(id.into()), None, out);
        }
    }

    fn forget(&mut self, id: &str) {
        if let Some(parent) = self.parents.remove(id)
            && let Some(list) = self.lists.get_mut(&parent)
        {
            list.retain(|other| other != id);
        }
        for child in self.lists.remove(&Some(id.into())).unwrap_or_default() {
            self.forget(&child);
        }
    }

    /// A layer cannot change its kind, so it is made again.
    fn replace(&mut self, here: &Document) {
        for (id, node) in &self.after.nodes {
            let last = self.before.and_then(|before| before.nodes.get(id));
            let changed = last.is_none_or(|last| last.kind != node.kind);
            let differs = here.nodes.get(id).is_some_and(|own| own.kind != node.kind);
            if changed && differs && self.parents.contains_key(id) && !self.kept.contains(id) {
                let inside = subtree(here, id);
                if last.is_some() && self.is_changed(here, id) {
                    let sent = subtree(self.after, id);
                    let is_elsewhere =
                        |id: &&str| self.parents.contains_key(*id) && !inside.contains(id);
                    // Taking Figma's version would need layers that are in other frames here.
                    if !sent.iter().any(is_elsewhere) {
                        let mut other = vec![Command::Delete { id: id.clone() }];
                        self.build(id, self.parents[id].clone(), None, &mut other);
                        self.clash(&here.nodes[id], About::Kind, other);
                    }
                    let all = inside.into_iter().chain(sent);
                    self.kept.extend(all.map(str::to_owned));
                    continue;
                }
                self.replaced.extend(
                    inside
                        .into_iter()
                        .filter(|id| self.after.nodes.contains_key(*id))
                        .map(str::to_owned),
                );
                self.out.push(Command::Delete { id: id.clone() });
                self.forget(id);
            }
        }
    }

    fn is_inside(&self, parent: &Parent, id: &str) -> bool {
        let mut at = parent.as_ref();
        while let Some(parent) = at {
            if parent == id {
                return true;
            }
            at = self.parents.get(parent).and_then(Option::as_ref);
        }
        false
    }

    /// Whether to put the layers in Figma's order. Someone in Ink may have made another one.
    fn is_reordered(&mut self, here: &Document, parent: &Parent, wanted: &[String]) -> bool {
        let Some(before) = self.before else {
            return true;
        };
        let last = members(before, parent);
        let own = self.lists.get(parent).cloned().unwrap_or_default();
        // New, moved and deleted layers leave the order of the others alone.
        let shared = |list: &[String]| -> Vec<String> {
            let is_shared =
                |id: &&String| last.contains(id) && own.contains(id) && wanted.contains(id);
            list.iter().filter(is_shared).cloned().collect()
        };
        let [last, own, new] = [last, &own, wanted].map(shared);
        if last == new {
            return own == last;
        }
        if own == last || own == new {
            return true;
        }
        if let Some(frame) = parent.as_ref().and_then(|id| here.nodes.get(id)) {
            let order = new.into_iter().enumerate();
            let other = order.map(|(index, id)| Command::Reorder { id, index });
            self.clash(frame, About::Order, other.collect());
        }
        false
    }

    /// Makes new layers and moves the ones that Figma moved, parents first.
    fn arrange(&mut self, here: &Document, parent: &Parent) {
        let wanted = members(self.after, parent);
        let reordered = self.is_reordered(here, parent, wanted);
        let mut previous: Option<&String> = None;
        for id in wanted {
            if self.kept.contains(id) {
                previous = Some(id);
                continue;
            }
            let after_previous = |list: &[String]| {
                let at = previous.and_then(|previous| list.iter().position(|id| id == previous));
                at.map_or(0, |at| at + 1)
            };
            let is_crossed = self.is_inside(parent, id);
            let list = self.lists.entry(parent.clone()).or_default();
            match self.parents.get(id) {
                None => {
                    let was_there = self.was.as_ref().is_some_and(|was| was.contains_key(id));
                    if was_there && !self.replaced.contains(id) {
                        // Someone deleted it in Ink. That holds unless Figma changed it since.
                        if !self.is_changed(self.after, id) {
                            continue;
                        }
                        let gone = subtree(self.after, id).into_iter();
                        let gone = gone.filter(|id| !self.parents.contains_key(*id));
                        self.replaced.extend(gone.map(str::to_owned));
                        let other = vec![Command::Delete { id: id.clone() }];
                        self.clash(&self.after.nodes[id], About::DeletedInInk, other);
                    }
                    let list = self.lists.entry(parent.clone()).or_default();
                    let index = after_previous(list);
                    list.insert(index, id.clone());
                    self.replaced.insert(id.clone());
                    self.out.push(Command::Create {
                        node: Node {
                            children: vec![],
                            ..self.after.nodes[id].clone()
                        },
                        parent: parent.clone(),
                        index: Some(index),
                    });
                }
                Some(own) if own != parent => {
                    let was = self.was.as_ref().map(|was| was.get(id));
                    if was == Some(Some(parent)) || is_crossed {
                        // Someone moved it in Ink, or put its new parent into it there.
                        self.arrange(here, &Some(id.clone()));
                        continue;
                    }
                    if was.is_some_and(|was| was != Some(own)) {
                        let node = &self.after.nodes[id];
                        let sent = value(node);
                        let place = SPOT.map(|key| (key.to_owned(), sent[key].clone()));
                        let other = vec![
                            Command::Reparent {
                                id: id.clone(),
                                parent: parent.clone(),
                                index: None,
                            },
                            Command::Update {
                                id: id.clone(),
                                patch: Patch::from_iter(place),
                            },
                        ];
                        self.clash(node, About::Parent, other);
                        self.arrange(here, &Some(id.clone()));
                        continue;
                    }
                    let own = own.clone();
                    let index = after_previous(list);
                    list.insert(index, id.clone());
                    if let Some(list) = self.lists.get_mut(&own) {
                        list.retain(|other| other != id);
                    }
                    self.out.push(Command::Reparent {
                        id: id.clone(),
                        parent: parent.clone(),
                        index: Some(index),
                    });
                }
                Some(_) => {
                    let at = list.iter().position(|other| other == id).unwrap_or(0);
                    if reordered && at < after_previous(list) {
                        list.remove(at);
                        let index = after_previous(list);
                        list.insert(index, id.clone());
                        self.out.push(Command::Reorder {
                            id: id.clone(),
                            index,
                        });
                    }
                }
            }
            self.parents.insert(id.clone(), parent.clone());
            previous = Some(id);
            self.arrange(here, &Some(id.clone()));
        }
    }

    fn update(&mut self, here: &Document) {
        let page = &self.after.pages[0].id;
        let theirs = parents(self.after, page);
        let mut places = self
            .before
            .map(|before| tree::moved(before, self.after, here))
            .unwrap_or_default();
        let trees = self.before.map(Tree::new).zip(Some(Tree::new(here)));
        let is_moved = |id: &str| {
            let trees = trees.as_ref();
            trees.is_some_and(|(last, own)| last.is_moved(own, id))
        };
        for (id, node) in &self.after.nodes {
            let Some(own) = here.nodes.get(id) else {
                continue;
            };
            if self.replaced.contains(id)
                || self.kept.contains(id)
                || !self.parents.contains_key(id)
            {
                continue;
            }
            let last = self.before.and_then(|before| before.nodes.get(id));
            let last = last.unwrap_or(own);
            if last == node && !places.contains_key(id) {
                continue;
            }
            let id = id.clone();
            if last.component != node.component && own.component != node.component {
                self.out.push(if node.component {
                    Command::MakeComponent { id: id.clone() }
                } else {
                    Command::UnmakeComponent { id: id.clone() }
                });
            }
            let last = last.clone();
            let mut patch = difference(&last, node, own);
            if let Some(place) = places.remove(&id) {
                patch.retain(|key, _| {
                    let key = key.as_str();
                    !SPOT.contains(&key) && !SIZE.contains(&key)
                });
                patch.extend(place);
            } else if self.parents.get(&id) != theirs.get(&id) {
                // Someone in Ink put the layer elsewhere, where Figma's coordinates mean nothing.
                // Taking them over would send them back changed, again and again.
                patch.retain(|key, _| !SPOT.contains(&key.as_str()));
            }
            self.settle(&last, own, patch, is_moved(&id));
        }
        for (id, patch) in places {
            if let Some(own) = here.nodes.get(&id)
                && self.parents.contains_key(&id)
                && !self.kept.contains(&id)
                && !self.replaced.contains(&id)
            {
                let last = self.last(&id).unwrap_or(own).clone();
                self.settle(&last, own, patch, is_moved(&id));
            }
        }
    }

    /// Applies what only Figma changed, and asks about what someone changed in Ink too.
    fn settle(&mut self, last: &Node, own: &Node, mut patch: Patch, is_moved: bool) {
        let (last_value, own_value) = (value(last), value(own));
        let is_changed = |path: &str| {
            // Only someone who sets a size has chosen it.
            let is_chosen = match path {
                "width" => own.width_mode == Sizing::Fixed,
                "height" => own.height_mode == Sizing::Fixed,
                _ => true,
            };
            is_chosen && !near(at(&last_value, path), at(&own_value, path))
        };
        let mut parts: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for path in paths(&patch) {
            parts.entry(part(&path)).or_default().push(path);
        }
        let mut clashing = parts.clone();
        clashing.retain(|name, changed| {
            match PARTS.iter().find(|(part, _)| part == name) {
                Some(("position", _)) => is_moved,
                Some(("size", _)) if own.kind == Kind::Group => is_moved,
                Some(("fill", _)) => !same_fills(last, own),
                Some((_, all)) => all.iter().any(|path| is_changed(path)),
                // Each side can set other parts of a layout.
                None if name == "layout" => {
                    let fields = patch["layout"].as_object().into_iter().flatten();
                    let (last, own) = (&last_value["layout"], &own_value["layout"]);
                    let mut fields = fields.map(|(key, new)| (&last[key], &own[key], new));
                    fields.any(|(last, own, new)| last != own && own != new)
                }
                None => changed.iter().any(|path| is_changed(path)),
            }
        });
        // Text that grows with its words changes its size along with them.
        if own.kind == Kind::Text
            && let Some(words) = clashing.get_mut("text")
            && let Some(size) = parts.remove("size")
        {
            words.extend(size);
            clashing.remove("size");
        }
        for (part, changed) in clashing {
            let mut other = Patch::new();
            for path in &changed {
                take(&mut patch, &mut other, path);
            }
            // Someone who has to choose sees all of it, also what stayed the same.
            let all = PARTS.iter().find(|(name, _)| *name == part);
            let all = all.map_or(&[][..], |(_, paths)| *paths).iter();
            let shown: BTreeSet<String> =
                all.map(|path| (*path).to_owned()).chain(changed).collect();
            let values = |from: &Value| -> Patch {
                let shown = shown.iter();
                shown
                    .map(|path| (path.clone(), at(from, path).clone()))
                    .collect()
            };
            let (before, ink) = (values(&last_value), values(&own_value));
            let mut figma = ink.clone();
            let whole = json!(other);
            figma.extend(paths(&other).into_iter().map(|path| {
                let value = at(&whole, &path).clone();
                (path, value)
            }));
            let about = About::Property {
                part,
                before,
                ink,
                figma,
            };
            let id = own.id.clone();
            self.clash(own, about, vec![Command::Update { id, patch: other }]);
        }
        if !patch.is_empty() {
            let id = own.id.clone();
            self.out.push(Command::Update { id, patch });
        }
    }

    fn delete(&mut self, here: &Document) {
        let Some(before) = self.before else {
            return;
        };
        let gone: BTreeSet<&String> = before
            .nodes
            .keys()
            .filter(|id| !self.after.nodes.contains_key(*id) && !self.kept.contains(*id))
            .collect();
        for id in &gone {
            let Some(parent) = self.parents.get(*id) else {
                continue;
            };
            // What is inside a layer goes, or stays, with it.
            if parent.as_ref().is_some_and(|parent| gone.contains(parent)) {
                continue;
            }
            let was = self.was.as_ref().and_then(|was| was.get(*id));
            let delete = Command::Delete { id: (*id).clone() };
            if was != Some(parent) || self.holds_work(here, id) {
                self.clash(&here.nodes[*id], About::DeletedInFigma, vec![delete]);
            } else {
                self.out.push(delete);
            }
        }
    }

    /// Whether someone in Ink changed anything that is in a layer now.
    fn holds_work(&self, here: &Document, id: &str) -> bool {
        let Some((last, own)) = self.last(id).zip(here.nodes.get(id)) else {
            return true;
        };
        // Figma may have moved some of it out before it deleted the rest.
        let list = self.lists.get(&Some(id.to_owned()));
        !is_same(last, own)
            || list
                .into_iter()
                .flatten()
                .any(|child| self.holds_work(here, child))
    }
}

const SPOT: [&str; 5] = ["x", "y", "rotation", "flip_x", "flip_y"];
const SIZE: [&str; 2] = ["width", "height"];

/// Properties that a person sees as one.
const PARTS: [(&str, &[&str]); 8] = [
    ("position", &SPOT),
    (
        "size",
        &[
            "width",
            "height",
            "width_mode",
            "height_mode",
            "flow.width_fallback",
            "flow.height_fallback",
        ],
    ),
    ("text", &["text", "typography.spans", "typography.lists"]),
    ("fill", &["fill", "appearance.fill", "appearance.fills"]),
    ("stroke", &["stroke", "appearance.stroke"]),
    ("shadow", &["shadow", "appearance.shadow"]),
    ("corners", &["radius", "shape.corners", "shape.smoothing"]),
    ("path", &["path", "even_odd", "view_box"]),
];

pub(super) fn part(path: &str) -> String {
    let known = PARTS.iter().find(|(_, paths)| paths.contains(&path));
    known.map_or(path, |(part, _)| part).to_owned()
}

fn paths(patch: &Patch) -> Vec<String> {
    let mut found = vec![];
    for (key, value) in patch {
        match value.as_object() {
            Some(fields) if SECTIONS.contains(&key.as_str()) => {
                found.extend(fields.keys().map(|field| format!("{key}.{field}")));
            }
            _ => found.push(key.clone()),
        }
    }
    found
}

pub(super) fn at<'a>(node: &'a Value, path: &str) -> &'a Value {
    match path.split_once('.') {
        Some((section, key)) => &node[section][key],
        None => &node[path],
    }
}

/// Moves one property from a patch to another.
fn take(from: &mut Patch, to: &mut Patch, path: &str) {
    let Some((section, key)) = path.split_once('.') else {
        to.extend(from.remove_entry(path));
        return;
    };
    if let Some(fields) = from.get_mut(section).and_then(Value::as_object_mut) {
        if let Some(value) = fields.remove(key) {
            let slot = to.entry(section).or_insert_with(|| json!({}));
            slot[key] = value;
        }
        if fields.is_empty() {
            from.remove(section);
        }
    }
}

pub(super) fn value(node: &Node) -> Value {
    // Every layer has a form in JSON, because documents are saved that way.
    to_value(node).unwrap_or_default()
}

/// Whether two values are the same apart from rounding, which Figma and Ink do differently.
pub(super) fn near(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(one), Value::Number(other)) => match (one.as_f64(), other.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 2e-3 + 1e-6 * a.abs().max(b.abs()),
            _ => a == b,
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            let is_near = |(key, a): (&String, &Value)| b.get(key).is_some_and(|b| near(a, b));
            a.len() == b.len() && a.iter().all(is_near)
        }
        _ => a == b,
    }
}

/// `to` with some properties from `from`.
pub(super) fn copy(paths: &[&str], from: &Node, to: &Node) -> Node {
    let (source, mut target) = (value(from), value(to));
    for path in paths {
        let (section, key) = path.split_once('.').unwrap_or(("", path));
        let (source, target) = if section.is_empty() {
            (&source, &mut target)
        } else {
            (&source[section], &mut target[section])
        };
        let Some(target) = target.as_object_mut() else {
            continue;
        };
        // Settings are left out while they have their usual value.
        match source.get(key) {
            Some(value) => target.insert(key.into(), value.clone()),
            None => target.remove(key),
        };
    }
    // Both halves are layers already, so their mix reads like one.
    serde_json::from_value(target).unwrap_or_else(|_| to.clone())
}

/// Whether two versions of a layer are the same, on whatever page.
fn is_same(a: &Node, b: &Node) -> bool {
    let page_id = a.page_id.clone();
    *a == Node {
        page_id,
        ..b.clone()
    }
}

/// The fields that Figma changed, unless Ink has the same already.
fn difference(last: &Node, new: &Node, own: &Node) -> Patch {
    const FIXED: [&str; 8] = [
        "id",
        "page_id",
        "kind",
        "children",
        "component",
        "master",
        "overrides",
        "script",
    ];
    let (last_value, new_value, own_value) = (value(last), value(new), value(own));
    let mut patch = Patch::new();
    for (key, value) in new_value.as_object().into_iter().flatten() {
        let (last, own) = (&last_value[key], &own_value[key]);
        if FIXED.contains(&key.as_str()) || last == value || own == value {
            continue;
        }
        let is_section = SECTIONS.contains(&key.as_str());
        let changes = match (last.as_object(), value.as_object()) {
            (Some(last), Some(new)) if is_section || key == "layout" => fields(last, new),
            _ => {
                patch.insert(key.clone(), value.clone());
                continue;
            }
        };
        let changes = if is_section {
            changes
        } else {
            let mut whole = own.as_object().cloned().unwrap_or_default();
            whole.extend(changes);
            whole
        };
        patch.insert(key.clone(), Value::Object(changes));
    }
    // Ink moves styles along with new words by itself, but Figma has done that already.
    let styled =
        |node: &Node| !node.typography.spans.is_empty() || !node.typography.lists.is_empty();
    if patch.contains_key("text") && (styled(last) || styled(new)) {
        let kind = patch.entry("typography").or_insert_with(|| json!({}));
        kind["spans"] = json!(new.typography.spans);
        kind["lists"] = json!(new.typography.lists);
    }
    patch
}

fn fields(last: &Patch, new: &Patch) -> Patch {
    let changed = new
        .iter()
        .filter(|(key, value)| last.get(*key) != Some(value));
    let mut out: Patch = changed
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    // Settings are left out while they have their usual value.
    for (key, value) in last.iter().filter(|(key, _)| !new.contains_key(*key)) {
        let usual = match value {
            Value::Bool(_) => json!(false),
            Value::Array(_) => json!([]),
            Value::Object(_) if matches!(key.as_str(), "axes" | "features") => json!({}),
            Value::Number(_) => json!(0),
            _ => Value::Null,
        };
        out.insert(key.clone(), usual);
    }
    out
}
