use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use ink_model::{Asset, Conflict, Document, Kind, Node, Patch, SECTIONS};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::document::{self, Parts};
use crate::instances;
use crate::lists::{List, PAGES, by_page, members, set_members};
use crate::stamps::{DOCUMENT, Origins, Slot, Stamp, Stamps};

mod rewind;
mod selection;
pub(crate) use selection::Selection;

/// Everything one committed batch changed, with enough provenance to reverse it safely.
#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub revision: u64,
    pub author: String,
    /// The page the edit was made on.
    pub page: String,
    pub label: String,
    pub layers: Arc<[String]>,
    /// Set while the edit is undone: when, and by whom.
    pub undone: Option<(u64, String)>,
    nodes: BTreeMap<String, NodeChange>,
    pub cells: Vec<Cell>,
    orders: Vec<OrderChange>,
    assets: Vec<AssetChange>,
    /// Slots the edit relied on without writing them, with the origin they had.
    inputs: Vec<(String, Slot, u64)>,
}

/// A node created (`before` is empty) or removed (`after` is empty). Children live in `orders`.
#[derive(Clone, Serialize, Deserialize)]
struct NodeChange {
    before: Option<Node>,
    after: Option<Node>,
    #[serde(with = "crate::history::origins")]
    origins: Origins,
}

