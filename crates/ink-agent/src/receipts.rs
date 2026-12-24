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
type Slot = Arc<Mutex<Option<(u64, Value)>>>;

#[derive(Default)]
pub struct Receipts(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    slots: HashMap<Key, Slot>,
    order: VecDeque<Key>,
}

impl Receipts {
    /// Runs `work` unless this request already succeeded. A retry that arrives while the first
    /// attempt is running waits for it. Failures are not kept, because nothing happened.
    pub fn once(
        &self,
        session: &str,
        request_id: &str,
        method: &str,
        params: &Value,
        work: impl FnOnce() -> Result<Value, Fault>,
    ) -> Result<Value, Fault> {
        let mut hasher = DefaultHasher::new();
        (method, params.to_string()).hash(&mut hasher);
        let fingerprint = hasher.finish();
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
                kept.slots.entry(key).or_default().clone()
            }
        };
        let mut receipt = lock(&slot);
        match &*receipt {
            Some((known, value)) if *known == fingerprint => Ok(value.clone()),
            Some(_) => Err(Fault::new(
                "request_id_reused",
                format!(
                    "request_id '{request_id}' was already used for a different request; use a new one"
                ),
            )),
            None => {
                let value = work()?;
                *receipt = Some((fingerprint, value.clone()));
                Ok(value)
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
