//! The same three operations as `jsonc`, for TOML.

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use toml_edit::{Array, DocumentMut, InlineTable, Item, TableLike, Value as Toml};

use crate::jsonc::Set;

fn parse(text: &str) -> Result<DocumentMut> {
    text.parse().map_err(|error: toml_edit::TomlError| {
        let at = error.span().map_or(0, |span| span.start);
        let line = text.as_bytes()[..at.min(text.len())]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1;
        anyhow::anyhow!("invalid TOML on line {line}")
    })
}

/// The document as text. The parser turns every line end into `\n` and ends the file with one,
/// so this puts back what `text` had.
fn print(doc: &DocumentMut, text: &str) -> String {
    let mut out = doc.to_string();
    if !text.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    match text.contains("\r\n") {
        true => out.replace("\r\n", "\n").replace('\n', "\r\n"),
        false => out,
    }
}

/// A document to change, which is only safe when printing it unchanged gives the same file.
fn open(text: &str) -> Result<DocumentMut> {
    let doc = parse(text)?;
    ensure!(print(&doc, text) == text, "{UNUSUAL}");
    Ok(doc)
}

const UNUSUAL: &str = "the file has an unusual layout, so Ink leaves it alone";

fn json(item: &Item) -> Value {
    match item {
        Item::Value(value) => json_value(value),
        Item::Table(table) => like(table),
        Item::ArrayOfTables(tables) => tables.iter().map(|t| like(t)).collect(),
        Item::None => Value::Null,
    }
}

fn like(table: &dyn TableLike) -> Value {
    Value::Object(
        table
            .iter()
            .map(|(key, item)| (key.to_owned(), json(item)))
            .collect(),
    )
}

fn json_value(value: &Toml) -> Value {
    match value {
        Toml::String(text) => text.value().as_str().into(),
        Toml::Integer(number) => (*number.value()).into(),
        Toml::Float(number) => (*number.value()).into(),
        Toml::Boolean(flag) => (*flag.value()).into(),
        Toml::Datetime(time) => time.value().to_string().into(),
        Toml::Array(items) => items.iter().map(json_value).collect(),
        Toml::InlineTable(table) => like(table),
    }
}

fn toml(value: &Value) -> Result<Toml> {
    Ok(match value {
        Value::String(text) => text.as_str().into(),
        Value::Bool(flag) => (*flag).into(),
        Value::Array(items) => Toml::Array(items.iter().map(toml).collect::<Result<Array>>()?),
        Value::Object(map) => {
            let mut table = InlineTable::new();
            for (key, value) in map {
                table.insert(key, toml(value)?);
            }
            Toml::InlineTable(table)
        }
        other => bail!("{other} has no place in this file"),
    })
}

fn walk<'a>(doc: &'a DocumentMut, path: &[&str]) -> Option<&'a Item> {
    path.iter()
        .try_fold(doc.as_item(), |item, key| item.as_table_like()?.get(key))
}

fn walk_mut<'a>(doc: &'a mut DocumentMut, path: &[&str]) -> Option<&'a mut Item> {
    path.iter().try_fold(doc.as_item_mut(), |item, key| {
        item.as_table_like_mut()?.get_mut(key)
    })
}

/// The table at `path` as JSON, if it is there.
pub fn read(text: &str, path: &[&str]) -> Result<Option<Value>> {
    Ok(walk(&parse(text)?, path).map(json))
}

/// Sets each member of `entry` in the table at `path`. With `merge`, what else a table that is
/// already there holds stays. A new table goes at the end of the file, under a header of its own.
pub fn put(text: &str, path: &[&str], entry: &[(String, Value)], merge: bool) -> Result<Set> {
    let whole = Value::Object(entry.iter().cloned().collect());
    let mut doc = open(text)?;
    let (name, parents) = path.split_last().context("no table was named")?;
    if let Some(item) = walk_mut(&mut doc, path) {
        match item.as_table_like_mut() {
            Some(table) => {
                if !merge {
                    table.clear();
                }
                for (key, value) in entry {
                    let mut value = toml(value)?;
                    if let Some(Item::Value(old)) = table.get(key) {
                        *value.decor_mut() = old.decor().clone();
                    }
                    table.insert(key, Item::Value(value));
                }
            }
            None => *item = Item::Value(toml(&whole)?),
        }
        return Ok(Set {
            text: print(&doc, text),
            created: Vec::new(),
        });
    }
    let there = (0..=parents.len())
        .rev()
        .find(|&depth| walk(&doc, &parents[..depth]).is_some())
        .unwrap_or(0);
    let created = parents[there..].iter().map(|k| (*k).into()).collect();
    let inline = (1..=there)
        .any(|depth| matches!(walk(&doc, &parents[..depth]), Some(item) if !item.is_table()));
    let out = if inline {
        ensure!(
            there == parents.len(),
            "\"{}\" is not a table",
            parents[there - 1]
        );
        let table = walk_mut(&mut doc, parents).and_then(Item::as_table_like_mut);
        let table = table.with_context(|| format!("\"{}\" is not a table", parents[there - 1]))?;
        table.insert(name, Item::Value(toml(&whole)?));
        print(&doc, text)
    } else {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut out = text.to_owned();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        if !out.trim().is_empty() && !out.ends_with(&format!("{newline}{newline}")) {
            out.push_str(newline);
        }
        out.push_str(&format!("[{}]{newline}", path.join(".")));
        for (key, value) in entry {
            let value = toml(value)?.decorated("", "");
            out.push_str(&format!("{key} = {value}{newline}"));
        }
        out
    };
    ensure!(read(&out, path)? == Some(whole), "{UNUSUAL}");
    Ok(Set { text: out, created })
}

/// Takes the table at `path` out, and then each table in `prune` that this leaves empty.
pub fn remove(text: &str, path: &[&str], prune: &[String]) -> Result<String> {
    let mut doc = open(text)?;
    if walk(&doc, path).is_none() {
        return Ok(text.to_owned());
    }
    for depth in (0..path.len()).rev() {
        let Some(table) = walk_mut(&mut doc, &path[..depth]).and_then(Item::as_table_like_mut)
        else {
            break;
        };
        if depth + 1 < path.len() {
            let empty = table
                .get(path[depth])
                .and_then(Item::as_table_like)
                .is_some_and(|t| t.is_empty());
            if !empty || !prune.iter().any(|key| key == path[depth]) {
                break;
            }
        }
        table.remove(path[depth]);
    }
    Ok(print(&doc, text))
}
