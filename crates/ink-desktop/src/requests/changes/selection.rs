use ink_engine::ChangeSet;
use std::collections::{BTreeMap, BTreeSet};

/// IDs always describe what the next commit would touch. In a live edit those
/// are the unchecked rows. Conflict propagation follows dependencies backwards.
#[derive(Default)]
pub struct Selection {
    pub selected: BTreeSet<String>,
    pub blocked: BTreeSet<String>,
    requires: BTreeMap<String, Vec<String>>,
    dependents: BTreeMap<String, Vec<String>>,
    reversing: bool,
}

impl Selection {
    pub fn new(set: &ChangeSet, previous: Option<&Self>) -> Self {
        let mut result = Self {
            reversing: set.reversing(),
            ..Self::default()
        };
        for row in set.layers() {
            result
                .requires
                .insert(row.id.clone(), row.dependencies.clone());
            for dependency in &row.dependencies {
                result
                    .dependents
                    .entry(dependency.clone())
                    .or_default()
                    .push(row.id.clone());
            }
            if !row.conflicts.is_empty() {
                result.blocked.insert(row.id.clone());
            }
            if previous.map_or(!result.reversing, |old| old.selected.contains(&row.id)) {
                result.selected.insert(row.id.clone());
            }
        }
        let mut queue: Vec<_> = result.blocked.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            for other in result.dependents.get(&id).into_iter().flatten() {
                if result.blocked.insert(other.clone()) {
                    queue.push(other.clone());
                }
            }
        }
        result.selected.retain(|id| !result.blocked.contains(id));
        result
    }

    pub fn checked(&self, id: &str) -> bool {
        self.selected.contains(id) != self.reversing
    }

    pub fn toggle(&mut self, id: &str) -> bool {
        if self.blocked.contains(id) || !self.requires.contains_key(id) {
            return false;
        }
        let add = !self.selected.contains(id);
        let edges = if add {
            &self.requires
        } else {
            &self.dependents
        };
        let mut queue = vec![id.to_string()];
        while let Some(next) = queue.pop() {
            let changed = if add {
                self.selected.insert(next.clone())
            } else {
                self.selected.remove(&next)
            };
            if changed && let Some(group) = edges.get(&next) {
                queue.extend(group.iter().cloned());
            }
        }
        true
    }

    pub fn ids(&self) -> Vec<String> {
        self.selected.iter().cloned().collect()
    }
}
