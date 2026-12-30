//! The lines a write changes, for showing before it happens.

use std::ops::Range;

use anyhow::{Context, Result, ensure};

use crate::{clients::Format, jsonc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Context,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// The line's number in the new file, or in the old one for a removed line.
    pub number: usize,
    pub text: String,
}

const CONTEXT: usize = 2;
/// Above this many pairs of lines, the changed part is shown as all removed, then all added.
const PAIRS: usize = 250_000;

/// A changed line can contain other clients' settings, even the entire file. Only expose
/// keys on the way to Ink and values the adapter uses. Never copy a parser error excerpt.
fn preview(format: &Format, path: &[&str], text: &str) -> Result<String> {
    let mut visible = Vec::new();
    match format {
        Format::Json if jsonc::blank(text) => return Ok(text.to_owned()),
        Format::Json => json_fields(&jsonc::parse(text)?, path, &mut visible),
        Format::Toml => {
            let doc = toml_edit::Document::parse(text)
                .ok()
                .context("Ink couldn’t preview the TOML file.")?;
            toml_fields(doc.as_table(), path, text, &mut visible);
        }
    }
    visible.sort_unstable_by_key(|span| span.start);
    let mut out = String::new();
    let mut start = 0;
    for span in visible {
        if span.start < start {
            continue;
        }
        mask(&text[start..span.start], &mut out);
        out.push_str(&text[span.clone()]);
        start = span.end;
    }
    mask(&text[start..], &mut out);
    Ok(out)
}

fn json_fields(node: &jsonc::Node, path: &[&str], visible: &mut Vec<Range<usize>>) {
    for (index, member) in node.members().unwrap_or_default().iter().enumerate() {
        visible.push(member.start..member.key_end);
        let value = &member.value;
        match path {
            [next, rest @ ..]
                if member.key == *next && node.member(next).is_some_and(|(i, _)| i == index) =>
            {
                json_fields(value, rest, visible)
            }
            [] if matches!(member.key.as_str(), "args" | "command" | "type")
                && node.member(&member.key).is_some_and(|(i, _)| i == index) =>
            {
                match &value.kind {
                    jsonc::Kind::Scalar => visible.push(value.start..value.end),
                    jsonc::Kind::Array(items) => {
                        for item in items {
                            if matches!(item.kind, jsonc::Kind::Scalar) {
                                visible.push(item.start..item.end);
                            }
                        }
                    }
                    jsonc::Kind::Object(_) => {}
                }
            }
            _ => {}
        }
    }
}

fn toml_fields(
    table: &dyn toml_edit::TableLike,
    path: &[&str],
    text: &str,
    visible: &mut Vec<Range<usize>>,
) {
    for (name, value) in table.iter() {
        visible.extend(table.key(name).and_then(|key| key.span()));
        match path {
            [next, rest @ ..] if name == *next => {
                if let Some(header) = value.as_table().and_then(|table| table.span())
                    && text[header.clone()].starts_with('[')
                    && let Some(end) = text[header.clone()].find(']')
                {
                    visible.push(header.start..header.start + end + 1);
                }
                if let Some(child) = value.as_table_like() {
                    toml_fields(child, rest, text, visible);
                }
            }
            [] if matches!(name, "command" | "args") => {
                if let Some(items) = value.as_array() {
                    visible.extend(
                        items
                            .iter()
                            .filter(|item| item.is_str())
                            .filter_map(|item| item.span()),
                    );
                } else if value.is_str() {
                    visible.extend(value.span());
                }
            }
            _ => {}
        }
    }
}

fn mask(text: &str, out: &mut String) {
    let mut hidden = false;
    for ch in text.chars() {
        if ch.is_whitespace() || "{}[],:=.".contains(ch) {
            out.push(ch);
            hidden = false;
        } else if !hidden {
            out.push('…');
            hidden = true;
        }
    }
}

pub fn lines(format: &Format, path: &[&str], before: &str, after: &str) -> Result<Vec<Line>> {
    if before == after {
        return Ok(Vec::new());
    }
    let old_text = preview(format, path, before)?;
    let new_text = preview(format, path, after)?;
    let old: Vec<&str> = old_text.lines().collect();
    let new: Vec<&str> = new_text.lines().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - head;
    let tail = (0..room)
        .take_while(|i| old[old.len() - 1 - i] == new[new.len() - 1 - i])
        .count();
    let (gone, come) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    ensure!(
        !gone.is_empty() || !come.is_empty(),
        "Ink couldn’t show the change safely."
    );
    let mut out = Vec::new();
    let context = |range: Range<usize>, out: &mut Vec<Line>| {
        out.extend(range.map(|index| Line {
            kind: Kind::Context,
            number: index + 1,
            text: new[index].to_owned(),
        }))
    };
    context(head.saturating_sub(CONTEXT)..head, &mut out);
    for (kind, index, text) in pair(gone, come) {
        out.push(Line {
            kind,
            number: head + index + 1,
            text: text.to_owned(),
        });
    }
    let rest = new.len() - tail;
    context(rest..(rest + CONTEXT).min(new.len()), &mut out);
    Ok(out)
}

/// Removed and added lines in reading order, keeping lines both sides share in between.
fn pair<'a>(gone: &[&'a str], come: &[&'a str]) -> Vec<(Kind, usize, &'a str)> {
    let mut out = Vec::new();
    if gone.len().saturating_mul(come.len()) > PAIRS {
        out.extend(gone.iter().enumerate().map(|(i, t)| (Kind::Removed, i, *t)));
        out.extend(come.iter().enumerate().map(|(i, t)| (Kind::Added, i, *t)));
        return out;
    }
    let width = come.len() + 1;
    let mut common = vec![0u32; (gone.len() + 1) * width];
    for i in (0..gone.len()).rev() {
        for j in (0..come.len()).rev() {
            common[i * width + j] = if gone[i] == come[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < gone.len() || j < come.len() {
        if i < gone.len() && j < come.len() && gone[i] == come[j] {
            out.push((Kind::Context, j, come[j]));
            (i, j) = (i + 1, j + 1);
        } else if j == come.len()
            || (i < gone.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            out.push((Kind::Removed, i, gone[i]));
            i += 1;
        } else {
            out.push((Kind::Added, j, come[j]));
            j += 1;
        }
    }
    out
}
