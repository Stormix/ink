//! Results of finished requests, so a retry returns the first result instead of acting twice.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use crate::wire::Fault;

const KEPT: usize = 1024;

/// The session and the request id it chose.
type Key = (String, String);
type Slot = Arc<Mutex<Attempt>>;

struct Attempt {
    generation: Option<uuid::Uuid>,
    result: Option<(u64, Value)>,
}

#[derive(Default)]
pub struct Receipts(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    slots: HashMap<Key, Slot>,
    order: VecDeque<Key>,
}

impl Receipts {
    /// Runs `work` unless this request already succeeded. A retry that arrives while the first
    /// attempt is running waits for it. Unfinished scripts can span several tool calls,
    /// but a retry must never borrow a later grant.
    pub fn once(
        &self,
        session: &str,
        request_id: &str,
        method: &str,
        params: &Value,
        permit: Option<&ink_owner::EditPermit>,
        work: impl FnOnce() -> Result<Value, Fault>,
    ) -> Result<Value, Fault> {
        let mut hasher = DefaultHasher::new();
        (method, params.to_string()).hash(&mut hasher);
        let fingerprint = hasher.finish();
        let generation = permit.map(ink_owner::EditPermit::generation);
        let slot = {
            let key = (session.to_owned(), request_id.to_owned());
            let mut kept = lock(&self.0);
            if let Some(slot) = kept.slots.get(&key) {
                slot.clone()
            } else {
                if kept.order.len() >= KEPT
                    && let Some(oldest) = kept.order.pop_front()
                {
                    kept.slots.remove(&oldest);
                }
                kept.order.push_back(key.clone());
                let slot = Arc::new(Mutex::new(Attempt {
                    generation,
                    result: None,
                }));
                kept.slots.insert(key, slot.clone());
                slot
            }
        };
        let mut receipt = lock(&slot);
        match &receipt.result {
            Some((known, value)) if *known == fingerprint => Ok(value.clone()),
            Some(_) => Err(Fault::new(
                "request_id_reused",
                format!(
                    "request_id '{request_id}' was already used for a different request; use a new one"
                ),
            )),
            None if receipt.generation != generation => Err(Fault::new(
                "not_allowed",
                "Access changed during this request. Check the document and use a new request ID.",
            )),
            None => {
                let value = work()?;
                receipt.result = Some((fingerprint, value.clone()));
                Ok(value)
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
