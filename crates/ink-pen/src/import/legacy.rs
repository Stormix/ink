//! Rewrites what older published schemas named differently into the current one.
//!
//! Up to 2.10 a stroke was one object, icons were `icon_font` layers and groups could have a
//! layout. Prompts and context notes went away after 2.21.

use crate::report::Report;
use crate::source::{Object, each_layer, label, text};
use serde_json::{Value, json};

pub fn upgrade(roots: &mut [Value], report: &mut Report) {
    for root in roots {
        each_layer(root, &mut |layer| {
            kind(layer, report);
            properties(layer);
            let patches = layer.get_mut("descendants").and_then(Value::as_object_mut);
            for patch in patches.into_iter().flat_map(|all| all.values_mut()) {
                // A patch with a type is a layer of its own, which `each_layer` comes to.
                if let Some(patch) = patch.as_object_mut()
                    && !patch.contains_key("type")
                {
                    properties(patch);
                }
            }
        });
    }
}

fn kind(layer: &mut Object, report: &mut Report) {
    match text(layer, "type") {
        "icon_font" => {
            layer.insert("type".into(), "icon".into());
        }
        "line" => {
            // It ran between two corners of its box.
            let side = |key: &str| layer.get(key).map_or(Some(0.), Value::as_f64);
            let (width, height) = match (side("width"), side("height")) {
                (Some(width), Some(height)) => (width, height),
                _ => (100., 100.),
            };
            layer.insert("geometry".into(), format!("M0 0L{width} {height}").into());
            layer.insert("type".into(), "path".into());
        }
        "group" if !matches!(text(layer, "layout"), "" | "none") => {
            layer.insert("type".into(), "frame".into());
        }
        "group" => {
            for key in ["layout", "gap", "padding", "justifyContent", "alignItems"] {
                layer.remove(key);
            }
        }
        old @ ("prompt" | "context") => {
            let message = format!("A {old} layer became a sticky note");
            report.add(message, &label(layer));
            layer.insert("type".into(), "note".into());
            layer.remove("model");
        }
        _ => {}
    }
}

fn properties(layer: &mut Object) {
    for (old, new) in [("iconFontName", "icon"), ("iconFontFamily", "library")] {
        if let Some(value) = layer.remove(old) {
            layer.entry(new).or_insert(value);
        }
    }
    let is_old = |stroke: &&Object| !stroke.contains_key("type");
    if let Some(old) = layer
        .get("stroke")
        .and_then(Value::as_object)
        .filter(is_old)
        .cloned()
    {
        stroke(layer, old);
    }
    for key in ["fill", "stroke"] {
        match layer.get_mut(key) {
            Some(Value::Array(list)) => list.iter_mut().for_each(image),
            Some(paint) => image(paint),
            None => {}
        }
    }
}

/// Writes every part, so that an instance's stroke still replaces all of its component's.
fn stroke(layer: &mut Object, mut old: Object) {
    let named = |old: &Object, key: &str, names: &[(&str, &str)], usual: &str| {
        let own = text(old, key);
        let found = names.iter().find(|(name, _)| *name == own);
        json!(found.map_or(usual, |(_, name)| name))
    };
    let align = [("inside", "inner"), ("outside", "outer")];
    let cap = [("round", "round"), ("square", "square")];
    let join = [("round", "round"), ("bevel", "bevel")];
    let parts = [
        ("strokeAlignment", named(&old, "align", &align, "center")),
        ("strokeLinecap", named(&old, "cap", &cap, "butt")),
        ("strokeLinejoin", named(&old, "join", &join, "miter")),
        (
            "strokeWidth",
            old.remove("thickness").unwrap_or_else(|| json!(1)),
        ),
        (
            "strokeDash",
            old.remove("dashPattern").unwrap_or_else(|| json!([])),
        ),
        ("stroke", old.remove("fill").unwrap_or_else(|| json!([]))),
    ];
    layer.extend(parts.map(|(key, value)| (key.to_owned(), value)));
}

fn image(paint: &mut Value) {
    if paint.get("type").and_then(Value::as_str) == Some("shader") {
        return;
    }
    let mode = match paint.get("mode").and_then(Value::as_str) {
        Some("fill") => "cover",
        Some("fit") => "contain",
        _ => return,
    };
    paint["mode"] = mode.into();
}
