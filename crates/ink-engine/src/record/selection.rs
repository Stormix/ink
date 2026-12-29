use super::*;
use crate::{LayerChange, LayerKind, PropertyChange};

mod shared;
use shared::{Resource, Resources};

type Ids = BTreeSet<String>;

pub(crate) struct Selection {
    pub layers: BTreeMap<String, LayerChange>,
    resources: Resources,
    // A parent layout is an input of the positioned child, not of every row in the edit.
    inputs: BTreeMap<(u64, String, Slot), Ids>,
}

#[derive(Default)]
struct Row {
    before: Option<bool>,
    after: Option<bool>,
    fields: BTreeMap<Slot, PropertyChange>,
    requires: Ids,
}

impl Row {
    fn set(&mut self, slot: Slot, before: Option<Value>, after: Option<Value>) {
        self.fields
            .entry(slot.clone())
            .or_insert_with(|| PropertyChange {
                field: slot.label(),
                before,
                after: None,
            })
            .after = after;
    }

    fn finish(self, doc: &Document, id: &str) -> LayerChange {
        let kind = match (self.before, self.after) {
            (Some(false), Some(true)) => LayerKind::Created,
            (Some(true), Some(false)) => LayerKind::Removed,
            _ => LayerKind::Changed,
        };
        let name = self
            .fields
            .get(&Slot::field("name"))
            .and_then(|field| field.after.as_ref().or(field.before.as_ref()))
            .and_then(Value::as_str)
            .or_else(|| doc.nodes.get(id).map(|node| node.name.as_str()))
            .unwrap_or(id)
            .to_owned();
        LayerChange {
            id: id.into(),
            name,
            kind,
            properties: self
                .fields
                .into_values()
                .filter(|v| v.before != v.after)
                .collect(),
            dependencies: self.requires.into_iter().collect(),
            shared: Vec::new(),
            conflicts: Vec::new(),
        }
    }
}

