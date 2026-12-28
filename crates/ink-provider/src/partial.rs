//! Reads the JSON of a tool call's arguments before all of it has arrived.

use serde_json::{Map, Value};

/// Reads an object that is cut off anywhere. Returns its finished members, and `open` as far as
/// it goes when the text stops inside that string. `None` when the text is not such an object.
pub fn arguments(text: &str, open: &str) -> Option<Map<String, Value>> {
    let mut members = Map::new();
    let mut rest = text.trim_start().strip_prefix('{')?;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest.starts_with('}') {
            return Some(members);
        }
        let Some(end) = string_end(rest) else {
            return Some(members);
        };
        let key: String = serde_json::from_str(&rest[..end]).ok()?;
        let Some(value) = rest[end..].trim_start().strip_prefix(':') else {
            return Some(members);
        };
        let value = value.trim_start();
        let Some(end) = value_end(value) else {
            if key == open
                && let Some(started) = value.strip_prefix('"')
            {
                members.insert(key, Value::String(unfinished(started)));
            }
            return Some(members);
        };
        members.insert(key, serde_json::from_str(&value[..end]).ok()?);
        rest = value[end..].trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest);
    }
}

/// Where the string that `text` starts with ends, if it does.
fn string_end(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (at, byte) in text.bytes().enumerate().skip(1) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return Some(at + 1),
            _ => {}
        }
    }
    None
}

/// Where the value that `text` starts with ends. A number or a word only ends at what follows it.
fn value_end(text: &str) -> Option<usize> {
    if text.starts_with('"') {
        return string_end(text);
    }
    let mut depth = 0usize;
    let mut at = 0;
    while at < text.len() {
        match text.as_bytes()[at] {
            b'"' => at += string_end(&text[at..])? - 1,
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth > 1 => depth -= 1,
            b'}' | b']' if depth == 1 => return Some(at + 1),
            b',' | b'}' | b']' if depth == 0 => return Some(at),
            _ => {}
        }
        at += 1;
    }
    None
}

/// The text of a string without its closing quote, up to the last character that is all there.
fn unfinished(mut raw: &str) -> String {
    loop {
        if let Ok(text) = serde_json::from_str(&format!("\"{raw}\"")) {
            return text;
        }
        // An escape was cut, or half of a character that takes two.
        match raw.rfind('\\') {
            Some(at) => raw = &raw[..at],
            None => return String::new(),
        }
    }
}
