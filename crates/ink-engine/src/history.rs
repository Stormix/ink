//! A save can serialize these records after releasing the engine lock.

use std::{collections::VecDeque, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{Engine, HISTORY_LIMIT, record::Record, stamps::SavedStamps};

#[derive(Serialize, Deserialize)]
pub struct History {
    revision: u64,
    edits: VecDeque<Arc<Record>>,
    stamps: SavedStamps,
}

impl Engine {
    pub fn save_history(&self) -> Option<History> {
        (!self.history.is_empty()).then(|| History {
            revision: self.doc.revision,
            edits: self.history.clone(),
            stamps: self.stamps.save(),
        })
    }

    /// Only a freshly opened engine can accept a history. Request IDs and the
    /// change feed belong to the new session.
    pub fn restore_history(&mut self, history: History) -> bool {
        if self.doc.revision != history.revision
            || !self.history.is_empty()
            || !self.requests.is_empty()
            || history.edits.len() > HISTORY_LIMIT
        {
            return false;
        }
        let mut previous = 0;
        for edit in &history.edits {
            if edit.revision <= previous
                || edit.revision > history.revision
                || edit.author.is_empty()
                || edit.is_empty()
                || edit.undone.as_ref().is_some_and(|(at, by)| {
                    *at <= edit.revision || *at > history.revision || by.is_empty()
                })
            {
                return false;
            }
            previous = edit.revision;
        }
        let Some(stamps) = history.stamps.restore(history.revision) else {
            return false;
        };
        self.stamps = stamps;
        self.history = history.edits;
        true
    }
}

// JSON object keys cannot represent structured slots.
pub(crate) mod origins {
    use crate::stamps::{Origins, Slot};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(map: &Origins, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(map)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Origins, D::Error> {
        Ok(Vec::<(Slot, u64)>::deserialize(d)?.into_iter().collect())
    }
}

// A field explicitly set to null must survive separately from a missing field.
pub(crate) mod value {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::Value;

    pub fn serialize<S: Serializer>(value: &Option<Value>, s: S) -> Result<S::Ok, S::Error> {
        value.as_ref().map(|v| (v,)).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
        Ok(Option::<(Value,)>::deserialize(d)?.map(|(v,)| v))
    }
}
