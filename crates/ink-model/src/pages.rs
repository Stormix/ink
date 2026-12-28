use super::*;
use std::collections::BTreeSet;

pub const DEFAULT_PAGE: &str = "page-1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub name: String,
}

pub(crate) fn default_id() -> String {
    DEFAULT_PAGE.into()
}

pub(crate) fn initial() -> Vec<Page> {
    vec![Page {
        id: default_id(),
        name: "Page 1".into(),
    }]
}

impl Document {
    pub fn has_page(&self, id: &str) -> bool {
        self.pages.iter().any(|page| page.id == id)
    }

    pub fn page_of(&self, layer: &str) -> Option<&str> {
        let target = layer.split('/').next()?;
        let node = self.nodes.get(target)?;
        // Most callers ask about a frame on the page itself.
        if self.roots.iter().any(|root| root == target) {
            return Some(&node.page_id);
        }
        for root in &self.roots {
            let mut work = vec![root];
            let mut remaining = self.nodes.len();
            while let Some(id) = work.pop() {
                remaining = remaining.checked_sub(1)?;
                if id == target {
                    return Some(&self.nodes.get(root)?.page_id);
                }
                work.extend(&self.nodes.get(id)?.children);
            }
        }
        None
    }

    /// Project the render roots. Keep sources on other pages available for component expansion.
    pub fn page_view(&self, id: &str) -> Result<Self, String> {
        if !self.has_page(id) {
            return Err(format!("unknown page {id}"));
        }
        let mut view = self.clone();
        view.roots
            .retain(|root| self.nodes.get(root).is_some_and(|node| node.page_id == id));
        Ok(view)
    }

    fn layers_on(&self, page: &str) -> Result<BTreeSet<String>, String> {
        if !self.has_page(page) {
            return Err(format!("unknown page {page}"));
        }
        let mut ids = BTreeSet::new();
        let mut stack: Vec<_> = self
            .roots
            .iter()
            .filter(|root| {
                self.nodes
                    .get(*root)
                    .is_some_and(|node| node.page_id == page)
            })
            .collect();
        while let Some(id) = stack.pop() {
            if !ids.insert(id.clone()) {
                return Err(format!("duplicate layer {id}"));
            }
            stack.extend(
                &self
                    .nodes
                    .get(id)
                    .ok_or_else(|| format!("missing layer {id}"))?
                    .children,
            );
        }
        Ok(ids)
    }

    pub fn remove_page(&mut self, id: &str) -> Result<(), String> {
        if self.pages.len() == 1 {
            return Err("cannot delete the only page".into());
        }
        let layers = self.layers_on(id)?;
        self.pages.retain(|p| p.id != id);
        self.nodes.retain(|key, _| !layers.contains(key));
        self.roots.retain(|key| !layers.contains(key));
        self.slides.retain(|key| !layers.contains(key));
        self.comments.retain(|c| c.page_id != id);
        Ok(())
    }

    /// A page export gets its own identity. External masters travel on a separate
    /// dependency page so they do not appear alongside the artwork.
    pub fn export_page(&self, id: &str) -> Result<Self, String> {
        let mut doc = self.page_view(id)?;
        let mut keep = self.layers_on(id)?;
        doc.slides.retain(|layer| keep.contains(layer));
        let mut assets: BTreeSet<_> = doc.fonts.iter().map(|font| font.asset.as_str()).collect();
        let mut stack: Vec<_> = keep.iter().cloned().collect();
        let mut dependencies = BTreeSet::new();
        while let Some(key) = stack.pop() {
            let node = self
                .nodes
                .get(&key)
                .ok_or_else(|| format!("missing source {key}"))?;
            let mut embedded = vec![node];
            while let Some(part) = embedded.pop() {
                assets.extend(part.images());
                if let Some(source) = &part.master
                    && keep.insert(source.clone())
                {
                    dependencies.insert(source.clone());
                    stack.push(source.clone());
                }
                for source in part.pattern_layers() {
                    let source = source.split('/').next().unwrap_or_default().to_owned();
                    if self.nodes.contains_key(&source) && keep.insert(source.clone()) {
                        dependencies.insert(source.clone());
                        stack.push(source);
                    }
                }
                for replacement in part.design.replacements.values() {
                    embedded.extend(replacement.nodes.values());
                }
                // Variants it turns into while someone plays the page.
                for Target { to, wants, .. } in part.targets() {
                    if wants == Wants::Component
                        && self.is_component(&to)
                        && keep.insert(to.clone())
                    {
                        dependencies.insert(to.clone());
                        stack.push(to);
                    }
                }
            }
            for child in &node.children {
                if keep.insert(child.clone()) {
                    stack.push(child.clone());
                }
                dependencies.remove(child);
            }
        }
        doc.id = Uuid::new_v4().to_string();
        doc.revision = 0;
        doc.pages.retain(|page| page.id == id);
        doc.name = doc.pages[0].name.clone();
        doc.comments.retain(|c| c.page_id == id);
        doc.nodes.retain(|layer, _| keep.contains(layer));
        for node in doc.nodes.values_mut() {
            node.drop_links(&|_, target| keep.contains(target));
        }
        doc.design.families.retain(|_, family| {
            family.variants.retain(|layer, _| keep.contains(layer));
            !family.variants.is_empty()
        });
        // A page copy has independent masters. Refreshing a partial library would
        // bring unrelated pages back into the exported document.
        doc.design.libraries.clear();
        if !dependencies.is_empty() {
            let page = Page {
                id: Uuid::new_v4().to_string(),
                name: "Components".into(),
            };
            for layer in dependencies {
                if let Some(root) = doc.nodes.get_mut(&layer) {
                    root.page_id.clone_from(&page.id);
                    doc.roots.push(layer);
                }
            }
            doc.pages.push(page);
        }
        // Instance overrides may contain images absent from the source master.
        let expanded = doc.expanded()?;
        assets.extend(expanded.nodes.values().flat_map(Node::images));
        let posed = expanded.nodes.values().flat_map(Node::state_images);
        let posed: Vec<String> = posed.collect();
        assets.extend(posed.iter().map(String::as_str));
        let saved: Vec<_> = expanded.design.recipes.values().flat_map(Recipe::images).collect();
        assets.extend(saved.iter().map(String::as_str));
        doc.assets
            .retain(|asset, _| assets.contains(asset.as_str()));
        doc.validate()?;
        Ok(doc)
    }

    pub fn patch_metadata(&mut self, patch: &Patch) -> Result<(), String> {
        for (field, value) in patch {
            let invalid = |e| format!("invalid {field}: {e}");
            match field.as_str() {
                "name" => {
                    let name = value
                        .as_str()
                        .filter(|n| !n.trim().is_empty() && n.len() <= 4096)
                        .ok_or("a document needs a name")?;
                    self.name = name.to_owned();
                }
                "comments" => {
                    self.comments = serde_json::from_value(value.clone()).map_err(invalid)?
                }
                "slides" => self.slides = serde_json::from_value(value.clone()).map_err(invalid)?,
                "fonts" => self.fonts = serde_json::from_value(value.clone()).map_err(invalid)?,
                "design" => {
                    let current = serde_json::to_value(&self.design).map_err(invalid)?;
                    self.design = serde_json::from_value(design::merge_design(&current, value)?)
                        .map_err(invalid)?;
                }
                _ => return Err(format!("unknown document field {field}")),
            }
        }
        Ok(())
    }
}
