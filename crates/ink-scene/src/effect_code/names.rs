//! Names and text that are safe in every language of an export.

/// Words that Swift or Kotlin keeps for itself, and names their types already have.
const TAKEN: [&str; 62] = [
    "as",
    "break",
    "case",
    "catch",
    "class",
    "continue",
    "default",
    "defer",
    "deinit",
    "do",
    "else",
    "enum",
    "extension",
    "fallthrough",
    "false",
    "for",
    "func",
    "fun",
    "guard",
    "if",
    "import",
    "in",
    "init",
    "inout",
    "interface",
    "internal",
    "is",
    "let",
    "nil",
    "null",
    "object",
    "operator",
    "package",
    "private",
    "protocol",
    "public",
    "repeat",
    "rethrows",
    "return",
    "self",
    "static",
    "struct",
    "subscript",
    "super",
    "switch",
    "this",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "where",
    "while",
    "Self",
    "Type",
    "hashCode",
    "toString",
    "constructor",
];

/// The words of a name, without anything but plain letters and digits.
fn words(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn capital(word: &str) -> String {
    let (first, rest) = word.split_at(1);
    first.to_ascii_uppercase() + rest
}

fn small(word: &str) -> String {
    let (first, rest) = word.split_at(1);
    first.to_ascii_lowercase() + rest
}

/// The start of every type name, such as `GlowingWave`. The files add `Effect` to it.
pub(super) fn type_name(name: &str) -> String {
    let mut out: String = words(name).map(capital).collect();
    out.truncate(40);
    if out.ends_with("Effect") {
        out.truncate(out.len() - "Effect".len());
    }
    if !out.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.insert_str(0, "Ink");
    }
    out
}

/// The same name for a folder, such as `glowing-wave`.
pub(super) fn slug(name: &str) -> String {
    let out = words(name).collect::<Vec<_>>().join("-");
    let out = out.to_ascii_lowercase();
    let out = out[..out.len().min(40)].trim_end_matches('-');
    if out.is_empty() { "effect" } else { out }.into()
}

pub(super) fn variable(type_name: &str) -> String {
    small(type_name)
}

/// A property name for each setting, all different.
pub(super) fn keys<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for name in names {
        let mut parts = words(name.strip_prefix("u_").unwrap_or(name));
        let mut key = parts.next().map(small).unwrap_or_default();
        key.extend(parts.map(capital));
        if !key.starts_with(|c: char| c.is_ascii_alphabetic()) {
            key = format!("setting{key}");
        }
        if TAKEN.contains(&key.as_str()) {
            key.push_str("Value");
        }
        let plain = key.clone();
        let mut count = 2;
        while keys.contains(&key) {
            key = format!("{plain}{count}");
            count += 1;
        }
        keys.push(key);
    }
    keys
}

/// Text for a comment or a single line.
pub(super) fn line(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| match c {
            // Two of these end a line in JavaScript without being control characters.
            '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(120)
        .collect();
    // Kotlin counts comments that open inside another one.
    text.trim().replace("*/", "* /").replace("/*", "/ *")
}

/// A quoted string for JavaScript and JSON, also inside a web page.
pub(super) fn quoted(text: &str) -> String {
    serde_json::Value::from(line(text))
        .to_string()
        .replace('<', "\\u003c")
}

pub(super) fn kotlin(text: &str) -> String {
    quoted(text).replace('$', "\\$")
}

/// Text in a page or an XML file.
pub(super) fn markup(text: &str) -> String {
    line(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// An Android string resource, which also gives a meaning to quotes and some first letters.
pub(super) fn resource(text: &str) -> String {
    let text = line(text).replace('\\', "\\\\").replace('\'', "\\'");
    let text = markup(&text).replace("&quot;", "\\&quot;");
    if text.starts_with(['@', '?']) {
        format!("\\{text}")
    } else {
        text
    }
}

/// The shortest decimal that reads back as the same number.
pub(super) fn number(value: f32) -> String {
    let value = if value.is_finite() { value } else { 0. };
    format!("{value}")
}

pub(super) fn numbers(values: &[f32], suffix: &str) -> String {
    let values: Vec<_> = values.iter().map(|value| number(*value) + suffix).collect();
    values.join(", ")
}
