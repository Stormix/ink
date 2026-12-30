use super::*;
use crate::stamps::OrderChange as LoggedOrder;

impl Record {
    /// A valid snapshot may still have an order or property that selective replay
    /// cannot express. Prove both directions before changing any live stamps.
    pub(crate) fn reversible(&self, before: &Document, after: &Document, stamps: &Stamps) -> bool {
        let mut stamps = stamps.for_replay();
        self.stamp(&mut stamps, Direction::Redo, self.revision);
        for (start, expected, direction) in [
            (after, before, Direction::Undo),
            (before, after, Direction::Redo),
        ] {
            let Ok(mut result) = self.replay(start, &stamps, direction) else {
                return false;
            };
            result.revision = expected.revision;
            result.version = result.file_version();
            if &result != expected {
                return false;
            }
            self.stamp(&mut stamps, direction, self.revision);
        }
        true
    }

    /// A selective undo can move a later sibling relative to the original neighbours.
    /// Only the list immediately before that replay tells us where it really was.
    pub(crate) fn rewind(
        &self,
        doc: &mut Document,
        direction: Direction,
        logged: &mut &[Arc<LoggedOrder>],
    ) -> Option<()> {
        let original = self.revision == doc.revision;
        let mut orders = BTreeMap::new();
        for change in self.orders.iter().rev() {
            let ids = if original {
                if members(doc, &change.list).unwrap_or_default() != change.after {
                    return None;
                }
                &change.before
            } else {
                let (last, rest) = logged.split_last()?;
                if last.revision != doc.revision || last.list != change.list {
                    return None;
                }
                *logged = rest;
                &last.before
            };
            orders.insert(&change.list, ids);
        }
        let undo = direction == Direction::Undo;
        if !self.matches_values(doc, undo) {
            return None;
        }
        self.apply_in_place(doc, direction, |doc, parts| {
            let mut parts = parts;
            for (list, ids) in orders {
                if let List::Document(name) = list {
                    if let Some(parts) = parts.as_deref_mut() {
                        parts.lists.insert(name.clone(), ids.clone());
                    }
                } else {
                    set_members(doc, list, ids.clone());
                }
            }
        })?;
        self.matches_values(doc, !undo).then_some(())
    }

    pub(crate) fn matches_values(&self, doc: &Document, after: bool) -> bool {
        for (id, change) in &self.nodes {
            let expected = if after { &change.after } else { &change.before };
            let actual = doc.nodes.get(id).map(|node| Node {
                children: Vec::new(),
                ..node.clone()
            });
            if &actual != expected {
                return false;
            }
        }
        for change in &self.assets {
            let expected = if after { &change.after } else { &change.before };
            if doc.assets.get(&change.id) != expected.as_ref() {
                return false;
            }
        }
        let mut values = BTreeMap::new();
        for cell in &self.cells {
            if matches!(cell.slot, Slot::Place { .. } | Slot::Parent | Slot::Index) {
                continue;
            }
            let fields = values.entry(&cell.id).or_insert_with(|| {
                if cell.id == DOCUMENT {
                    Parts::read(doc).values
                } else {
                    doc.nodes.get(&cell.id).map(slots).unwrap_or_default()
                }
            });
            let expected = if after { &cell.after } else { &cell.before };
            if fields.get(&cell.slot) != expected.as_ref() {
                return false;
            }
        }
        true
    }
}
