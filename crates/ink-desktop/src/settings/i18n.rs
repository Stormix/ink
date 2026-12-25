//! Helpers for the interface's text.

pub fn t(text: &str) -> &str {
    text
}

/// A sentence with `{0}`, `{1}` and so on filled in.
pub fn tf(text: &str, values: &[&str]) -> String {
    fill(t(text), values)
}

/// `one` or `many`, with `{0}` as the count.
pub fn tn(count: usize, one: &str, many: &str) -> String {
    tf(if count == 1 { one } else { many }, &[&count.to_string()])
}

fn fill(text: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let slot = rest.find('}').and_then(|close| {
            let value = values.get(rest[1..close].parse::<usize>().ok()?)?;
            Some((*value, close + 1))
        });
        match slot {
            Some((value, end)) => {
                out.push_str(value);
                rest = &rest[end..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