/// One slot of a layer, or of the document when `id` is `DOCUMENT`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Cell {
    pub id: String,
    pub slot: Slot,
    #[serde(with = "crate::history::value")]
    before: Option<Value>,
    #[serde(with = "crate::history::value")]
    after: Option<Value>,
    prior: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct OrderChange {
    list: List,
    before: Vec<String>,
    after: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct AssetChange {
    id: String,
    before: Option<Asset>,
    after: Option<Asset>,
    prior: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

/// What commands placed explicitly, as opposed to what shifted around it.
#[derive(Default)]
pub struct Moved {
    pub layers: BTreeSet<String>,
    pub pages: BTreeSet<String>,
}

impl Record {
    pub fn between(
        before: &Document,
        after: &Document,
        moved: &Moved,
        stamps: &Stamps,
        revision: u64,
    ) -> Self {
        let mut record = Self {
            revision,
            author: String::new(),
            page: String::new(),
            label: String::new(),
            layers: Arc::default(),
            undone: None,
            nodes: BTreeMap::new(),
            cells: Vec::new(),
            orders: Vec::new(),
            assets: Vec::new(),
            inputs: Vec::new(),
        };
        let mut order_changed = before.roots != after.roots;
        if before.nodes.keys().eq(after.nodes.keys()) {
            for (node, new) in before.nodes.values().zip(after.nodes.values()) {
                if new != node {
                    order_changed |= node.children != new.children || node.page_id != new.page_id;
                    record.fields(node, new, stamps);
                }
            }
        } else {
            order_changed = true;
            for (id, node) in &before.nodes {
                match after.nodes.get(id) {
                    None => record.node(id, Some(node), None, stamps),
                    Some(new) if new != node => record.fields(node, new, stamps),
                    Some(_) => {}
                }
            }
            for (id, node) in &after.nodes {
                if !before.nodes.contains_key(id) {
                    record.node(id, None, Some(node), stamps);
                }
            }
        }
        if order_changed {
            record.order(before, after, &moved.layers, stamps);
        }
        if document::differ(before, after) {
            record.document(before, after, &moved.pages, stamps);
        }
        let ids: BTreeSet<_> = before.assets.keys().chain(after.assets.keys()).collect();
        for id in ids {
            let (old, new) = (before.assets.get(id), after.assets.get(id));
            if old != new {
                record.assets.push(AssetChange {
                    id: id.clone(),
                    before: old.cloned(),
                    after: new.cloned(),
                    prior: stamps.asset(id).origin,
                });
            }
        }
        record.rely_on_parents(after, stamps);
        record
    }

    fn node(&mut self, id: &str, before: Option<&Node>, after: Option<&Node>, stamps: &Stamps) {
        let bare = |node: &Node| Node {
            children: Vec::new(),
            ..node.clone()
        };
        self.nodes.insert(
            id.into(),
            NodeChange {
                before: before.map(bare),
                after: after.map(bare),
                origins: stamps.origins(id),
            },
        );
    }

    fn fields(&mut self, before: &Node, after: &Node, stamps: &Stamps) {
        self.diff(&after.id, slots(before), slots(after), stamps);
    }

    fn diff(
        &mut self,
        id: &str,
        mut old: BTreeMap<Slot, Value>,
        mut new: BTreeMap<Slot, Value>,
        stamps: &Stamps,
    ) {
        let keys: BTreeSet<_> = old.keys().chain(new.keys()).cloned().collect();
        for slot in keys {
            let (before, after) = (old.remove(&slot), new.remove(&slot));
            if before != after {
                self.cells.push(Cell {
                    prior: stamps.origin(id, &slot),
                    id: id.into(),
                    slot,
                    before,
                    after,
                });
            }
        }
    }

    fn document(
        &mut self,
        before: &Document,
        after: &Document,
        moved: &BTreeSet<String>,
        stamps: &Stamps,
    ) {
        let (before, after) = (Parts::read(before), Parts::read(after));
        let names: BTreeSet<_> = before.lists.keys().chain(after.lists.keys()).collect();
        for name in names {
            let list = |parts: &Parts| parts.lists.get(name).cloned().unwrap_or_default();
            let (old, new) = (list(&before), list(&after));
            let none = BTreeSet::new();
            let moved = if name == PAGES { moved } else { &none };
            for key in placed(&old, &new, moved).into_keys() {
                let slot = Slot::Place {
                    list: name.clone(),
                    key,
                };
                self.place(DOCUMENT, slot, stamps);
            }
            self.reorder(List::Document(name.clone()), old, new);
        }
        self.diff(DOCUMENT, before.values, after.values, stamps);
    }

    fn place(&mut self, id: &str, slot: Slot, stamps: &Stamps) {
        self.cells.push(Cell {
            prior: stamps.origin(id, &slot),
            id: id.into(),
            slot,
            before: None,
            after: None,
        });
    }

    fn reorder(&mut self, list: List, before: Vec<String>, after: Vec<String>) {
        if before != after {
            self.orders.push(OrderChange {
                list,
                before,
                after,
            });
        }
    }

    fn order(
        &mut self,
        before: &Document,
        after: &Document,
        moved: &BTreeSet<String>,
        stamps: &Stamps,
    ) {
        let relisted = before.nodes.values().filter(|node| {
            after
                .nodes
                .get(&node.id)
                .is_none_or(|new| new.children != node.children)
        });
        let created = after
            .nodes
            .values()
            .filter(|node| !before.nodes.contains_key(&node.id));
        let parents: BTreeSet<_> = relisted.chain(created).map(|node| &node.id).collect();
        let children = |doc: &Document, id: &String| {
            doc.nodes
                .get(id)
                .map(|node| node.children.clone())
                .unwrap_or_default()
        };
        let mut lists: Vec<_> = parents
            .into_iter()
            .map(|id| {
                (
                    List::Layer(id.clone()),
                    children(before, id),
                    children(after, id),
                )
            })
            .collect();
        let (mut old, mut new) = (by_page(before), by_page(after));
        let pages: BTreeSet<_> = old.keys().chain(new.keys()).copied().collect();
        for page in pages {
            lists.push((
                List::Page(page.into()),
                old.remove(page).unwrap_or_default(),
                new.remove(page).unwrap_or_default(),
            ));
        }
        let mut placements: BTreeMap<String, bool> = BTreeMap::new();
        for (list, old, new) in lists {
            for (id, relisted) in placed(&old, &new, moved) {
                *placements.entry(id).or_insert(false) |= relisted;
            }
            self.reorder(list, old, new);
        }
        for (id, relisted) in placements {
            if self.nodes.contains_key(&id) {
                continue;
            }
            if relisted {
                self.place(&id, Slot::Parent, stamps);
            }
            self.place(&id, Slot::Index, stamps);
        }
    }

    /// An inverse placement still needs the same parent and layout semantics.
    fn rely_on_parents(&mut self, doc: &Document, stamps: &Stamps) {
        let mut inputs = BTreeSet::new();
        let mut tree = None;
        for cell in &self.cells {
            let Slot::Field(field) = &cell.slot else {
                continue;
            };
            if cell.id == DOCUMENT || !is_position(field) {
                continue;
            }
            inputs.insert((cell.id.clone(), Slot::Parent));
            inputs.insert((cell.id.clone(), Slot::field("flow.absolute")));
            let parents = tree.get_or_insert_with(|| parents(doc));
            if let Some(Some(parent)) = parents.get(cell.id.as_str())
                && !self.nodes.contains_key(*parent)
            {
                inputs.insert(((*parent).to_owned(), Slot::field("layout")));
            }
        }
        for cell in &self.cells {
            inputs.remove(&(cell.id.clone(), cell.slot.clone()));
        }
        for (id, slot) in inputs {
            let origin = stamps.origin(&id, &slot);
            self.inputs.push((id, slot, origin));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
            && self.cells.is_empty()
            && self.orders.is_empty()
            && self.assets.is_empty()
    }

    pub fn shared_appearance(&self) -> bool {
        self.cells.iter().any(|cell| {
            cell.id == DOCUMENT
                && match &cell.slot {
                    Slot::Field(list)
                    | Slot::Entry { list, .. }
                    | Slot::Content { list, .. }
                    | Slot::Place { list, .. } => list == "fonts" || list.starts_with("design."),
                    _ => false,
                }
        })
    }

    pub fn affected(&self) -> Vec<String> {
        let ids: BTreeSet<_> = self
            .nodes
            .keys()
            .chain(self.cells.iter().map(|cell| &cell.id))
            .filter(|id| *id != DOCUMENT)
            .collect();
        ids.into_iter().cloned().collect()
    }

    pub fn target(&self) -> Option<&str> {
        self.nodes
            .keys()
            .chain(self.cells.iter().map(|cell| &cell.id))
            .find(|id| *id != DOCUMENT)
            .map(String::as_str)
    }

    pub fn fill_change(&self) -> Option<(String, String)> {
        let target = &self.cells.first()?.id;
        if !self.nodes.is_empty()
            || target == DOCUMENT
            || self.cells.iter().any(|cell| cell.id != *target)
        {
            return None;
        }
        let fill = self
            .cells
            .iter()
            .find(|cell| matches!(&cell.slot, Slot::Field(field) if field == "fill"))?;
        let color = |value: &Value| {
            if value.get("type")? != "solid" {
                return None;
            }
            Some(value.get("color")?.as_str()?.to_owned())
        };
        Some((color(fill.before.as_ref()?)?, color(fill.after.as_ref()?)?))
    }

    pub fn describe(&self, doc: &Document) -> String {
        if let Some(label) = self.describe_document() {
            return label;
        }
        let created = self
            .nodes
            .values()
            .filter(|node| node.after.is_some())
            .count();
        let removed = self.nodes.len() - created;
        let affected = self.affected();
        let verb = match (created, removed) {
            (1.., 0) if created == affected.len() => "Created",
            (0, 1..) if removed == affected.len() => "Deleted",
            _ => "Updated",
        };
        match affected.as_slice() {
            [] => "Updated images".into(),
            [id] => {
                let node = doc
                    .nodes
                    .get(id)
                    .or_else(|| self.nodes.get(id)?.before.as_ref());
                let name = node
                    .map(|node| node.name.trim())
                    .filter(|name| !name.is_empty());
                format!("{verb} {}", name.unwrap_or("1 layer"))
            }
            ids => format!("{verb} {} layers", ids.len()),
        }
    }

    /// Names an edit by what it did to pages, or to the document when no layer changed.
    fn describe_document(&self) -> Option<String> {
        let cells = || self.cells.iter().filter(|cell| cell.id == DOCUMENT);
        let name = |key: &str| {
            cells().find_map(|cell| match &cell.slot {
                Slot::Content { list, key: other } if list == PAGES && other == key => {
                    let page = cell.after.as_ref().or(cell.before.as_ref())?;
                    page.get("name")?.as_str()
                }
                _ => None,
            })
        };
        let page = cells().find_map(|cell| match &cell.slot {
            Slot::Entry { list, key } if list == PAGES => {
                let verb = if cell.after.is_some() {
                    "Created"
                } else {
                    "Deleted"
                };
                Some(format!("{verb} page {}", name(key)?))
            }
            _ => None,
        });
        if page.is_some() || !self.affected().is_empty() {
            return page;
        }
        let parts: BTreeSet<&str> = cells()
            .map(|cell| match &cell.slot {
                Slot::Field(list)
                | Slot::Entry { list, .. }
                | Slot::Content { list, .. }
                | Slot::Place { list, .. } => list.strip_prefix("design.").unwrap_or(list),
                _ => "document",
            })
            .collect();
        let mut parts = parts.into_iter();
        let part = parts.next()?;
        Some(match (part, parts.next()) {
            (_, Some(_)) => "Updated document".into(),
            ("name", None) => "Renamed document".into(),
            (part, None) => format!("Updated {part}"),
        })
    }

    /// Reverses or repeats the edit on the current document, leaving unrelated work in place.
    ///
    /// The caller still has to validate the result and look for `broken_links` in it.
    pub fn replay(
        &self,
        doc: &Document,
        stamps: &Stamps,
        direction: Direction,
    ) -> Result<Document, Vec<Conflict>> {
        let conflicts = self.dependents(doc, stamps, direction);
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
        self.effect(doc, direction)
    }

    fn effect(&self, doc: &Document, direction: Direction) -> Result<Document, Vec<Conflict>> {
        let mut next = doc.clone();
        self.apply_in_place(&mut next, direction, |next, parts| {
            self.arrange(next, parts, direction == Direction::Undo);
        })
        .ok_or_else(|| vec![undated(doc, DOCUMENT, &Slot::Node)])?;
        let cycles = self.cycles(&next);
        if cycles.is_empty() {
            return Ok(next);
        }
        let mut conflicts = broken_links(&next);
        conflicts.extend(cycles);
        Err(conflicts)
    }

    fn apply_in_place(
        &self,
        next: &mut Document,
        direction: Direction,
        arrange: impl FnOnce(&mut Document, Option<&mut Parts>),
    ) -> Option<()> {
        let undo = direction == Direction::Undo;
        for (id, change) in &self.nodes {
            match if undo { &change.before } else { &change.after } {
                Some(node) => next.nodes.insert(id.clone(), node.clone()),
                None => next.nodes.remove(id),
            };
        }
        let mut parts = self
            .cells
            .iter()
            .any(|cell| cell.id == DOCUMENT)
            .then(|| Parts::read(next));
        let mut writes: BTreeMap<&str, Vec<(&Slot, Option<&Value>)>> = BTreeMap::new();
        for cell in &self.cells {
            let value = if undo { &cell.before } else { &cell.after };
            if let Some(parts) = parts.as_mut().filter(|_| cell.id == DOCUMENT) {
                match value {
                    Some(value) => parts.values.insert(cell.slot.clone(), value.clone()),
                    None => parts.values.remove(&cell.slot),
                };
                continue;
            }
            writes
                .entry(&cell.id)
                .or_default()
                .push((&cell.slot, value.as_ref()));
        }
        for (id, cells) in writes {
            write(next.nodes.get_mut(id)?, &cells)?;
        }
        arrange(next, parts.as_mut());
        if let Some(parts) = parts {
            parts.write(next).ok()?;
        }
        for change in &self.assets {
            match if undo { &change.before } else { &change.after } {
                Some(asset) => next.assets.insert(change.id.clone(), asset.clone()),
                None => next.assets.remove(&change.id),
            };
        }
        Some(())
    }

    fn dependents(&self, doc: &Document, stamps: &Stamps, direction: Direction) -> Vec<Conflict> {
        let undo = direction == Direction::Undo;
        let expected = |prior: u64| if undo { self.revision } else { prior };
        let placed = self.placed();
        let mut pages = by_page(doc);
        let mut conflicts = Vec::new();
        let conflict = |id: &str, slot: &Slot| conflict(doc, stamps, id, slot);
        for (id, change) in &self.nodes {
            let removing = if undo {
                change.after.is_some()
            } else {
                change.before.is_some()
            };
            let own = |slot: &Slot| {
                if undo {
                    return self.revision;
                }
                let origins = &change.origins;
                origins
                    .get(slot)
                    .or_else(|| origins.get(&Slot::Node))
                    .copied()
                    .unwrap_or(0)
            };
            let node = doc.nodes.get(id);
            if removing != node.is_some() || stamps.origin(id, &Slot::Node) != own(&Slot::Node) {
                conflicts.push(conflict(id, &Slot::Node));
                continue;
            }
            let Some(node) = node else { continue };
            let slots: BTreeSet<_> = stamps
                .origins(id)
                .into_keys()
                .chain(change.origins.keys().cloned())
                .collect();
            for slot in slots {
                if stamps.origin(id, &slot) != own(&slot) {
                    conflicts.push(conflict(id, &slot));
                }
            }
            for child in &node.children {
                if !placed.contains(child.as_str()) {
                    conflicts.push(conflict(child, &Slot::Parent));
                }
            }
        }
        for cell in &self.cells {
            let target = if undo { &cell.before } else { &cell.after };
            if let Slot::Entry { list, key } = &cell.slot
                && list == PAGES
                && target.is_none()
            {
                // Removing a page must not take along layers that others put on it.
                for id in pages.remove(key.as_str()).unwrap_or_default() {
                    if !placed.contains(id.as_str()) {
                        conflicts.push(conflict(&id, &Slot::Parent));
                    }
                }
            }
            if cell.id != DOCUMENT && !doc.nodes.contains_key(&cell.id) {
                conflicts.push(conflict(&cell.id, &Slot::Node));
            } else if stamps.origin(&cell.id, &cell.slot) != expected(cell.prior) {
                conflicts.push(conflict(&cell.id, &cell.slot));
            }
        }
        for (id, slot, origin) in &self.inputs {
            if doc.nodes.contains_key(id) && stamps.origin(id, slot) != *origin {
                conflicts.push(conflict(id, slot));
            }
        }
        for change in &self.assets {
            if stamps.asset(&change.id).origin != expected(change.prior) {
                conflicts.push(asset_conflict(doc, stamps, &change.id));
            }
        }
        for change in &self.orders {
            let list = if undo { &change.before } else { &change.after };
            if !list.iter().any(|id| placed.contains(id.as_str())) {
                continue;
            }
            match &change.list {
                List::Layer(parent)
                    if !doc.nodes.contains_key(parent) && !self.nodes.contains_key(parent) =>
                {
                    conflicts.push(conflict(parent, &Slot::Node));
                }
                List::Page(page) => {
                    let slot = Slot::page(page);
                    let own = |cell: &Cell| cell.id == DOCUMENT && cell.slot == slot;
                    if !doc.has_page(page) && !self.cells.iter().any(own) {
                        conflicts.push(conflict(DOCUMENT, &slot));
                    }
                }
                _ => {}
            }
        }
        dedupe(&mut conflicts);
        conflicts
    }

    /// Layers this edit created, removed, moved or reordered.
    fn placed(&self) -> HashSet<&str> {
        let moved = self.cells.iter().filter(|cell| cell.slot == Slot::Index);
        self.nodes
            .keys()
            .chain(moved.map(|cell| &cell.id))
            .map(String::as_str)
            .collect()
    }

    /// Puts whatever this edit placed back beside its old neighbours. Everything else stays put.
    fn arrange(&self, doc: &mut Document, parts: Option<&mut Parts>, undo: bool) {
        let layers = self.placed();
        let entries: HashSet<(&str, &str)> = self
            .cells
            .iter()
            .filter_map(|cell| match &cell.slot {
                Slot::Place { list, key } => Some((list.as_str(), key.as_str())),
                _ => None,
            })
            .collect();
        let placed = |list: &List, id: &str| match list {
            List::Document(name) => entries.contains(&(name.as_str(), id)),
            _ => layers.contains(id),
        };
        let mut none = Parts::default();
        let parts = parts.unwrap_or(&mut none);
        let mut lists: BTreeMap<&List, Vec<String>> = BTreeMap::new();
        for change in &self.orders {
            let list = match &change.list {
                List::Document(name) => parts.lists.get(name).cloned(),
                list => members(doc, list),
            };
            let mut list = list.unwrap_or_default();
            list.retain(|id| !placed(&change.list, id));
            lists.insert(&change.list, list);
        }
        for change in &self.orders {
            let Some(list) = lists.get_mut(&change.list) else {
                continue;
            };
            let wanted = if undo { &change.before } else { &change.after };
            for (index, id) in wanted.iter().enumerate() {
                if !placed(&change.list, id) {
                    continue;
                }
                let after = wanted[..index]
                    .iter()
                    .rev()
                    .find_map(|neighbour| list.iter().position(|other| other == neighbour));
                list.insert(after.map_or(0, |position| position + 1), id.clone());
            }
        }
        for (list, ids) in lists {
            match list {
                List::Document(name) => {
                    parts.lists.insert(name.clone(), ids);
                }
                list => set_members(doc, list, ids),
            }
        }
    }

    fn cycles(&self, doc: &Document) -> Vec<Conflict> {
        if !self.cells.iter().any(|cell| cell.slot == Slot::Parent) {
            return Vec::new();
        }
        let parents = parents(doc);
        self.cells
            .iter()
            .filter(|cell| cell.slot == Slot::Parent)
            .filter(|cell| {
                let mut seen = HashSet::new();
                let mut current = Some(cell.id.as_str());
                while let Some(id) = current {
                    if !seen.insert(id) {
                        return true;
                    }
                    current = parents.get(id).copied().flatten();
                }
                false
            })
            .map(|cell| undated(doc, &cell.id, &Slot::Parent))
            .collect()
    }

    /// Stamps the first commit, an undo or a redo of this edit.
    pub fn stamp(&self, stamps: &mut Stamps, direction: Direction, revision: u64) {
        let undo = direction == Direction::Undo;
        let origin = |prior: u64| if undo { prior } else { self.revision };
        for (id, change) in &self.nodes {
            let present = if undo {
                change.before.is_some()
            } else {
                change.after.is_some()
            };
            let prior = change.origins.get(&Slot::Node).copied().unwrap_or(0);
            let origins = if undo && present {
                let mut origins = change.origins.clone();
                origins.entry(Slot::Node).or_insert(0);
                origins
            } else {
                Origins::from([(Slot::Node, origin(prior))])
            };
            stamps.replace(id, origins, revision);
        }
        for cell in &self.cells {
            let stamp = Stamp {
                changed: revision,
                origin: origin(cell.prior),
            };
            stamps.set(&cell.id, cell.slot.clone(), stamp);
        }
        for change in &self.assets {
            stamps.set_asset(
                &change.id,
                Stamp {
                    changed: revision,
                    origin: origin(change.prior),
                },
            );
        }
    }

    /// Logs the lists that differ between two documents this edit moved between.
    pub fn log_orders(&self, before: &Document, stamps: &mut Stamps, revision: u64) {
        for change in &self.orders {
            let list = members(before, &change.list).unwrap_or_default();
            stamps.order_changed(revision, change.list.clone(), list);
        }
    }
}

/// The IDs an edit placed in a list, and whether they are new to it or left it.
///
/// `moved` names what commands placed explicitly. When that does not explain the new order,
/// everything that stayed counts as placed.
fn placed(old: &[String], new: &[String], moved: &BTreeSet<String>) -> BTreeMap<String, bool> {
    let mut placed = BTreeMap::new();
    if old == new {
        return placed;
    }
    let (was, is): (HashSet<_>, HashSet<_>) = (old.iter().collect(), new.iter().collect());
    for id in was.symmetric_difference(&is) {
        placed.insert((*id).clone(), true);
    }
    let kept = |list: &[String], skip: &dyn Fn(&String) -> bool| -> Vec<String> {
        list.iter()
            .filter(|id| was.contains(id) && is.contains(id) && !skip(id))
            .cloned()
            .collect()
    };
    if kept(old, &|_| false) != kept(new, &|_| false) {
        let explained = kept(old, &|id| moved.contains(id)) == kept(new, &|id| moved.contains(id));
        for id in kept(new, &|id| explained && !moved.contains(id)) {
            placed.entry(id).or_insert(false);
        }
    }
    placed
}

/// Whether a property only means something together with the layout around it.
pub fn is_position(field: &str) -> bool {
    matches!(
        field,
        "x" | "y" | "width" | "height" | "width_mode" | "height_mode"
    ) || field.starts_with("flow.")
}

/// The list a layer is in.
pub fn home(doc: &Document, id: &str) -> Option<List> {
    Some(match *parents(doc).get(id)? {
        Some(parent) => List::Layer(parent.into()),
        None => List::Page(doc.nodes.get(id)?.page_id.clone()),
    })
}

pub fn parents(doc: &Document) -> BTreeMap<&str, Option<&str>> {
    parent_entries(doc).collect()
}

pub(crate) fn parent_entries(doc: &Document) -> impl Iterator<Item = (&str, Option<&str>)> {
    let roots = doc.roots.iter().map(|id| (id.as_str(), None));
    let nested = doc.nodes.values().flat_map(|node| {
        node.children
            .iter()
            .map(|child| (child.as_str(), Some(node.id.as_str())))
    });
    roots.chain(nested)
}

/// References that no longer resolve: instances without a component, orphaned overrides, paints
/// and recipes without an image, slides without a frame and comments without a page.
pub fn broken_links(doc: &Document) -> Vec<Conflict> {
    let mut conflicts = Vec::new();
    for node in doc.nodes.values() {
        if node.images().any(|asset| !doc.assets.contains_key(asset)) {
            conflicts.push(undated(doc, &node.id, &Slot::field("fill")));
        }
        if node.kind != Kind::Instance {
            continue;
        }
        let master = node.master.as_deref().unwrap_or_default();
        if !doc.nodes.get(master).is_some_and(|master| master.component) {
            conflicts.push(undated(doc, &node.id, &Slot::field("master")));
            continue;
        }
        for (target, patch) in &node.overrides {
            if target != master && !instances::reaches(doc, node, target) {
                conflicts.push(Conflict {
                    id: node.id.clone(),
                    field: format!("overrides.{target}"),
                    current: Value::Object(patch.clone()),
                    revision: None,
                });
            }
        }
        for target in node.design.replacements.keys() {
            if !instances::reaches(doc, node, target) {
                let slot = Slot::Field(format!("design.replacements.{target}"));
                conflicts.push(undated(doc, &node.id, &slot));
            }
        }
    }
    for (id, recipe) in &doc.design.recipes {
        let mut images = recipe.images().into_iter();
        if images.any(|asset| !doc.assets.contains_key(&asset)) {
            let (list, key) = ("design.recipes".to_owned(), id.clone());
            conflicts.push(undated(doc, DOCUMENT, &Slot::Content { list, key }));
        }
    }
    let slides = doc.slides.iter().filter(|id| !doc.nodes.contains_key(*id));
    let comments = doc
        .comments
        .iter()
        .filter(|comment| !doc.has_page(&comment.page_id));
    let entries = slides
        .map(|id| ("slides", id))
        .chain(comments.map(|comment| ("comments", &comment.id)));
    for (list, key) in entries {
        let (list, key) = (list.to_owned(), key.clone());
        conflicts.push(undated(doc, DOCUMENT, &Slot::Entry { list, key }));
    }
    conflicts
}

fn document_conflict(doc: &Document, slot: &Slot) -> Conflict {
    let mut parts = Parts::read(doc);
    let current = match slot {
        Slot::Entry { list, key } | Slot::Content { list, key } => {
            parts.values.remove(&Slot::Content {
                list: list.clone(),
                key: key.clone(),
            })
        }
        Slot::Place { list, key } => parts
            .lists
            .get(list)
            .and_then(|keys| keys.iter().position(|other| other == key))
            .map(|index| json!(index)),
        slot => parts.values.remove(slot),
    };
    Conflict {
        id: doc.id.clone(),
        field: slot.label(),
        current: current.unwrap_or_default(),
        revision: None,
    }
}

/// Reports a slot that somebody changed, and in which revision.
pub fn conflict(doc: &Document, stamps: &Stamps, id: &str, slot: &Slot) -> Conflict {
    Conflict {
        revision: stamps.latest(id, slot),
        ..undated(doc, id, slot)
    }
}

/// Reports a slot that is a problem whoever changed it last.
fn undated(doc: &Document, id: &str, slot: &Slot) -> Conflict {
    if id == DOCUMENT {
        return document_conflict(doc, slot);
    }
    let node = doc.nodes.get(id);
    let current = match slot {
        Slot::Node => node.map_or(Value::Null, |node| json!(node)),
        Slot::Parent => match parents(doc).get(id).copied() {
            Some(Some(parent)) => json!(parent),
            Some(None) if doc.pages.len() > 1 => json!({ "page_id": node.map(|n| &n.page_id) }),
            _ => Value::Null,
        },
        Slot::Index => home(doc, id)
            .and_then(|list| members(doc, &list)?.iter().position(|child| child == id))
            .map_or(Value::Null, |index| json!(index)),
        Slot::Field(_) => node
            .and_then(|node| slots(node).remove(slot))
            .unwrap_or_default(),
        Slot::Override { target, field } => node
            .and_then(|node| leaves(node.overrides.get(target)?.clone()).remove(field))
            .unwrap_or_default(),
        Slot::Entry { .. } | Slot::Content { .. } | Slot::Place { .. } => Value::Null,
    };
    Conflict {
        id: id.into(),
        field: slot.label(),
        current,
        revision: None,
    }
}

/// Reports an image without its data, which can run to megabytes.
pub fn asset_conflict(doc: &Document, stamps: &Stamps, id: &str) -> Conflict {
    let current = doc
        .assets
        .get(id)
        .map_or(Value::Null, |asset| json!({ "mime": asset.mime }));
    Conflict {
        id: id.into(),
        field: "asset".into(),
        current,
        revision: Some(stamps.asset(id).changed).filter(|revision| *revision > 0),
    }
}

pub fn dedupe(conflicts: &mut Vec<Conflict>) {
    let mut seen = HashSet::new();
    conflicts.retain(|conflict| seen.insert((conflict.id.clone(), conflict.field.clone())));
}

fn object(node: &Node) -> Map<String, Value> {
    match json!(node) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// Whether the parts of an object are recorded and compared one by one.
fn is_section(path: &str) -> bool {
    SECTIONS.contains(&path)
        || matches!(
            path,
            "design.bindings"
                | "design.theme"
                | "design.replacements"
                | "design.styles"
                | "design.local"
                | "design.properties"
                | "design.interactions"
                | "design.prototype"
                | "design.motion"
        )
}

/// Splits sections into dotted parts, such as `typography.line_height`.
pub fn leaves(patch: Patch) -> BTreeMap<String, Value> {
    let mut leaves = BTreeMap::new();
    let mut stack: Vec<_> = patch.into_iter().collect();
    while let Some((path, value)) = stack.pop() {
        match value {
            Value::Object(parts) if is_section(&path) => {
                stack.extend(
                    parts
                        .into_iter()
                        .map(|(part, value)| (format!("{path}.{part}"), value)),
                );
            }
            value => {
                leaves.insert(path, value);
            }
        }
    }
    leaves
}

fn slots(node: &Node) -> BTreeMap<Slot, Value> {
    let mut map = object(node);
    for key in ["id", "page_id", "children", "overrides"] {
        map.remove(key);
    }
    let overrides = node.overrides.iter().flat_map(|(target, patch)| {
        leaves(patch.clone())
            .into_iter()
            .map(move |(field, value)| {
                (
                    Slot::Override {
                        target: target.clone(),
                        field,
                    },
                    value,
                )
            })
    });
    leaves(map)
        .into_iter()
        .map(|(name, value)| (Slot::Field(name), value))
        .chain(overrides)
        .collect()
}

/// Sets or removes a dotted part. Objects that a removal empties go too when `prune` is set.
fn put(map: &mut Patch, path: &str, value: Option<&Value>, prune: bool) {
    let nested = path
        .match_indices('.')
        .map(|(at, _)| at)
        .take_while(|at| is_section(&path[..*at]))
        .count();
    let mut parts = path.splitn(nested + 1, '.');
    let Some(head) = parts.next() else { return };
    let rest: Vec<_> = parts.collect();
    put_part(map, head, &rest, value, prune);
}

fn put_part(map: &mut Patch, head: &str, rest: &[&str], value: Option<&Value>, prune: bool) {
    let Some((next, rest)) = rest.split_first() else {
        match value {
            Some(value) => map.insert(head.into(), value.clone()),
            None => map.remove(head),
        };
        return;
    };
    if value.is_none() && !map.get(head).is_some_and(Value::is_object) {
        return;
    }
    let inner = map.entry(head).or_insert_with(|| json!({}));
    if !inner.is_object() {
        *inner = json!({});
    }
    if let Value::Object(inner) = inner {
        put_part(inner, next, rest, value, prune);
        if prune && inner.is_empty() {
            map.remove(head);
        }
    }
}

fn write(node: &mut Node, cells: &[(&Slot, Option<&Value>)]) -> Option<()> {
    let mut map = object(node);
    let mut overrides = std::mem::take(&mut node.overrides);
    for (slot, value) in cells {
        match slot {
            Slot::Field(name) => put(&mut map, name, *value, false),
            Slot::Override { target, field } => {
                let patch = overrides.entry(target.clone()).or_default();
                put(patch, field, *value, true);
            }
            _ => {}
        }
    }
    overrides.retain(|_, patch| !patch.is_empty());
    map.remove("overrides");
    let mut updated = serde_json::from_value::<Node>(Value::Object(map)).ok()?;
    updated.overrides = overrides;
    *node = updated;
    Some(())
}
