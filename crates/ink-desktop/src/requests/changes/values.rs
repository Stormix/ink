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
        _ => data.to_string(),
    }
}

pub(super) fn pair(p: &PropertyChange) -> [String; 3] {
    [
        field(&p.field),
        value(&p.field, p.before.as_ref()),
        value(&p.field, p.after.as_ref()),
    ]
}

pub(super) fn description(p: &PropertyChange) -> String {
    let [field, before, after] = pair(p);
    if p.field.starts_with("design.bindings.") {
        if p.after.as_ref().is_none_or(Value::is_null) {
            return format!("{field} unlinked from {before}");
        }
        if p.before.as_ref().is_none_or(Value::is_null) {
            return format!("{field} linked to {after}");
        }
    }
    format!("{field} from {before} to {after}")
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
            let mut label = description(first);
            let extra = layer.properties.len() - 1;
            if extra > 0 {
                label.push_str(&format!(", +{extra}"));
            }
            label
        }
    }
}
