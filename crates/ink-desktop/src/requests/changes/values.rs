use ink_engine::{LayerChange, LayerKind, PropertyChange};
use serde_json::Value;

pub(super) fn field(name: &str) -> String {
    if let Some(property) = name.strip_prefix("design.bindings.") {
        return match property {
            "fill" => "Fill".into(),
            "stroke.color" => "Stroke color".into(),
            _ => field(&property.replace('.', " ")),
        };
    }
    match name {
        "rotation" => "Turn".into(),
        "opacity" => "Strength".into(),
        "font_size" => "Size".into(),
        "fill" | "fills" => "Paint".into(),
        _ => {
            let mut label = name.replace(['_', '.'], " ");
            if let Some(first) = label.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            label
        }
    }
}

pub(super) fn value(name: &str, data: Option<&Value>) -> String {
    let Some(data) = data else {
        return "None".into();
    };
    match data {
        Value::Null => "None".into(),
        Value::Bool(true) => "On".into(),
        Value::Bool(false) => "Off".into(),
        Value::String(s) if s.is_empty() => "Empty".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            let v = n.as_f64().unwrap_or_default();
            match name {
                "rotation" => format!("{v}°"),
                "opacity" => format!("{}%", (v * 100.).round()),
                _ => v.to_string(),
            }
        }
        Value::Object(o) if o.get("color").is_some_and(Value::is_string) && o.len() <= 2 => {
            value(name, o.get("color"))
        }
        Value::Object(o) => o
            .iter()
            .map(|(key, v)| format!("{} {}", field(key), value(key, Some(v))))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(a) => a
            .iter()
            .map(|v| value(name, Some(v)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn layout_changes(p: &PropertyChange) -> impl Iterator<Item = (&str, &Value, &Value)> {
    p.before
        .as_ref()
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, before)| {
            let after = p.after.as_ref()?.get(key)?;
            (before != after).then_some((key.as_str(), before, after))
        })
}

pub(super) fn details(p: &PropertyChange) -> Vec<String> {
    if p.field == "layout" {
        let lines: Vec<_> = layout_changes(p)
            .map(|(key, a, b)| {
                let label = match key {
                    "justify" => "Justify content".into(),
                    "align" => "Align items".into(),
                    _ => field(key),
                };
                let format = |v: &Value| match v {
                    Value::String(s) => field(s),
                    _ => value(key, Some(v)),
                };
                format!("{label}   {} → {}", format(a), format(b))
            })
            .collect();
        if !lines.is_empty() {
            return lines;
        }
    }
    let label = field(&p.field);
    let before = value(&p.field, p.before.as_ref());
    let after = value(&p.field, p.after.as_ref());
    if p.field.starts_with("design.bindings.") {
        if p.after.as_ref().is_none_or(Value::is_null) {
            return vec![format!("{label} unlinked from {before}")];
        }
        if p.before.as_ref().is_none_or(Value::is_null) {
            return vec![format!("{label} linked to {after}")];
        }
    }
    vec![format!("{label}   {before} → {after}")]
}

pub(super) fn summary(layer: &LayerChange) -> String {
    match layer.kind {
        LayerKind::Created => {
            let kind = layer
                .properties
                .iter()
                .find(|p| p.field == "kind")
                .and_then(|p| p.after.as_ref()?.as_str())
                .unwrap_or("layer");
            format!("New {kind}")
        }
        LayerKind::Removed => "Removed".into(),
        LayerKind::Changed => {
            let Some(first) = layer.properties.first() else {
                return "Layer order changed".into();
            };
            let only = |fields: &[&str]| {
                layer
                    .properties
                    .iter()
                    .all(|p| fields.contains(&p.field.as_str()))
            };
            if only(&["x", "y"]) {
                return "Moved".into();
            }
            if only(&["width", "height"]) {
                return "Resized".into();
            }
            let mut label = match first.field.as_str() {
                "layout" => {
                    let keys: Vec<_> = layout_changes(first).map(|(key, _, _)| key).collect();
                    match keys.as_slice() {
                        ["align" | "justify"] | ["align", "justify"] => "Alignment changed".into(),
                        ["gap" | "line_gap"] => "Spacing changed".into(),
                        ["padding"] => "Padding changed".into(),
                        _ => "Layout changed".into(),
                    }
                }
                "name" => "Renamed".into(),
                "index" => "Reordered".into(),
                "kind" => "Replaced".into(),
                _ => format!("{} changed", field(&first.field)),
            };
            let extra = layer.properties.len() - 1;
            if extra > 0 {
                label.push_str(&format!(" +{extra}"));
            }
            label
        }
    }
}