impl Selection {
    pub fn new(doc: &Document, stamps: &Stamps, records: &[Arc<Record>], undo: bool) -> Self {
        let mut rows = BTreeMap::<String, Row>::new();
        let mut resources = Resources::default();
        let mut structural = Ids::new();
        let mut removing = Ids::new();
        let mut layouts = Ids::new();
        let mut ordered = BTreeMap::<List, Ids>::new();
        for r in records {
            resources.collect(r, undo);
            structural.extend(r.nodes.keys().cloned());
            for (id, node) in &r.nodes {
                if (if undo { &node.before } else { &node.after }).is_none() {
                    removing.insert(id.clone());
                }
                let row = rows.entry(id.clone()).or_default();
                row.before.get_or_insert(node.before.is_some());
                row.after = Some(node.after.is_some());
                for n in node.before.iter().chain(&node.after) {
                    for (slot, value) in slots(n) {
                        if node.before.is_some() {
                            row.set(slot, Some(value), None);
                        } else {
                            row.set(slot, None, Some(value));
                        }
                    }
                }
            }
            for cell in r.cells.iter().filter(|cell| cell.id != DOCUMENT) {
                let row = rows.entry(cell.id.clone()).or_default();
                row.before.get_or_insert(true);
                row.after = Some(true);
                if cell.slot == Slot::field("component") {
                    structural.insert(cell.id.clone());
                    if (if undo { &cell.before } else { &cell.after }) == &Some(json!(false)) {
                        removing.insert(cell.id.clone());
                    }
                }
                if cell.slot == Slot::field("layout") {
                    layouts.insert(cell.id.clone());
                }
                if !matches!(cell.slot, Slot::Parent | Slot::Index) {
                    row.set(cell.slot.clone(), cell.before.clone(), cell.after.clone());
                }
            }
            let placed = r.placed();
            let mut locations = BTreeMap::<&str, [Option<(&List, usize)>; 2]>::new();
            for order in &r.orders {
                if matches!(order.list, List::Document(_)) {
                    continue;
                }
                for (side, list) in [&order.before, &order.after].into_iter().enumerate() {
                    for (index, id) in list
                        .iter()
                        .enumerate()
                        .filter(|(_, id)| placed.contains(id.as_str()))
                    {
                        locations.entry(id).or_default()[side] = Some((&order.list, index));
                        ordered
                            .entry(order.list.clone())
                            .or_default()
                            .insert(id.clone());
                    }
                }
            }
            for (id, [old, new]) in locations {
                let row = rows.get_mut(id).unwrap();
                let parent = |(list, _): (&List, usize)| match list {
                    List::Layer(id) => json!(id),
                    List::Page(id) => json!({"page_id":id}),
                    List::Document(_) => unreachable!(),
                };
                row.set(Slot::Parent, old.map(parent), new.map(parent));
                row.set(
                    Slot::Index,
                    old.map(|(_, i)| json!(i)),
                    new.map(|(_, i)| json!(i)),
                );
            }
        }
        let mut link = |a: &str, b: &str| {
            if a != b && rows.contains_key(a) && rows.contains_key(b) {
                rows.get_mut(a).unwrap().requires.insert(b.into());
                rows.get_mut(b).unwrap().requires.insert(a.into());
            }
        };
        for (list, children) in ordered {
            match list {
                List::Layer(parent)
                    if structural.contains(&parent) || layouts.contains(&parent) =>
                {
                    for child in children {
                        link(&parent, &child);
                    }
                }
                List::Page(page) => resources.page(&page, children, &mut link),
                _ => {}
            }
        }
        let tree = parents(doc);
        let mut inputs = BTreeMap::<_, Ids>::new();
        for r in records {
            let after_parents: BTreeMap<_, _> = r
                .orders
                .iter()
                .filter_map(|order| match &order.list {
                    List::Layer(parent) => Some(
                        order
                            .after
                            .iter()
                            .map(move |id| (id.as_str(), parent.as_str())),
                    ),
                    _ => None,
                })
                .flatten()
                .collect();
            for cell in &r.cells {
                if cell.id == DOCUMENT
                    || !matches!(&cell.slot, Slot::Field(field) if is_position(field))
                {
                    continue;
                }
                let id = &cell.id;
                let parent = after_parents
                    .get(id.as_str())
                    .copied()
                    .or_else(|| tree.get(id.as_str()).copied().flatten());
                if let Some(parent) = parent {
                    if layouts.contains(parent) || structural.contains(parent) {
                        link(id, parent);
                    }
                    inputs
                        .entry((r.revision, parent.into(), Slot::field("layout")))
                        .or_default()
                        .insert(id.clone());
                }
            }
            let placed = r.placed();
            for (child, parent) in after_parents {
                if placed.contains(child) {
                    for field in ["kind", "layout", "node"] {
                        inputs
                            .entry((r.revision, parent.into(), Slot::field(field)))
                            .or_default()
                            .insert(child.into());
                    }
                }
            }
        }
        resources.connect(&structural, &removing, &mut rows);
        for id in rows.keys().cloned().collect::<Vec<_>>() {
            if let Some(master) = doc.nodes.get(&id).and_then(|node| node.master.as_ref())
                && let Some(component) = rows.get(master)
                && ["width", "height", "width_mode", "height_mode"]
                    .iter()
                    .any(|field| {
                        let slot = Slot::field(field);
                        component.fields.contains_key(&slot) && rows[&id].fields.contains_key(&slot)
                    })
            {
                rows.get_mut(master).unwrap().requires.insert(id.clone());
                rows.get_mut(&id).unwrap().requires.insert(master.clone());
            }
        }
        let mut layers: BTreeMap<_, _> = rows
            .into_iter()
            .map(|(id, row)| {
                let mut layer = row.finish(doc, &id);
                layer.shared = resources.for_layer(&id);
                (id, layer)
            })
            .collect();
        let mut staged = None;
        let mut scratch = (records.len() > 1).then(|| stamps.for_replay());
        let direction = if undo {
            Direction::Undo
        } else {
            Direction::Redo
        };
        for index in 0..records.len() {
            let r = &records[if undo {
                records.len() - 1 - index
            } else {
                index
            }];
            let current = staged.as_ref().unwrap_or(doc);
            let origins = scratch.as_ref().unwrap_or(stamps);
            for conflict in r.dependents(current, origins, direction) {
                let mut ids = resources.conflicted(doc, &conflict);
                if r.nodes.contains_key(&conflict.id)
                    || r.cells.iter().any(|cell| {
                        cell.id == conflict.id
                            && (conflict.field == "node" || cell.slot.label() == conflict.field)
                    })
                {
                    ids.insert(conflict.id.clone());
                }
                if let Some(children) = inputs.get(&(
                    r.revision,
                    conflict.id.clone(),
                    Slot::field(&conflict.field),
                )) {
                    ids.extend(children.iter().cloned());
                }
                for id in ids {
                    if let Some(row) = layers.get_mut(&id) {
                        row.conflicts.push(conflict.clone());
                    }
                }
            }
            // Only simulate earlier task members for listing. Commit always uses checked replay.
            if index + 1 < records.len() {
                let Ok(next) = r.effect(current, direction) else {
                    break;
                };
                staged = Some(next);
                r.stamp(scratch.as_mut().unwrap(), direction, doc.revision + 1);
            }
        }
        Self {
            layers,
            resources,
            inputs,
        }
    }

