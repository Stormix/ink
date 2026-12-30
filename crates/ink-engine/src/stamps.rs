use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::lists::{List, PAGES};

/// Stands in for the document where stamps and cells name a layer. No layer ID is empty.
pub const DOCUMENT: &str = "";

/// The smallest unit that can conflict. Edits to different slots of one node commute.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Slot {
    /// The node's existence.
    Node,
    /// Which list the node belongs to.
    Parent,
    /// Its explicitly chosen place among siblings.
    Index,
    /// A property, or one part of a section such as `typography.line_height`.
    Field(String),
    Override {
        target: String,
        field: String,
    },
    /// The existence of a page, slide, comment, font, variable or other named entry of the
    /// document.
    Entry {
        list: String,
        key: String,
    },
    /// What the entry holds.
    Content {
        list: String,
        key: String,
    },
    /// Its explicitly chosen place in the list.
    Place {
        list: String,
        key: String,
    },
}

impl Slot {
    pub fn field(name: &str) -> Self {
        Self::Field(name.into())
    }

    pub fn page(id: &str) -> Self {
        Self::Entry {
            list: PAGES.into(),
            key: id.into(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Node => "node".into(),
            Self::Parent => "parent".into(),
            Self::Index => "index".into(),
            Self::Field(name) => name.clone(),
            Self::Override { target, field } => format!("overrides.{target}.{field}"),
            Self::Entry { list, key } | Self::Content { list, key } => format!("{list}.{key}"),
            Self::Place { list, key } => format!("{list}.{key}.index"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Stamp {
    /// Revision that last touched the slot, including undo and redo.
    pub changed: u64,
    /// Revision of the edit whose value the slot now holds. Undo restores the earlier origin, so
    /// a chain of undos can keep going while a value someone else wrote is never mistaken for ours.
    pub origin: u64,
}

pub type Origins = BTreeMap<Slot, u64>;

#[derive(Clone)]
pub(crate) struct OrderChange {
    pub revision: u64,
    pub list: List,
    pub before: Vec<String>,
}

const ORDER_LIMIT: usize = 8192;

#[derive(Clone, Default)]
pub struct Stamps {
    nodes: HashMap<String, BTreeMap<Slot, Stamp>>,
    assets: HashMap<String, Stamp>,
    pub(crate) orders: Vec<Arc<OrderChange>>,
    /// Lists from before this revision are no longer known.
    order_floor: u64,
}

// Pending reads cannot cross a restart, so their order log stays in memory.
#[derive(Serialize, Deserialize)]
pub(crate) struct SavedStamps {
    nodes: HashMap<String, Vec<(Slot, Stamp)>>,
    assets: HashMap<String, Stamp>,
}

impl SavedStamps {
    pub fn restore(self, revision: u64) -> Option<Stamps> {
        let valid = |stamp: &Stamp| stamp.origin <= stamp.changed && stamp.changed <= revision;
        if !self.assets.values().all(valid)
            || !self.nodes.values().flatten().all(|(_, stamp)| valid(stamp))
        {
            return None;
        }
        Some(Stamps {
            nodes: self
                .nodes
                .into_iter()
                .map(|(id, slots)| (id, slots.into_iter().collect()))
                .collect(),
            assets: self.assets,
            ..Stamps::default()
        })
    }
}

impl Stamps {
    /// Record replay reads origins, never the command log of previous sibling lists.
    pub(crate) fn for_replay(&self) -> Self {
        Self {
            nodes: self.nodes.clone(),
            assets: self.assets.clone(),
            ..Self::default()
        }
    }

    pub fn save(&self) -> SavedStamps {
        SavedStamps {
            nodes: self
                .nodes
                .iter()
                .map(|(id, slots)| {
                    (
                        id.clone(),
                        slots
                            .iter()
                            .map(|(slot, stamp)| (slot.clone(), *stamp))
                            .collect(),
                    )
                })
                .collect(),
            assets: self.assets.clone(),
        }
    }

    pub fn changed(&self, id: &str, slot: &Slot) -> u64 {
        self.nodes
            .get(id)
            .and_then(|slots| slots.get(slot))
            .map_or(0, |stamp| stamp.changed)
    }

    /// The revision that last touched a slot, or created or removed the node around it. `None` when
    /// no retained edit touched it.
    pub fn latest(&self, id: &str, slot: &Slot) -> Option<u64> {
        let slots = self.nodes.get(id)?;
        let stamp = slots.get(slot).or_else(|| slots.get(&Slot::Node))?;
        Some(stamp.changed)
    }

    pub fn origin(&self, id: &str, slot: &Slot) -> u64 {
        let Some(slots) = self.nodes.get(id) else {
            return 0;
        };
        slots
            .get(slot)
            .or_else(|| slots.get(&Slot::Node))
            .map_or(0, |stamp| stamp.origin)
    }

    pub fn origins(&self, id: &str) -> Origins {
        self.nodes
            .get(id)
            .into_iter()
            .flatten()
            .map(|(slot, stamp)| (slot.clone(), stamp.origin))
            .collect()
    }

    pub fn changed_since(&self, id: &str, base: u64) -> impl Iterator<Item = &Slot> {
        self.nodes
            .get(id)
            .into_iter()
            .flatten()
            .filter(move |(_, stamp)| stamp.changed > base)
            .map(|(slot, _)| slot)
    }

    pub fn set(&mut self, id: &str, slot: Slot, stamp: Stamp) {
        self.nodes.entry(id.into()).or_default().insert(slot, stamp);
    }

    /// Replaces every stamp of a node that was just created, restored or removed.
    pub fn replace(&mut self, id: &str, origins: Origins, changed: u64) {
        let slots = origins
            .into_iter()
            .map(|(slot, origin)| (slot, Stamp { changed, origin }))
            .collect();
        self.nodes.insert(id.into(), slots);
    }

    pub fn asset(&self, id: &str) -> Stamp {
        self.assets.get(id).copied().unwrap_or_default()
    }

    pub fn set_asset(&mut self, id: &str, stamp: Stamp) {
        self.assets.insert(id.into(), stamp);
    }

    pub fn order_changed(&mut self, revision: u64, list: List, before: Vec<String>) {
        self.orders.push(Arc::new(OrderChange {
            revision,
            list,
            before,
        }));
        if self.orders.len() > ORDER_LIMIT {
            let dropped = self.orders.drain(..ORDER_LIMIT / 2).last();
            self.order_floor = dropped.map_or(0, |change| change.revision);
        }
    }

    pub fn order_changed_since(&self, list: &List, base: u64) -> bool {
        base < self.order_floor || self.order_at(list, base).is_some()
    }

    /// The list a client saw at `base`, or `None` when it has not changed since.
    pub fn order_at(&self, list: &List, base: u64) -> Option<&[String]> {
        let start = self
            .orders
            .partition_point(|change| change.revision <= base);
        self.orders[start..]
            .iter()
            .find(|change| change.list == *list)
            .map(|change| change.before.as_slice())
    }

    /// The revision that last rearranged a list.
    pub fn order_latest(&self, list: &List) -> Option<u64> {
        let mut orders = self.orders.iter().rev();
        orders
            .find(|change| change.list == *list)
            .map(|change| change.revision)
    }

    pub fn order_known(&self, base: u64) -> bool {
        base >= self.order_floor
    }
}
