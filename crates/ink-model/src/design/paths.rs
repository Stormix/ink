//! Property paths that variables can drive, such as `layout.padding.0`.

use super::*;

/// A property of a layer that accepts a variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindable {
    pub path: String,
    pub label: String,
    pub kind: VariableKind,
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// The variable type a property takes, or `None` when it depends on the layer.
pub fn property_kind(path: &str) -> Option<VariableKind> {
    Some(match path {
        "fill" | "stroke.color" | "shadow.color" => VariableKind::Color,
        "text" | "font_family" => VariableKind::Text,
        "visible" | "clip" => VariableKind::Boolean,
        "opacity" | "rotation" | "width" | "height" | "radius" | "font_size" | "font_weight"
        | "stroke.width" | "shadow.x" | "shadow.y" | "shadow.blur" | "shadow.spread"
        | "layout.gap" | "layout.padding" | "layout.padding.0" | "layout.padding.1"
        | "layout.padding.2" | "layout.padding.3" | "typography.line_height"
        | "typography.letter_spacing" => VariableKind::Number,
        "typography.italic" | "typography.underline" | "typography.strikethrough" => {
            VariableKind::Boolean
        }
        _ if path.starts_with("fill.stops.") && path.ends_with(".color") => VariableKind::Color,
        _ if path.starts_with("fill.stops.") && path.ends_with(".offset") => VariableKind::Number,
        _ if path.starts_with("appearance.") => match path.rsplit('.').next()? {
            "color" | "tint" => VariableKind::Color,
            "opacity" | "offset" | "x" | "y" | "blur" | "spread" | "radius" | "depth"
            | "refraction" | "frost" | "light" | "angle" | "dash_offset" | "miter" => {
                VariableKind::Number
            }
            "visible" => VariableKind::Boolean,
            _ if path.starts_with("appearance.stroke.sides.") => VariableKind::Number,
            _ => return None,
        },
        _ => return None,
    })
}

/// Whether CSS writes a property without a unit.
pub(super) fn is_unitless(path: &str) -> bool {
    matches!(
        path.rsplit('.').next().unwrap_or(path),
        "opacity" | "font_weight" | "line_height" | "offset" | "refraction" | "light" | "miter"
    )
}

/// The value a property of a layer has, as a variable would hold it.
pub fn property_value(node: &Node, path: &str) -> Option<Term> {
    let shown = serde_json::to_value(node).ok()?;
    let value = match peek(&shown, path)? {
        // Without one, a line is as tall as most fonts make it.
        Value::Null if path == "typography.line_height" => return Some(Term::Number(1.2)),
        Value::Null => return None,
        value => value,
    };
    serde_json::from_value(value).ok()
}

/// The properties worth offering for a layer, in inspector order.
pub fn bindable(node: &Node) -> Vec<Bindable> {
    let mut out = Vec::new();
    let mut add = |path: &str, label: &str, kind| {
        out.push(Bindable {
            path: path.into(),
            label: label.into(),
            kind,
        });
    };
    use VariableKind::{Boolean, Color, Number, Text};
    add("fill", "Fill", Color);
    if let Some(Fill::Linear { stops, .. } | Fill::Radial { stops, .. }) = &node.fill {
        for index in 0..stops.len() {
            add(
                &format!("fill.stops.{index}.color"),
                &format!("Stop {}", index + 1),
                Color,
            );
        }
    }
    if node.stroke.is_some() {
        add("stroke.color", "Stroke", Color);
        add("stroke.width", "Stroke width", Number);
    }
    if node.shadow.is_some() {
        add("shadow.color", "Shadow", Color);
        add("shadow.x", "Shadow x", Number);
        add("shadow.y", "Shadow y", Number);
        add("shadow.blur", "Shadow blur", Number);
        add("shadow.spread", "Shadow spread", Number);
    }
    if node.kind == Kind::Text {
        add("text", "Text", Text);
        add("font_family", "Font", Text);
        add("font_size", "Font size", Number);
        add("font_weight", "Font weight", Number);
        add("typography.line_height", "Line height", Number);
        add("typography.letter_spacing", "Letter spacing", Number);
    }
    if node.layout.direction != Direction::Free {
        add("layout.gap", "Gap", Number);
        add("layout.padding", "Padding", Number);
        for (index, side) in SIDES.iter().enumerate() {
            add(
                &format!("layout.padding.{index}"),
                &format!("Padding {side}"),
                Number,
            );
        }
    }
    if matches!(node.kind, Kind::Frame | Kind::Rectangle) {
        add("radius", "Corner radius", Number);
    }
    add("width", "Width", Number);
    add("height", "Height", Number);
    add("opacity", "Opacity", Number);
    add("visible", "Visible", Boolean);
    out
}

/// Reads a property out of a serialized layer or patch.
pub(crate) fn peek(node: &Value, path: &str) -> Option<Value> {
    if path == "fill" {
        let fill = node.get("fill")?;
        return (fill.get("type")? == "solid").then(|| fill.get("color").cloned())?;
    }
    let value = path.split('.').try_fold(node, |value, key| match value {
        Value::Array(items) => items.get(key.parse::<usize>().ok()?),
        _ => value.get(key),
    })?;
    if path == "layout.padding" {
        let sides = value.as_array()?;
        return sides
            .iter()
            .all(|side| Some(side) == sides.first())
            .then(|| sides.first().cloned())?;
    }
    Some(value.clone())
}

