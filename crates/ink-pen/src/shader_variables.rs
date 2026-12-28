//! Which shader settings can hold a `$name` in a Pen file.

use ink_model::{Shader, VariableKind, shader_parts};
use serde_json::Value;

/// The settings one Pen variable can drive, with its type. A number fits a numeric uniform and a
/// color fits a color. Pen has no reference for one coordinate of a point.
pub fn accepted(shader: &Shader) -> Vec<(String, VariableKind)> {
    let parts = shader_parts(shader).into_iter();
    parts
        .filter_map(|(part, _, kind)| {
            let name = part.strip_prefix("pen.uniforms.")?;
            let fits = match kind {
                VariableKind::Number => !name.contains('.'),
                VariableKind::Color => true,
                // Ink also shows a switch for floats, which take only numbers in Pen.
                VariableKind::Boolean => is_bool(shader, name),
                VariableKind::Text => false,
            };
            fits.then(|| (name.to_owned(), kind))
        })
        .collect()
}

fn is_bool(shader: &Shader, name: &str) -> bool {
    let code = shader.pen_ref()["code"].as_str();
    let code = code.or(shader.linked_code.as_deref()).unwrap_or_default();
    code.split(';').any(|statement| {
        let mut words = statement.split_whitespace().rev();
        words.next() == Some(name)
            && words.next() == Some("bool")
            && words
                .find(|word| !matches!(*word, "highp" | "mediump" | "lowp"))
                .is_some_and(|word| word.ends_with("uniform"))
    })
}

/// A setting as the file has it, without the fields that can surround it.
pub fn raw<'a>(pen: &'a Value, name: &str) -> Option<&'a Value> {
    let raw = pen.get("uniforms")?.get(name)?;
    Some(raw.get("value").unwrap_or(raw))
}
