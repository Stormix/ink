//! Follow references in recorded values. Names are scoped by collection so a
//! variable, a style, a layer and an image can all have the same ID.

use super::*;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Resource {
    Entry(String, String),
    Asset(String),
    Font(String),
    Layer(String),
}

impl Resource {
    pub fn of(slot: &Slot) -> Option<Self> {
        match slot {
            Slot::Entry { list, key } | Slot::Content { list, key } | Slot::Place { list, key } => {
                Some(Self::Entry(list.clone(), key.clone()))
            }
            _ => None,
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Entry(list, key) => format!("{list}.{key}"),
            Self::Asset(id) => format!("asset.{id}"),
            Self::Layer(id) | Self::Font(id) => id.clone(),
        }
    }
}

type Links = BTreeSet<Resource>;

#[derive(Default)]
pub(super) struct Resources {
    links: BTreeMap<Resource, Links>,
    users: BTreeMap<Resource, Ids>,
    /// A removal may only follow a selection that includes every user.
    removing: Links,
}

impl Resources {
    pub fn collect(&mut self, r: &Record, undo: bool) {
        for (id, change) in &r.nodes {
            let links = self.links.entry(Resource::Layer(id.clone())).or_default();
            for node in change.before.iter().chain(&change.after) {
                for (slot, value) in slots(node) {
                    read(&slot, &value, links);
                }
                links.extend(node.images().map(|asset| Resource::Asset(asset.into())));
                links.extend(node.links().into_iter().map(|(_, id)| Resource::Layer(id)));
            }
        }
        for cell in &r.cells {
            if cell.id != DOCUMENT {
                let links = self
                    .links
                    .entry(Resource::Layer(cell.id.clone()))
                    .or_default();
                for value in cell.before.iter().chain(&cell.after) {
                    read(&cell.slot, value, links);
                }
                continue;
            }
            let Slot::Content { list, key } = &cell.slot else {
                continue;
            };
            let entry = Resource::Entry(list.clone(), key.clone());
            self.users.entry(entry.clone()).or_default();
            if (if undo { &cell.before } else { &cell.after }).is_none() {
                self.removing.insert(entry.clone());
            }
            for value in cell.before.iter().chain(&cell.after) {
                if list == "fonts"
                    && let Some(name) = value["family"].as_str()
                {
                    self.links
                        .entry(Resource::Font(name.into()))
                        .or_default()
                        .insert(entry.clone());
                }
                if list == "design.families"
                    && let Some(variants) = value["variants"].as_object()
                {
                    for id in variants.keys() {
                        self.links
                            .entry(Resource::Layer(id.clone()))
                            .or_default()
                            .insert(entry.clone());
                        self.links
                            .entry(entry.clone())
                            .or_default()
                            .insert(Resource::Layer(id.clone()));
                    }
                }
                if list == "slides" {
                    self.links
                        .entry(Resource::Layer(key.clone()))
                        .or_default()
                        .insert(entry.clone());
                }
                references("", value, self.links.entry(entry.clone()).or_default());
            }
        }
        for asset in &r.assets {
            let key = Resource::Asset(asset.id.clone());
            self.users.entry(key.clone()).or_default();
            if (if undo { &asset.before } else { &asset.after }).is_none() {
                self.removing.insert(key);
            }
        }
    }

    pub fn page(&mut self, page: &str, children: Ids, link: &mut impl FnMut(&str, &str)) {
        let key = Resource::Entry(PAGES.into(), page.into());
        if let Some(users) = self.users.get_mut(&key) {
            if self.removing.contains(&key)
                && let Some(first) = children.first()
            {
                for child in &children {
                    link(first, child);
                }
            }
            users.extend(children);
        }
    }

