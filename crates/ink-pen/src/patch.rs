use ink_model::{Node, Patch, SECTIONS};
use serde_json::Value;

/// Properties an override cannot change.
const FIXED: [&str; 7] = [
    "id",
    "page_id",
    "children",
    "master",
    "component",
    "overrides",
    "kind",
];

/// What turns `base` into `node`, as an override that leaves equal settings inherited.
pub fn difference(base: &Node, node: &Node) -> Result<Patch, String> {
    let object = |node| match serde_json::to_value(node) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err("A layer could not be compared"),
    };
    let (base, mut node) = (object(base)?, object(node)?);
    // Empty lists are omitted on disk, but must be explicit to clear inherited settings.
    if base.contains_key("export_settings") && !node.contains_key("export_settings") {
        node.insert("export_settings".into(), Value::Array(vec![]));
    }
    if base["typography"].get("spans").is_some()
        && let Some(typography) = node.get_mut("typography").and_then(Value::as_object_mut)
        && !typography.contains_key("spans")
    {
        typography.insert("spans".into(), Value::Array(vec![]));
    }
    let mut out = Patch::new();
    for (key, value) in node {
        let old = base.get(&key);
        if FIXED.contains(&key.as_str()) || old == Some(&value) {
            continue;
        }
        let section = SECTIONS.contains(&key.as_str());
        match (old.and_then(Value::as_object), value) {
            (Some(old), Value::Object(new)) if section => {
                let mut changed = Patch::new();
                for (part, value) in new {
                    if old.get(&part) == Some(&value) {
                        continue;
                    }
                    let value = if key == "design" {
                        entries(old.get(&part), value)
                    } else {
                        value
                    };
                    changed.insert(part, value);
                }
                out.insert(key, changed.into());
            }
            (_, value) => {
                out.insert(key, value);
            }
        }
    }
    Ok(out)
}

/// The entries of a map that differ, with null for the ones that are gone.
fn entries(old: Option<&Value>, new: Value) -> Value {
    let (Some(old), Value::Object(new)) = (old.and_then(Value::as_object), &new) else {
        return new;
    };
    let mut out: Patch = new
        .iter()
        .filter(|(key, value)| old.get(*key) != Some(value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    for key in old.keys().filter(|key| !new.contains_key(*key)) {
        out.insert(key.clone(), Value::Null);
    }
    out.into()
}
