use ink_engine::{ChangeSet, LayerChange, LayerKind};
use std::collections::{BTreeMap, BTreeSet};

/// Conflict propagation follows dependencies backwards.
#[derive(Default)]
pub struct Selection {
    pub selected: BTreeSet<String>,
    pub blocked: BTreeSet<String>,
    pub replacements: BTreeMap<String, String>,
    pub replaced: BTreeSet<String>,
    requires: BTreeMap<String, Vec<String>>,
    dependents: BTreeMap<String, Vec<String>>,
}

impl Selection {
    pub fn new(set: &ChangeSet, previous: Option<&Self>) -> Self {
        let mut result = Self::default();
        let live = set.reversing();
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
            if previous.map_or(!live, |old| old.selected.contains(&row.id)) {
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
        if live {
            result.pair_replacements(set);
        }
        result
    }

    fn pair_replacements(&mut self, set: &ChangeSet) {
        fn location(layer: &LayerChange) -> Option<(&str, String, u64)> {
            let value = |name| {
                let p = layer.properties.iter().find(|p| p.field == name)?;
                p.after.as_ref().or(p.before.as_ref())
            };
            Some((
                &layer.name,
                value("parent")?.to_string(),
                value("index")?.as_u64()?,
            ))
        }
        let mut removed = BTreeMap::new();
        for row in set.layers().filter(|l| l.kind == LayerKind::Removed) {
            if let Some(key) = location(row) {
                removed.insert(key, &row.id);
            }
        }
        for row in set.layers().filter(|l| l.kind == LayerKind::Created) {
            let Some(old) = location(row).and_then(|key| removed.remove(&key)) else {
                continue;
            };
            let new = &row.id;
            if self.blocked.contains(old)
                || self.blocked.contains(new)
                || self.checked(old) != self.checked(new)
            {
                continue;
            }
            self.replacements.insert(new.clone(), old.clone());
            self.replaced.insert(old.clone());
            for (a, b) in [(old, new), (new, old)] {
                self.requires.entry(a.clone()).or_default().push(b.clone());
                self.dependents
                    .entry(a.clone())
                    .or_default()
                    .push(b.clone());
            }
        }
    }

    pub fn count(&self) -> usize {
        self.selected.difference(&self.replaced).count()
    }

    pub fn checked(&self, id: &str) -> bool {
        self.selected.contains(id)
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