fn plain_color(color: &str) -> String {
    let color = color.to_ascii_uppercase();
    match color.strip_suffix("FF") {
        Some(rest) if color.len() == 9 => rest.into(),
        _ => color,
    }
}

pub(crate) fn same(a: Option<Value>, b: Option<Value>) -> bool {
    match (a, b) {
        // JSON keeps the digits of a 32-bit value at 64 bits, so compare at the stored width.
        (Some(Value::Number(a)), Some(Value::Number(b))) => {
            a.as_f64().map(|v| v as f32) == b.as_f64().map(|v| v as f32)
        }
        (Some(Value::String(a)), Some(Value::String(b))) if hex(&a) && hex(&b) => {
            plain_color(&a) == plain_color(&b)
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => {
            a.len() == b.len() && a.into_iter().zip(b).all(|(a, b)| same(Some(a), Some(b)))
        }
        (Some(Value::Object(a)), Some(Value::Object(mut b))) => {
            a.len() == b.len() && a.into_iter().all(|(key, a)| same(Some(a), b.remove(&key)))
        }
        (a, b) => a == b,
    }
}

/// Writes a resolved value. A property whose owner is absent, such as a removed stroke, is left
/// alone so the binding applies again once it returns.
pub(crate) fn put(node: &mut Node, path: &str, value: &Term) -> Result<(), String> {
    let mismatch = || format!("{value} does not fit this property");
    match value {
        Term::Text(color) if hex(color) => match path {
            "fill" => node.fill = Some(Fill::Solid { color: color.clone() }),
            "stroke.color" => {
                if let Some(stroke) = &mut node.stroke {
                    stroke.color.clone_from(color);
                }
            }
            "shadow.color" => {
                if let Some(shadow) = &mut node.shadow {
                    shadow.color.clone_from(color);
                }
            }
            "text" => node.text.clone_from(color),
            _ => return put_any(node, path, value),
        },
        Term::Text(text) => match path {
            "text" => node.text.clone_from(text),
            "font_family" => node.font_family.clone_from(text),
            _ if property_kind(path).is_some() => return Err(mismatch()),
            _ => return put_any(node, path, value),
        },
        Term::Boolean(on) => match path {
            "visible" => node.visible = *on,
            "clip" => node.clip = *on,
            _ if property_kind(path).is_some() => return Err(mismatch()),
            _ => return put_any(node, path, value),
        },
        Term::Number(number) => {
            let layout = &mut node.layout;
            let slot = match path {
                "opacity" => &mut node.opacity,
                "rotation" => &mut node.rotation,
                "width" => &mut node.width,
                "height" => &mut node.height,
                "radius" => &mut node.radius,
                "font_size" => &mut node.font_size,
                "typography.letter_spacing" => &mut node.typography.letter_spacing,
                "typography.line_height" => {
                    node.typography.line_height = Some(*number);
                    return Ok(());
                }
                "layout.gap" => &mut layout.gap,
                "layout.padding.0" => &mut layout.padding[0],
                "layout.padding.1" => &mut layout.padding[1],
                "layout.padding.2" => &mut layout.padding[2],
                "layout.padding.3" => &mut layout.padding[3],
                "layout.padding" => {
                    layout.padding = [*number; 4];
                    return Ok(());
                }
                "font_weight" => {
                    node.font_weight = number.round().clamp(1., 1000.) as u16;
                    return Ok(());
                }
                "stroke.width" => match &mut node.stroke {
                    Some(stroke) => &mut stroke.width,
                    None => return Ok(()),
                },
                "fill" | "text" | "font_family" | "visible" | "clip" | "stroke.color"
                | "shadow.color" => return Err(mismatch()),
                _ => return put_any(node, path, value),
            };
            *slot = *number;
        }
        Term::Alias(_) => return Err(mismatch()),
    }
    Ok(())
}

/// Any other property, reached through the layer's serialized form.
fn put_any(node: &mut Node, path: &str, value: &Term) -> Result<(), String> {
    const FIXED: [&str; 11] = [
        "id", "page_id", "name", "kind", "children", "component", "master", "overrides", "design",
        "path", "locked",
    ];
    let head = path.split('.').next().unwrap_or(path);
    if FIXED.contains(&head) {
        return Err("this property cannot use a variable".into());
    }
    let mut whole = serde_json::to_value(&*node).map_err(|e| e.to_string())?;
    if whole.get(head).is_none() {
        return Err("there is no such property".into());
    }
    let mut spot = &mut whole;
    for key in path.split('.') {
        let next = match spot {
            Value::Array(items) => key.parse::<usize>().ok().and_then(|i| items.get_mut(i)),
            Value::Object(map) => map.get_mut(key),
            _ => None,
        };
        match next {
            Some(next) => spot = next,
            None => return Ok(()),
        }
    }
    if spot.is_object() || spot.is_array() {
        return Err("choose a single value inside this property".into());
    }
    *spot = serde_json::to_value(value).map_err(|e| e.to_string())?;
    *node = serde_json::from_value(whole).map_err(|_| format!("{value} does not fit this property"))?;
    Ok(())
}
