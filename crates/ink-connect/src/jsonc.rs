//! Reads JSON that may have comments and trailing commas, and changes one member of it while
//! every other byte stays where it was.

use std::borrow::Cow;

use anyhow::{Result, bail, ensure};
use serde_json::Value;

pub struct Node {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

pub enum Kind {
    Object(Vec<Member>),
    Array(Vec<Node>),
    Scalar,
}

pub struct Member {
    pub key: String,
    /// Where the key's opening quote is.
    pub start: usize,
    pub key_end: usize,
    pub value: Node,
}

impl Node {
    pub fn members(&self) -> Option<&[Member]> {
        match &self.kind {
            Kind::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The member a parser that keeps the last duplicate would see.
    pub fn member(&self, key: &str) -> Option<(usize, &Member)> {
        let members = self.members()?;
        members.iter().enumerate().rfind(|(_, m)| m.key == key)
    }

    pub fn value(&self, text: &str) -> Value {
        match &self.kind {
            Kind::Object(members) => Value::Object(
                members
                    .iter()
                    .map(|m| (m.key.clone(), m.value.value(text)))
                    .collect(),
            ),
            Kind::Array(items) => Value::Array(items.iter().map(|n| n.value(text)).collect()),
            Kind::Scalar => serde_json::from_str(&text[self.start..self.end]).unwrap_or_default(),
        }
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

const DEPTH: usize = 128;

impl Parser<'_> {
    fn fail<T>(&self, at: usize, what: &str) -> Result<T> {
        let line = self.text[..at.min(self.text.len())].matches('\n').count() + 1;
        bail!("line {line}: {what}")
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    /// Passes whitespace and comments.
    fn skip(&mut self) -> Result<()> {
        loop {
            let rest = &self.text[self.at..];
            if let Some(space) = rest
                .chars()
                .next()
                .filter(|c| c.is_whitespace() || *c == '\u{feff}')
            {
                self.at += space.len_utf8();
            } else if rest.starts_with("//") {
                self.at += rest.find('\n').unwrap_or(rest.len());
            } else if rest.starts_with("/*") {
                match rest.find("*/") {
                    Some(end) => self.at += end + 2,
                    None => return self.fail(self.at, "a comment is not closed"),
                }
            } else {
                return Ok(());
            }
        }
    }

    fn string(&mut self) -> Result<String> {
        let start = self.at;
        let bytes = self.text.as_bytes();
        self.at += 1;
        while let Some(&byte) = bytes.get(self.at) {
            self.at += 1;
            match byte {
                b'\\' => self.at += 1,
                b'"' => {
                    return match serde_json::from_str(&self.text[start..self.at.min(bytes.len())]) {
                        Ok(text) => Ok(text),
                        Err(_) => self.fail(start, "a string is not valid JSON"),
                    };
                }
                b'\n' => break,
                _ => {}
            }
        }
        self.fail(start, "a string is not closed")
    }

    fn value(&mut self, depth: usize) -> Result<Node> {
        ensure!(depth < DEPTH, "the file is nested too deeply");
        let start = self.at;
        let kind = match self.peek() {
            Some(b'{') => {
                self.at += 1;
                let mut members = Vec::new();
                loop {
                    self.skip()?;
                    match self.peek() {
                        Some(b'}') => break,
                        Some(b'"') => {}
                        _ => return self.fail(self.at, "expected a quoted name or }"),
                    }
                    let key_start = self.at;
                    let key = self.string()?;
                    let key_end = self.at;
                    self.skip()?;
                    if self.peek() != Some(b':') {
                        return self.fail(self.at, "expected : after a name");
                    }
                    self.at += 1;
                    self.skip()?;
                    let value = self.value(depth + 1)?;
                    members.push(Member {
                        key,
                        start: key_start,
                        key_end,
                        value,
                    });
                    self.skip()?;
                    match self.peek() {
                        Some(b',') => self.at += 1,
                        Some(b'}') => break,
                        _ => return self.fail(self.at, "expected , or }"),
                    }
                }
                self.at += 1;
                Kind::Object(members)
            }
            Some(b'[') => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.skip()?;
                    if self.peek() == Some(b']') {
                        break;
                    }
                    items.push(self.value(depth + 1)?);
                    self.skip()?;
                    match self.peek() {
                        Some(b',') => self.at += 1,
                        Some(b']') => break,
                        _ => return self.fail(self.at, "expected , or ]"),
                    }
                }
                self.at += 1;
                Kind::Array(items)
            }
            Some(b'"') => {
                self.string()?;
                Kind::Scalar
            }
            Some(_) => {
                let rest = &self.text[start..];
                let len = rest
                    .find(|c: char| c.is_whitespace() || ",]}/".contains(c))
                    .unwrap_or(rest.len());
                if serde_json::from_str::<Value>(&rest[..len]).is_err() {
                    return self.fail(start, "expected a value");
                }
                self.at += len;
                Kind::Scalar
            }
            None => return self.fail(start, "the file ends early"),
        };
        Ok(Node {
            start,
            end: self.at,
            kind,
        })
    }
}

/// The value of the whole file, which has to be one object.
pub fn parse(text: &str) -> Result<Node> {
    let mut parser = Parser { text, at: 0 };
    parser.skip()?;
    let root = parser.value(0)?;
    parser.skip()?;
    if parser.at != text.len() {
        return parser.fail(parser.at, "there is text after the value");
    }
    ensure!(root.members().is_some(), "the file is not a JSON object");
    Ok(root)
}

/// True when a file has nothing in it yet.
pub fn blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c == '\u{feff}')
}

/// The member at `path`, if every step is there.
pub fn find<'a>(root: &'a Node, path: &[&str]) -> Option<&'a Node> {
    path.iter()
        .try_fold(root, |node, key| Some(&node.member(key)?.1.value))
}

