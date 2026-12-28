//! Fills in the files of an export.
//!
//! `@@name@@` stands for a value. Lines from `//#if name` or `//#if !name` to `//#else` or
//! `//#end` stay only when they apply, which keeps each file readable as its own language.

pub(super) type Values<'a> = [(&'a str, String)];

pub(super) fn render(template: &str, flags: &[&str], values: &Values<'_>) -> String {
    let text = substitute(&choose(template, flags), values);
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        blank = if line.trim().is_empty() { blank + 1 } else { 0 };
        if blank < 2 {
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    out
}

fn choose(template: &str, flags: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut kept: Vec<bool> = Vec::new();
    for line in template.lines() {
        let word = line.trim();
        if let Some(flag) = word.strip_prefix("//#if ") {
            let wanted = !flag.starts_with('!');
            let flag = flag.trim_start_matches('!');
            kept.push(flags.contains(&flag) == wanted);
        } else if word == "//#else" {
            if let Some(last) = kept.last_mut() {
                *last = !*last;
            }
        } else if word == "//#end" {
            kept.pop();
        } else if !kept.contains(&false) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Reads the template once, so a value that looks like a placeholder stays as it is.
fn substitute(template: &str, values: &Values<'_>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("@@") {
        out.push_str(before);
        let found = after.split_once("@@").and_then(|(name, tail)| {
            let value = values.iter().find(|(known, _)| *known == name)?;
            Some((&value.1, tail))
        });
        match found {
            Some((value, tail)) => {
                out.push_str(value);
                rest = tail;
            }
            None => {
                out.push_str("@@");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
