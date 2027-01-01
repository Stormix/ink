use std::collections::{HashMap, VecDeque};

use crate::{Owner, Presence};

pub const SESSION_SLOTS: usize = 6;
/// Version of the mapping from historical slots to color pairs.
pub const ACTIVITY_PALETTE: u8 = 1;

pub fn fallback_slot(session: &str) -> usize {
    let hash = session.bytes().fold(2166136261u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16777619)
    });
    hash as usize % SESSION_SLOTS
}

#[derive(Default)]
pub(super) struct Slots {
    active: HashMap<String, usize>,
    // History keeps showing edits of a CLI that disconnected.
    recent: VecDeque<(String, usize)>,
}

impl Slots {
    pub fn present(&mut self, person: &Presence) {
        if person.human {
            self.active.remove(&person.session);
            self.recent
                .retain(|(session, _)| session != &person.session);
        } else if !self.active.contains_key(&person.session) {
            let slot = (0..SESSION_SLOTS)
                .find(|index| !self.active.values().any(|slot| slot == index))
                .unwrap_or_else(|| fallback_slot(&person.session));
            self.active.insert(person.session.clone(), slot);
        }
    }

    pub fn disconnect(&mut self, id: &str) {
        if let Some(pair) = self.active.remove_entry(id) {
            self.recent.push_front(pair);
            self.recent.truncate(64);
        }
    }

    pub fn get(&self, id: &str) -> Option<usize> {
        self.active.get(id).copied().or_else(|| {
            self.recent
                .iter()
                .find(|(session, _)| session == id)
                .map(|(_, slot)| *slot)
        })
    }
}

impl Owner {
    /// The agent's color in this design, including recently disconnected sessions.
    pub fn session_slot(&self, session: &str) -> Option<usize> {
        self.live.lock().slots.get(session)
    }
}
