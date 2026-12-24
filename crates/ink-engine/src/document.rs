use std::collections::BTreeMap;

use ink_model::Document;
use serde_json::{Map, Value, json};

use crate::stamps::Slot;

const DESIGN: &str = "design";

/// The document's own properties, split into the units that can conflict.
///
/// Lists and maps are split into entries, so work on two comments or two variables commutes.
#[derive(Default)]
pub struct Parts {
    pub values: BTreeMap<Slot, Value>,
    /// Entries of each ordered list.
    pub lists: BTreeMap<String, Vec<String>>,
}

pub fn differ(before: &Document, after: &Document) -> bool {
    before.name != after.name
        || before.pages != after.pages
        || before.slides != after.slides
        || before.comments != after.comments
        || before.fonts != after.fonts
        || before.design != after.design
}

impl Parts {
    pub fn read(doc: &Document) -> Self {
        let mut parts = Self::default();
        for (name, value) in [
            ("name", json!(doc.name)),
            ("pages", json!(doc.pages)),
            ("slides", json!(doc.slides)),
            ("comments", json!(doc.comments)),
            ("fonts", json!(doc.fonts)),
        ] {
            parts.add(name.into(), value);
        }
        if let Value::Object(sections) = json!(doc.design) {
            for (name, value) in sections {
                parts.add(format!("{DESIGN}.{name}"), value);
            }
        }
        parts
    }

    fn add(&mut self, name: String, value: Value) {
        match value {
            Value::Array(items) => {
                let Some(keys) = items.iter().map(key).collect::<Option<Vec<_>>>() else {
                    self.values.insert(Slot::Field(name), Value::Array(items));
                    return;
                };
                for (key, item) in keys.iter().zip(items) {
                    self.entry(&name, key, item);
                }
                self.lists.insert(name, keys);
            }
            Value::Object(entries) => {
                for (key, item) in entries {
                    self.entry(&name, &key, item);
                }
            }
            value => {
                self.values.insert(Slot::Field(name), value);
            }
        }
    }

    fn entry(&mut self, list: &str, key: &str, value: Value) {
        let (list, key) = (list.to_owned(), key.to_owned());
        self.values.insert(
            Slot::Entry {
                list: list.clone(),
                key: key.clone(),
            },
            json!(true),
        );
        self.values.insert(Slot::Content { list, key }, value);
    }

    pub fn write(mut self, doc: &mut Document) -> Result<(), serde_json::Error> {
        let mut fields = Map::new();
        for (list, keys) in std::mem::take(&mut self.lists) {
            let items = keys
                .into_iter()
                .filter_map(|key| {
                    self.values.remove(&Slot::Content {
                        list: list.clone(),
                        key,
                    })
                })
                .collect();
            fields.insert(list, Value::Array(items));
        }
        for (slot, value) in self.values {
            match slot {
                Slot::Field(name) => {
                    fields.insert(name, value);
                }
                Slot::Content { list, key } => {
                    let map = fields.entry(list).or_insert_with(|| json!({}));
                    if let Value::Object(map) = map {
                        map.insert(key, value);
                    }
                }
                _ => {}
            }
        }
        let design: Map<_, _> = fields
            .iter()
            .filter_map(|(name, value)| {
                let section = name.strip_prefix(DESIGN)?.strip_prefix('.')?;
                Some((section.to_owned(), value.clone()))
            })
            .collect();
        let mut take = |name: &str| fields.remove(name).unwrap_or_default();
        doc.name = serde_json::from_value(take("name"))?;
        doc.pages = serde_json::from_value(take("pages"))?;
        doc.slides = serde_json::from_value(take("slides"))?;
        doc.comments = serde_json::from_value(take("comments"))?;
        doc.fonts = serde_json::from_value(take("fonts"))?;
        doc.design = serde_json::from_value(Value::Object(design))?;
        Ok(())
    }
}

/// What identifies an item of a list across edits.
fn key(item: &Value) -> Option<String> {
    if let Some(text) = item.as_str().or_else(|| item.get("id")?.as_str()) {
        return Some(text.into());
    }
    // Every face of a font collection names the same file.
    let (asset, index) = (item.get("asset")?.as_str()?, item.get("index")?);
    Some(format!("{asset}#{index}"))
}