struct Style {
    newline: &'static str,
    unit: String,
}

fn style(text: &str) -> Style {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let unit = text
        .lines()
        .map(|line| &line[..line.len() - line.trim_start_matches([' ', '\t']).len()])
        .find(|indent| !indent.is_empty())
        .unwrap_or("  ")
        .to_owned();
    Style { newline, unit }
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The whitespace that starts the line `at` is on.
fn indent(text: &str, at: usize) -> &str {
    let line = &text[line_start(text, at)..at];
    &line[..line.len() - line.trim_start_matches([' ', '\t', '\u{feff}']).len()]
        .trim_start_matches('\u{feff}')
}

/// True when only whitespace comes before `at` on its line.
fn starts_line(text: &str, at: usize) -> bool {
    blank(&text[line_start(text, at)..at])
}

/// What Ink writes: an object whose members keep their order, or any other value on one line.
#[derive(Clone)]
pub enum Out {
    Object(Vec<(String, Out)>),
    Value(Value),
}

struct Writer<'a> {
    style: &'a Style,
    /// One line, with or without spaces after `:` and `,`.
    inline: Option<bool>,
}

impl Writer<'_> {
    fn write(&self, value: &Out, indent: &str, out: &mut String) {
        let spaced = self.inline != Some(false);
        let nl = self.style.newline;
        match value {
            Out::Object(members) if members.is_empty() => out.push_str("{}"),
            Out::Object(members) => {
                let inner = format!("{indent}{}", self.style.unit);
                out.push('{');
                for (index, (key, value)) in members.iter().enumerate() {
                    match (self.inline, index) {
                        (Some(_), 0) => {}
                        (Some(_), _) => out.push_str(if spaced { ", " } else { "," }),
                        (None, 0) => out.push_str(&format!("{nl}{inner}")),
                        (None, _) => out.push_str(&format!(",{nl}{inner}")),
                    }
                    out.push_str(&Value::from(key.as_str()).to_string());
                    out.push_str(if spaced { ": " } else { ":" });
                    self.write(value, &inner, out);
                }
                if self.inline.is_none() {
                    out.push_str(&format!("{nl}{indent}"));
                }
                out.push('}');
            }
            Out::Value(Value::Array(items)) if spaced => {
                let items: Vec<_> = items.iter().map(Value::to_string).collect();
                out.push_str(&format!("[{}]", items.join(", ")));
            }
            Out::Value(value) => out.push_str(&value.to_string()),
        }
    }
}

pub struct Set {
    pub text: String,
    /// The objects on the way that were not there, outermost first.
    pub created: Vec<String>,
}

