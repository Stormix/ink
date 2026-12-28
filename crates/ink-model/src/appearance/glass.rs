//! Settings of glass that are only stored when they do something.

use serde_json::{Value, json};
use std::sync::LazyLock;

pub(super) fn is_unset(value: &f32) -> bool {
    *value == 0.
}

/// The value of a setting that a serialized glass effect left out, so that variables can drive it.
pub(crate) fn unstored(owner: &Value, key: &str) -> Option<&'static Value> {
    static UNSET: LazyLock<Value> = LazyLock::new(|| json!(0.0));
    let is_missing = matches!(key, "color_split" | "light_spread")
        && owner.get("type").is_some_and(|kind| kind == "glass")
        && owner.get(key).is_none();
    is_missing.then(|| &*UNSET)
}
