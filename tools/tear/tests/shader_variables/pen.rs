//! Shader variables go from a Pen file to Ink and back.

use super::{EFFECT, FILL, at, hex, share};
use ink_model::{Document, Kind, Term, Variable, VariableKind, shader_setting};
use ink_owner::Owner;
use serde_json::{Value, json};
use std::path::Path;
use tear_pbt::prelude::*;

const CODE: &str = r"
uniform float light;
uniform vec3 tint;
/** @type switch */ uniform float invert;
uniform bool flat;
uniform vec2 center;
void main() { gl_FragColor = vec4(tint * light, 1.0); }";

fn variables(light: u8, tint: [u8; 3], flat: bool) -> Value {
    json!({
        "glow": { "type": "number", "value": [
            { "value": share(light) },
            { "value": 0.25, "theme": { "mode": "dark" } },
        ] },
        "accent": { "type": "color", "value": hex(tint) },
        "level": { "type": "color", "value": "$accent" },
        "flat": { "type": "boolean", "value": flat },
    })
}

fn file(uniforms: &Value, light: u8, tint: [u8; 3], flat: bool, mode: &str) -> Value {
    let shader = json!({ "type": "shader", "code": CODE, "uniforms": uniforms });
    json!({
        "version": ink_pen::SCHEMA,
        "themes": { "mode": ["light", "dark"] },
        "variables": variables(light, tint, flat),
        "children": [{
            "type": "rectangle", "id": "box", "width": 80, "height": 60,
            "theme": { "mode": mode },
            "fill": ["#224466", shader], "stroke": ["#112233", shader], "strokeWidth": 2,
            "effect": [{ "type": "shadow", "color": "#000000", "blur": 2 }, shader],
        }],
    })
}

/// Finds the shaders in a saved file wherever its pages put the layer.
fn shaders(value: &Value) -> Vec<&Value> {
    if value.get("type").and_then(Value::as_str) == Some("shader") {
        return vec![value];
    }
    match value {
        Value::Array(items) => items.iter().flat_map(shaders).collect(),
        Value::Object(fields) => fields.values().flat_map(shaders).collect(),
        _ => vec![],
    }
}

fn saved(doc: &Document, folder: &Path, name: &str) -> (Value, Document, Vec<String>) {
    let path = folder.join(name);
    let warnings = ink_pen::export(doc, &path).unwrap();
    let paper = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    (paper, ink_pen::import(&path).unwrap().0, warnings)
}

fn read(file: &Value) -> (Document, Vec<String>) {
    ink_pen::read_pen(file.to_string().as_bytes(), "Shaders", None).unwrap()
}

#[tear_pbt::test]
fn references_survive_pen_and_ink(light: u8, tint: [u8; 3], flat: bool, dark: bool, wrapped: bool) {
    let light_reference = if wrapped {
        json!({ "value": "$glow", "label": "Light" })
    } else {
        json!("$glow")
    };
    let uniforms = json!({
        "light": light_reference, "tint": "$level", "flat": "$flat", "center": [0.25, 0.75],
    });
    let mode = if dark { "dark" } else { "light" };
    let (doc, warnings) = read(&file(&uniforms, light, tint, flat, mode));
    prop_assert!(
        warnings
            .iter()
            .all(|text| !text.contains("shader settings")),
        "{warnings:?}"
    );
    let folder = tempfile::tempdir().unwrap();
    let ink = folder.path().join("box.ink");
    Owner::new(doc).unwrap().save_as(&ink).unwrap();
    let opened = Owner::open(&ink).unwrap().snapshot().document;
    let (paper, again, warnings) = saved(&opened, folder.path(), "copy.pen");
    prop_assert!(
        warnings.iter().all(|text| !text.contains("uniforms")),
        "{warnings:?}"
    );
    let found = shaders(&paper);
    prop_assert_eq!(found.len(), 3);
    for shader in found {
        prop_assert_eq!(&shader["uniforms"], &uniforms);
        prop_assert_eq!(&shader["code"], CODE);
    }

    let glow = if dark { 0.25 } else { share(light) };
    for doc in [opened.as_ref(), &again] {
        let expanded = doc.expanded().unwrap();
        let node = &expanded.nodes["box"];
        for owner in [FILL, "appearance.stroke.paints.0.source.shader", EFFECT] {
            for (setting, name, value) in [
                ("light", "glow", Term::Number(glow)),
                ("tint", "level", Term::Text(hex(tint))),
                ("flat", "flat", Term::Boolean(flat)),
            ] {
                let path = at(owner, setting);
                let own = node.design.bindings.get(&path);
                prop_assert_eq!(own.map(String::as_str), Some(name));
                prop_assert_eq!(shader_setting(node, &path), Some(value));
            }
        }
    }
}

#[tear_pbt::test]
fn references_ink_cannot_use_are_kept_as_written(light: u8, tint: [u8; 3], undeclared: bool) {
    let uniforms = json!({
        // Missing, of another type, and with no single variable in Ink.
        "light": "$gone",
        "tint": "$glow",
        "invert": "$flat",
        "center": "$glow",
        (if undeclared { "unknown" } else { "flat" }): { "value": "$ghost", "label": "Keep" },
    });
    let (doc, warnings) = read(&file(&uniforms, light, tint, true, "light"));
    prop_assert!(warnings.iter().any(|text| text.contains("shader settings")));
    let bindings = &doc.nodes["box"].design.bindings;
    prop_assert!(bindings.keys().all(|path| !path.contains("uniforms")));
    let folder = tempfile::tempdir().unwrap();
    let (paper, again, _) = saved(&doc, folder.path(), "first.pen");
    let (twice, ..) = saved(&again, folder.path(), "second.pen");
    for paper in [&paper, &twice] {
        let found = shaders(paper);
        prop_assert_eq!(found.len(), 3);
        prop_assert!(found.iter().all(|shader| shader["uniforms"] == uniforms));
    }
}

#[tear_pbt::test]
fn links_pen_cannot_hold_become_values(x: u8, on: bool, color: [u8; 3]) {
    let (mut doc, _) = read(&file(&json!({}), 0, color, on, "light"));
    let focus = Variable::new(VariableKind::Number, Term::Number(share(x)));
    doc.design.variables.insert("focus".into(), focus);
    let node = doc.nodes.get_mut("box").unwrap();
    prop_assert_eq!(node.kind, Kind::Rectangle);
    // The setting has no stored value yet, so its reference has to add one.
    for (setting, name) in [
        ("tint", "accent"),
        ("invert", "flat"),
        ("center.0", "focus"),
    ] {
        node.design.bindings.insert(at(FILL, setting), name.into());
    }
    doc.validate().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (paper, _, warnings) = saved(&doc, folder.path(), "copy.pen");
    let found = shaders(&paper);
    let linked: Vec<_> = found
        .iter()
        .filter(|shader| shader["uniforms"]["tint"] == "$accent")
        .collect();
    prop_assert_eq!(linked.len(), 1);
    let uniforms = &linked[0]["uniforms"];
    prop_assert_eq!(uniforms["invert"].as_f64(), Some(f64::from(u8::from(on))));
    prop_assert_eq!(
        uniforms["center"][0].as_f64().map(|v| v as f32),
        Some(share(x))
    );
    let fixed = |setting: &str| {
        let path = at(FILL, setting);
        warnings.iter().any(|text| text.contains(&path))
    };
    prop_assert!(fixed("invert") && fixed("center.0") && !fixed("tint"));
}