/// Puts `value` at `path`, which names a member of nested objects. A new member comes first in
/// its object and on lines of its own, so the lines that were there do not change.
pub fn set(text: &str, path: &[&str], value: &Out) -> Result<Set> {
    let style = style(text);
    if blank(text) {
        let mut out = text.to_owned();
        let nested = nest(path, value);
        Writer {
            style: &style,
            inline: None,
        }
        .write(&nested, "", &mut out);
        out.push_str(style.newline);
        return Ok(Set {
            text: out,
            created: path[..path.len() - 1].iter().map(|k| (*k).into()).collect(),
        });
    }
    let root = parse(text)?;
    let mut object = &root;
    for (depth, key) in path.iter().enumerate() {
        let members = object.members().unwrap_or_default();
        let last = depth + 1 == path.len();
        let single = !text[object.start..object.end].contains('\n');
        let tight = single && !text[object.start..object.end].contains(": ");
        match object.member(key) {
            Some((_, member)) if last => {
                let own = !single && starts_line(text, member.start);
                let mut out = text[..member.value.start].to_owned();
                Writer {
                    style: &style,
                    inline: (!own).then_some(!tight),
                }
                .write(value, indent(text, member.start), &mut out);
                out.push_str(&text[member.value.end..]);
                return Ok(Set {
                    text: out,
                    created: Vec::new(),
                });
            }
            Some((_, member)) => {
                ensure!(
                    member.value.members().is_some(),
                    "\"{key}\" is not an object"
                );
                object = &member.value;
            }
            None => {
                let value = nest(&path[depth + 1..], value);
                let created = path[depth..path.len() - 1]
                    .iter()
                    .map(|k| (*k).into())
                    .collect();
                let name = Value::from(*key).to_string();
                let base = indent(text, object.start);
                let inner = format!("{base}{}", style.unit);
                let nl = style.newline;
                let mut out;
                let rest;
                if let Some(first) = members.first().filter(|m| starts_line(text, m.start)) {
                    let at = line_start(text, first.start);
                    let lead = indent(text, first.start);
                    out = format!("{}{lead}{name}: ", &text[..at]);
                    Writer {
                        style: &style,
                        inline: None,
                    }
                    .write(&value, lead, &mut out);
                    out.push_str(&format!(",{nl}"));
                    rest = at;
                } else if let Some(first) = members.first() {
                    out = format!(
                        "{}{name}:{}",
                        &text[..first.start],
                        if tight { "" } else { " " }
                    );
                    Writer {
                        style: &style,
                        inline: Some(!tight),
                    }
                    .write(&value, "", &mut out);
                    out.push_str(if tight { "," } else { ", " });
                    rest = first.start;
                } else if blank(&text[object.start + 1..object.end - 1]) {
                    out = format!("{}{nl}{inner}{name}: ", &text[..object.start + 1]);
                    Writer {
                        style: &style,
                        inline: None,
                    }
                    .write(&value, &inner, &mut out);
                    out.push_str(&format!("{nl}{base}"));
                    rest = object.end - 1;
                } else {
                    // Only comments inside: leave them after the new member.
                    out = format!("{}{nl}{inner}{name}: ", &text[..object.start + 1]);
                    Writer {
                        style: &style,
                        inline: None,
                    }
                    .write(&value, &inner, &mut out);
                    rest = object.start + 1;
                }
                out.push_str(&text[rest..]);
                return Ok(Set { text: out, created });
            }
        }
    }
    bail!("no member was named")
}

fn nest<'a>(path: &[&str], value: &'a Out) -> Cow<'a, Out> {
    path.iter().rev().fold(Cow::Borrowed(value), |inner, key| {
        Cow::Owned(Out::Object(vec![((*key).to_owned(), inner.into_owned())]))
    })
}

/// The next character that is not whitespace or a comment, at or after `at`.
fn next(text: &str, at: usize) -> Option<(usize, u8)> {
    let mut parser = Parser { text, at };
    parser.skip().ok()?;
    Some((parser.at, parser.peek()?))
}

/// Takes the member at `path` out, and then each object in `prune` that this leaves empty, from
/// the inside out. A file without the member comes back as it is.
pub fn remove(text: &str, path: &[&str], prune: &[String]) -> Result<String> {
    let mut text = text.to_owned();
    for depth in (0..path.len()).rev() {
        let root = parse(&text)?;
        let found = find(&root, &path[..depth]).and_then(|object| {
            let (index, member) = object.member(path[depth])?;
            Some((object, index, member))
        });
        let Some((object, index, member)) = found else {
            break;
        };
        if depth + 1 < path.len() {
            let empty = member.value.members().is_some_and(|m| m.is_empty());
            if !empty || !prune.iter().any(|key| key == path[depth]) {
                break;
            }
        }
        text = without(&text, object, index);
    }
    Ok(text)
}

fn without(text: &str, object: &Node, index: usize) -> String {
    let members = object.members().unwrap_or_default();
    let member = &members[index];
    let end = member.value.end;
    let comma = next(text, end)
        .filter(|&(_, byte)| byte == b',')
        .map(|(at, _)| at + 1);
    let after = comma.unwrap_or(end);
    let line_end = text[after..]
        .find('\n')
        .map_or(text.len(), |i| after + i + 1);
    let own = starts_line(text, member.start) && blank(&text[after..line_end]);
    let before = index.checked_sub(1).map(|i| members[i].value.end);
    let mut out = String::with_capacity(text.len());
    if own {
        let start = line_start(text, member.start);
        match (comma, before.and_then(|at| next(text, at))) {
            // The last member takes the comma before it along.
            (None, Some((at, b','))) => {
                out.push_str(&text[..at]);
                out.push_str(&text[at + 1..start]);
            }
            _ => out.push_str(&text[..start]),
        }
        let only = members.len() == 1;
        let rest = &text[line_end..];
        if only && blank(&text[object.start + 1..start]) && blank(&text[line_end..object.end - 1]) {
            out.truncate(object.start + 1);
            out.push_str(&text[object.end - 1..]);
        } else {
            out.push_str(rest);
        }
    } else if let Some(comma) = comma {
        let gap = text[comma..].len() - text[comma..].trim_start_matches([' ', '\t']).len();
        out.push_str(&text[..member.start]);
        out.push_str(&text[comma + gap..]);
    } else {
        out.push_str(&text[..before.unwrap_or(object.start + 1)]);
        out.push_str(
            &text[if before.is_some() {
                end
            } else {
                object.end - 1
            }..],
        );
    }
    out
}
