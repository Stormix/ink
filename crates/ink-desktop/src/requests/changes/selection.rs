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
    /// A part is a shortcut for the same layer checkboxes. Keep the engine's
    /// directional dependencies intact when the designer opens a part.
    pub fn parts(&self, set: &ChangeSet) -> Vec<Vec<String>> {
        let mut edits = std::collections::HashMap::new();
        let mut links = BTreeMap::<&str, Vec<&str>>::new();
        for row in set.layers() {
            let id = row.id.as_str();
            if self.blocked.contains(id) {
                continue;
            }
            for other in &row.dependencies {
                links.entry(id).or_default().push(other);
                links.entry(other).or_default().push(id);
            }
            if row.kind == LayerKind::Changed
                && row.dependencies.is_empty()
                && !self.dependents.contains_key(id)
                && !row.properties.is_empty()
                && !row
                    .properties
                    .iter()
                    .any(|p| matches!(p.field.as_str(), "parent" | "index"))
            {
                let values: Vec<_> = row
                    .properties
                    .iter()
                    .map(|p| (&p.field, &p.before, &p.after))
                    .collect();
                if let Some(other) = edits.insert(values, id) {
                    links.entry(id).or_default().push(other);
                    links.entry(other).or_default().push(id);
                }
            }
        }
        let mut seen = BTreeSet::new();
        let mut parts = Vec::new();
        for layer in set.layers() {
            if seen.contains(layer.id.as_str()) {
                continue;
            }
            let mut queue = vec![layer.id.as_str()];
            let mut part = Vec::new();
            while let Some(id) = queue.pop() {
                if seen.insert(id) {
                    part.push(id.to_owned());
                    queue.extend(links.remove(id).unwrap_or_default());
                }
            }
            parts.push(part);
        }
        parts
    }

    pub fn toggle_part(&mut self, ids: &[String]) -> bool {
        if ids.is_empty()
            || ids
                .iter()
                .any(|id| self.blocked.contains(id) || !self.requires.contains_key(id))
        {
            return false;
        }
        let remove = ids.iter().all(|id| self.checked(id));
        for id in ids {
            if self.checked(id) == remove {
                self.toggle(id);
            }
        }
        true
    }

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
