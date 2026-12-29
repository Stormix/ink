use std::collections::BTreeSet;

use ink_model::{Document, Kind, Node};
use ink_scene::Item;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Only the digest leaves this collector. In particular, component definitions,
/// pattern sources and attached files are not portable layers or export grants.
pub(super) struct Dependencies<'a> {
    doc: &'a Document,
    hash: Sha256,
    images: BTreeSet<String>,
    families: BTreeSet<String>,
    patterns: BTreeSet<String>,
}

impl<'a> Dependencies<'a> {
    pub(super) fn new(doc: &'a Document) -> Self {
        Self {
            doc,
            hash: Sha256::new(),
            images: BTreeSet::new(),
            families: BTreeSet::new(),
            patterns: BTreeSet::new(),
        }
    }

    fn record(&mut self, value: impl Serialize) -> Result<(), String> {
        let bytes =
            serde_json::to_vec(&value).map_err(|_| "Could not record the frame’s dependencies.")?;
        self.hash.update((bytes.len() as u64).to_le_bytes());
        self.hash.update(bytes);
        Ok(())
    }

    pub(super) fn layer(&mut self, item: &Item) -> Result<(), String> {
        self.record((item.bounds, item.local, item.angle()))?;
        self.resolved(&item.node)
    }

    fn resolved(&mut self, node: &Node) -> Result<(), String> {
        self.record(node)?;
        let doc = self.doc;
        let system = &doc.design;
        if node.appearance.light.is_some() {
            self.record(system.light.as_ref())?;
        }
        for name in node.design.styles.values() {
            self.record(system.styles.get(name))?;
        }
        for link in node.design.shared_motion.values() {
            self.record((&link.style, system.motion_styles.get(&link.style)))?;
        }
        self.images.extend(node.images().map(str::to_owned));
        if node.kind == Kind::Text {
            self.families
                .extend(super::resources::family_names(node).map(str::to_lowercase));
        }
        self.patterns
            .extend(node.appearance.patterns().map(|p| p.layer.clone()));
        Ok(())
    }

    fn patterns(&mut self) -> Result<(), String> {
        let mut visited = BTreeSet::new();
        while let Some(path) = self.patterns.pop_first() {
            if !visited.insert(path.clone()) {
                continue;
            }
            let root = path.split('/').next().unwrap_or(&path);
            let Ok(expanded) = self.doc.expanded_roots(vec![root.to_owned()]) else {
                self.record(("missing pattern", path))?;
                continue;
            };
            let mut work = vec![&path];
            while let Some(id) = work.pop() {
                if let Some(node) = expanded.nodes.get(id) {
                    self.resolved(node)?;
                    work.extend(&node.children);
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(mut self, frame: &str) -> Result<String, String> {
        let doc = self.doc;
        self.record((&doc.id, frame))?;
        // Expansion replaces the master ID and can erase an override's source.
        // Keep the authored dependency graph separate from the resolved pixels.
        let mut seen = BTreeSet::new();
        let mut work = vec![frame.split('/').next().unwrap_or(frame)];
        while let Some(id) = work.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(node) = doc.nodes.get(id) else {
                continue;
            };
            self.record(node)?;
            work.extend(node.children.iter().map(String::as_str));
            work.extend(node.master.as_deref());
        }
        self.patterns()?;
        for face in &doc.fonts {
            if self.families.contains(&face.family.to_lowercase()) {
                self.record((
                    &face.family,
                    &face.asset,
                    face.index,
                    face.weight,
                    face.italic,
                ))?;
                self.images.insert(face.asset.clone());
            }
        }
        for id in std::mem::take(&mut self.images) {
            let asset = doc.assets.get(&id);
            self.record((id, asset.map(|a| (&a.mime, a.data.len()))))?;
            if let Some(asset) = asset {
                self.hash.update(asset.data.as_ref());
            }
        }
        Ok(format!("{:x}", self.hash.finalize()))
    }
}