    pub fn connect(&mut self, structural: &Ids, removing: &Ids, rows: &mut BTreeMap<String, Row>) {
        for (source, edges) in &self.links {
            let Resource::Layer(id) = source else {
                continue;
            };
            let mut seen = BTreeSet::new();
            let mut stack: Vec<_> = edges.iter().collect();
            while let Some(edge) = stack.pop() {
                if !seen.insert(edge) {
                    continue;
                }
                if let Resource::Layer(target) = edge {
                    if target != id && structural.contains(target) && rows.contains_key(id) {
                        let (dependent, required) = if removing.contains(target) {
                            (target, id)
                        } else {
                            (id, target)
                        };
                        rows.get_mut(dependent)
                            .unwrap()
                            .requires
                            .insert(required.clone());
                    }
                    continue;
                }
                if let Some(users) = self.users.get_mut(edge) {
                    users.insert(id.clone());
                }
                if let Some(next) = self.links.get(edge) {
                    stack.extend(next);
                }
            }
        }
        self.links.clear();
    }

    pub fn for_layer(&self, id: &str) -> Vec<String> {
        self.users
            .iter()
            .filter(|(_, users)| users.contains(id))
            .map(|(key, _)| key.label())
            .collect()
    }

    pub fn conflicted(&self, doc: &Document, conflict: &Conflict) -> Ids {
        let mut ids = Ids::new();
        for (resource, users) in &self.users {
            let matches = match resource {
                Resource::Asset(id) => conflict.field == "asset" && conflict.id == *id,
                Resource::Entry(_, _) => {
                    conflict.id == doc.id && conflict.field == resource.label()
                }
                _ => false,
            };
            if matches {
                ids.extend(users.iter().cloned());
            }
        }
        ids
    }

    pub fn include(&self, key: &Resource, selected: &Ids) -> bool {
        self.users.get(key).is_some_and(|users| {
            !users.is_disjoint(selected)
                && (!self.removing.contains(key) || users.is_subset(selected))
        })
    }
}

fn read(slot: &Slot, value: &Value, out: &mut Links) {
    let field = match slot {
        Slot::Override { target, field } => {
            out.extend(target.split('/').map(|id| Resource::Layer(id.into())));
            field
        }
        Slot::Field(field) => field,
        _ => return,
    };
    if let Some(path) = field.strip_prefix("design.replacements.") {
        out.extend(path.split('/').map(|id| Resource::Layer(id.into())));
    }
    if let Some(axis) = field.strip_prefix("design.theme.") {
        out.insert(Resource::Entry("design.themes".into(), axis.into()));
    }
    let field = if field.starts_with("design.bindings.") {
        "bindings"
    } else if field.starts_with("design.styles.") {
        "styles"
    } else {
        field.as_str()
    };
    references(field, value, out);
}

fn references(field: &str, value: &Value, out: &mut Links) {
    match value {
        Value::String(name) => {
            let item = match field {
                "asset" | "mask_asset" | "mask" | "fallback" | "images" => {
                    Resource::Asset(name.clone())
                }
                "font_family" => Resource::Font(name.clone()),
                "master" | "to" | "suggestions" | "target" => Resource::Layer(name.clone()),
                "bindings" | "alias" => Resource::Entry("design.variables".into(), name.clone()),
                "styles" => Resource::Entry("design.styles".into(), name.clone()),
                "style" => Resource::Entry("design.motion_styles".into(), name.clone()),
                _ => return,
            };
            out.insert(item);
        }
        Value::Object(map) => {
            if matches!(field, "design.recipe" | "recipe")
                && let Some(id) = value["id"].as_str()
            {
                out.insert(Resource::Entry("design.recipes".into(), id.into()));
            }
            for (key, part) in map {
                if field == "theme" {
                    out.insert(Resource::Entry("design.themes".into(), key.clone()));
                }
                references(
                    if matches!(field, "bindings" | "styles") {
                        field
                    } else {
                        key
                    },
                    part,
                    out,
                );
            }
        }
        Value::Array(values) => {
            for part in values {
                references(field, part, out);
            }
        }
        _ => {}
    }
}