    pub fn expand(&self, layers: &[String]) -> Option<Ids> {
        if layers.is_empty() {
            return None;
        }
        let mut ids = Ids::new();
        let mut stack = layers.iter().collect::<Vec<_>>();
        while let Some(id) = stack.pop() {
            if ids.insert(id.clone()) {
                stack.extend(&self.layers.get(id)?.dependencies);
            }
        }
        Some(ids)
    }
}

impl Record {
    /// A draft can be reviewed again after another editor changed the destination.
    pub(crate) fn proposal_inputs(&mut self, stamps: &Stamps) {
        let placed = self.placed();
        let mut extra = BTreeSet::new();
        for order in &self.orders {
            let List::Layer(parent) = &order.list else {
                continue;
            };
            if self.nodes.contains_key(parent)
                || !order.after.iter().any(|id| placed.contains(id.as_str()))
            {
                continue;
            }
            for field in ["kind", "layout"] {
                let slot = Slot::field(field);
                if !self
                    .cells
                    .iter()
                    .any(|cell| cell.id == *parent && cell.slot == slot)
                {
                    extra.insert((parent.clone(), slot.clone(), stamps.origin(parent, &slot)));
                }
            }
        }
        self.inputs.extend(extra);
    }

    pub(crate) fn subset(&self, selection: &Selection, ids: &Ids, moved: &mut Moved) -> Record {
        let mut record = self.clone();
        let all = ids.len() == selection.layers.len();
        if !all {
            record.nodes.retain(|id, _| ids.contains(id));
            record.cells.retain(|cell| {
                if cell.id != DOCUMENT {
                    return ids.contains(&cell.id);
                }
                Resource::of(&cell.slot).is_some_and(|key| selection.resources.include(&key, ids))
            });
            record.assets.retain(|change| {
                selection
                    .resources
                    .include(&Resource::Asset(change.id.clone()), ids)
            });
            record.inputs.retain(|(id, slot, _)| {
                if let Some(children) =
                    selection
                        .inputs
                        .get(&(self.revision, id.clone(), slot.clone()))
                {
                    return !children.is_disjoint(ids);
                }
                ids.contains(id)
            });
            let placed: Ids = record.placed().into_iter().map(str::to_owned).collect();
            record.orders.retain(|order| match &order.list {
                List::Document(name) => record
                    .cells
                    .iter()
                    .any(|cell| matches!(&cell.slot, Slot::Place { list, .. } if list == name)),
                _ => order
                    .before
                    .iter()
                    .chain(&order.after)
                    .any(|id| placed.contains(id)),
            });
        }
        for cell in &record.cells {
            match &cell.slot {
                Slot::Index => {
                    moved.layers.insert(cell.id.clone());
                }
                Slot::Place { list, key } if list == PAGES => {
                    moved.pages.insert(key.clone());
                }
                _ => {}
            }
        }
        record
    }
}
