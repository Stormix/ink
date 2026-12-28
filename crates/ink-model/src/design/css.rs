//! Variables and themes as CSS custom properties.
//!
//! The default value of each variable goes in `:root`, and themed values in blocks such as
//! `[data-mode="dark"]`. A comment keeps the names and types CSS has no place for, so a file that
//! comes back restores them.

use super::paths::is_unitless;
use super::*;
use serde_json::json;
use std::fmt::Write;

/// What a stylesheet or token file would change, and the parts it could not use.
#[derive(Clone, Debug, Default)]
pub struct Import {
    pub themes: BTreeMap<String, Vec<String>>,
    pub variables: BTreeMap<String, Variable>,
    pub styles: BTreeMap<String, Style>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Names {
    /// Variable names and types by property.
    variables: BTreeMap<String, (String, VariableKind)>,
    /// Theme names and their values by attribute.
    themes: BTreeMap<String, (String, Vec<String>)>,
}

const MARK: &str = "ink:";

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() { "value".into() } else { out.into() }
}

/// A distinct CSS name for every entry, in order.
fn slugs<'a>(names: impl Iterator<Item = &'a String>, prefix: &str) -> BTreeMap<&'a str, String> {
    let mut taken = BTreeSet::new();
    names
        .map(|name| {
            let base = format!("{prefix}{}", slug(name));
            let mut candidate = base.clone();
            let mut count = 2;
            while !taken.insert(candidate.clone()) {
                candidate = format!("{base}-{count}");
                count += 1;
            }
            (name.as_str(), candidate)
        })
        .collect()
}

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => {
                write!(out, "\\{:x} ", u32::from(c)).ok();
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether a number is written without a unit, because of what it and the variables that refer to
/// it drive. One that drives nothing yet goes by what it was marked or named as.
pub(super) fn unitless(system: &DesignSystem, usage: &Usage, name: &str) -> bool {
    let chain: Vec<&str> = std::iter::once(name).chain(usage.followers(name)).collect();
    let marked = |name: &&str| system.variables.get(*name).is_some_and(|v| v.unitless);
    if chain.iter().any(marked) {
        return true;
    }
    let properties = usage.properties(name);
    if !properties.is_empty() {
        return properties.into_iter().all(is_unitless);
    }
    let named = |name: &&str| {
        let name = name.to_lowercase().replace([' ', '_'], "-");
        ["weight", "opacity", "line-height", "leading"]
            .into_iter()
            .any(|word| name.contains(word))
    };
    chain.iter().any(named)
}

/// What `export` calls every variable and theme, for code that refers to them.
#[derive(Clone, Debug, Default)]
pub struct Named {
    /// The custom property of each variable, and whether its numbers go without `px`.
    pub properties: BTreeMap<String, (String, bool)>,
    /// The attribute of each theme.
    pub attributes: BTreeMap<String, String>,
}

pub fn named(doc: &Document) -> Named {
    let system = &doc.design;
    let usage = Usage::of(doc);
    let properties = slugs(system.variables.keys(), "--");
    let attributes = slugs(system.themes.keys(), "data-");
    Named {
        properties: properties
            .into_iter()
            .map(|(name, property)| (name.to_owned(), (property, unitless(system, &usage, name))))
            .collect(),
        attributes: attributes
            .into_iter()
            .map(|(axis, attribute)| (axis.to_owned(), attribute))
            .collect(),
    }
}

/// Writes the document's variables as a stylesheet.
pub fn export(doc: &Document) -> String {
    let system = &doc.design;
    let properties = slugs(system.variables.keys(), "--");
    let axes = slugs(system.themes.keys(), "data-");
    let write = |out: &mut String, name: &str, value: &Term, plain: bool| {
        let value = match value {
            Term::Alias(target) => match properties.get(target.alias.as_str()) {
                Some(property) => format!("var({property})"),
                None => return,
            },
            Term::Boolean(on) => on.to_string(),
            Term::Number(number) if plain => number.to_string(),
            Term::Number(number) => format!("{number}px"),
            Term::Text(color) if system.variables[name].kind == VariableKind::Color => {
                color.to_lowercase()
            }
            Term::Text(text) => quoted(text),
        };
        writeln!(out, "  {}: {value};", properties[name]).ok();
    };

    let names = Names {
        variables: system
            .variables
            .iter()
            .map(|(name, variable)| (properties[name.as_str()].clone(), (name.clone(), variable.kind)))
            .collect(),
        themes: system
            .themes
            .iter()
            .map(|(axis, values)| (axes[axis.as_str()].clone(), (axis.clone(), values.clone())))
            .collect(),
    };
    // An escaped slash means the same in JSON and cannot end the comment.
    let names = json!(names).to_string().replace("*/", "*\\/");
    let mut out = format!("/* {MARK} {names} */\n\n:root {{\n");
    // One block per theme combination, kept in the order the values take precedence.
    let mut blocks: Vec<(&Theme, String)> = Vec::new();
    let usage = Usage::of(doc);
    for (name, variable) in &system.variables {
        let plain = unitless(system, &usage, name);
        for entry in &variable.values {
            if entry.theme.is_empty() {
                write(&mut out, name, &entry.value, plain);
                continue;
            }
            let at = match blocks.iter().position(|(theme, _)| **theme == entry.theme) {
                Some(at) => at,
                None => {
                    blocks.push((&entry.theme, String::new()));
                    blocks.len() - 1
                }
            };
            write(&mut blocks[at].1, name, &entry.value, plain);
        }
    }
    out.push_str("}\n");
    blocks.sort_by_key(|(theme, _)| theme.len());
    for (theme, body) in blocks {
        let selector: String = theme
            .iter()
            .map(|(axis, value)| format!("[{}={}]", axes[axis.as_str()], quoted(value)))
            .collect();
        write!(out, "\n{selector} {{\n{body}}}\n").ok();
    }
    out
}

/// A declaration block with the conditions around it.
struct Block<'a> {
    preludes: Vec<&'a str>,
    body: Vec<(&'a str, &'a str)>,
}

/// Finds the next of `stops` outside strings and brackets.
fn until(text: &str, stops: &[char]) -> Option<usize> {
    let mut quote = None;
    let mut depth = 0;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, c) {
            (_, '\\') => escaped = true,
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, c) if depth == 0 && stops.contains(&c) => return Some(at),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Where the next comment starts, ignoring what looks like one inside a string.
fn comment(css: &str) -> Option<usize> {
    let mut quote = None;
    let mut escaped = false;
    for (at, c) in css.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, c) {
            (_, '\\') => escaped = true,
            // A line break ends a string that was never closed.
            (Some(open), c) if c == open || c == '\n' => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '/') if css[at..].starts_with("/*") => return Some(at),
            _ => {}
        }
    }
    None
}

fn uncommented(css: &str) -> (String, Option<Names>) {
    let mut out = String::with_capacity(css.len());
    let mut names = None;
    let mut rest = css;
    while let Some(at) = comment(rest) {
        out.push_str(&rest[..at]);
        out.push(' ');
        let after = &rest[at + 2..];
        let (comment, tail) = after.split_once("*/").unwrap_or((after, ""));
        if let Some(kept) = comment.trim().strip_prefix(MARK) {
            names = serde_json::from_str(kept.trim()).ok();
        }
        rest = tail;
    }
    out.push_str(rest);
    (out, names)
}

fn parse(css: &str) -> Vec<Block<'_>> {
    let mut blocks = vec![Block {
        preludes: Vec::new(),
        body: Vec::new(),
    }];
    let mut open = vec![0];
    let mut rest = css;
    while let Some(at) = until(rest, &['{', '}', ';']) {
        let (text, tail) = rest.split_at(at);
        let text = text.trim();
        rest = &tail[1..];
        let current = open.last().copied().unwrap_or(0);
        if tail.starts_with('{') {
            let mut preludes = blocks[current].preludes.clone();
            preludes.push(text);
            blocks.push(Block {
                preludes,
                body: Vec::new(),
            });
            open.push(blocks.len() - 1);
            continue;
        }
        if let Some((name, value)) = text.split_once(':')
            && name.trim().starts_with("--")
        {
            blocks[current].body.push((name.trim(), value.trim()));
        }
        if tail.starts_with('}') && open.len() > 1 {
            open.pop();
        }
    }
    blocks
}

fn unquoted(text: &str) -> Option<String> {
    let open = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let inner = text.strip_prefix(open)?.strip_suffix(open)?;
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut code = String::new();
        while let Some(digit) = chars.next_if(|c| code.len() < 6 && c.is_ascii_hexdigit()) {
            code.push(digit);
        }
        if code.is_empty() {
            out.extend(chars.next());
        } else {
            chars.next_if(|c| c.is_whitespace());
            out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
        }
    }
    Some(out)
}

fn title(name: &str) -> String {
    name.trim_start_matches("data-").replace('-', " ")
}

/// The theme a selector or media query stands for. `None` when it is something else.
fn condition(prelude: &str, names: &Names) -> Option<Theme> {
    let mode = |value: &str| Theme::from([("mode".to_owned(), value.to_owned())]);
    let text = prelude.trim();
    if let Some(query) = text.strip_prefix("@media") {
        let query: String = query.split_whitespace().collect();
        return ["dark", "light"]
            .into_iter()
            .find(|scheme| query == format!("(prefers-color-scheme:{scheme})"))
            .map(mode);
    }
    if text.starts_with("@layer") || text.starts_with("@theme") {
        return Some(Theme::new());
    }
    // Any selector in a list will do, since they all get the same values.
    let mut selectors = Vec::new();
    let mut rest = text;
    while let Some(at) = until(rest, &[',']) {
        selectors.push(&rest[..at]);
        rest = &rest[at + 1..];
    }
    selectors.push(rest);
    selectors.into_iter().find_map(|selector| {
        let mut selector = selector.trim();
        for root in [":root", ":host", "html", "body", "*"] {
            selector = selector.strip_prefix(root).unwrap_or(selector).trim_start();
        }
        let mut theme = Theme::new();
        while !selector.is_empty() {
            if let Some(body) = selector.strip_prefix('[') {
                let end = until(body, &[']'])?;
                let (name, value) = body[..end].split_once('=')?;
                let (name, value) = (name.trim(), value.trim());
                let value = unquoted(value).unwrap_or_else(|| value.to_owned());
                let axis = match names.themes.get(name) {
                    Some((axis, _)) => axis.clone(),
                    None if name.starts_with("data-") => title(name),
                    None => return None,
                };
                theme.insert(axis, value);
                selector = body[end + 1..].trim_start();
            } else if let Some(class) = selector.strip_prefix('.') {
                let end = class
                    .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                    .unwrap_or(class.len());
                if !matches!(&class[..end], "dark" | "light") {
                    return None;
                }
                theme.extend(mode(&class[..end]));
                selector = class[end..].trim_start();
            } else {
                return None;
            }
        }
        Some(theme)
    })
}

/// A literal, with the type it suggests. Aliases have none until their target is known.
fn literal(value: &str, wanted: Option<VariableKind>) -> Option<(VariableKind, Term)> {
    let text = |value: &str| (VariableKind::Text, Term::Text(value.to_owned()));
    if let Some(inner) = unquoted(value) {
        return Some(text(&inner));
    }
    if let Some(color) = parse_color(value) {
        return Some((VariableKind::Color, Term::Text(color)));
    }
    // Some design systems store only the channels, for use inside hsl().
    if wanted != Some(VariableKind::Text)
        && value.matches('%').count() == 2
        && let Some(color) = parse_color(&format!("hsl({value})"))
    {
        return Some((VariableKind::Color, Term::Text(color)));
    }
    if matches!(value, "true" | "false") {
        return Some((VariableKind::Boolean, Term::Boolean(value == "true")));
    }
    let (digits, scale) = [("rem", 16.), ("em", 16.), ("px", 1.)]
        .into_iter()
        .find_map(|(unit, scale)| Some((value.strip_suffix(unit)?, scale)))
        .unwrap_or((value, 1.));
    if let Ok(number) = digits.trim().parse::<f32>()
        && number.is_finite()
    {
        return Some((VariableKind::Number, Term::Number(number * scale)));
    }
    (!value.is_empty() && !value.contains('(')).then(|| text(value))
}

fn reference(value: &str) -> Option<&str> {
    let inner = value.strip_prefix("var(")?.strip_suffix(')')?;
    let name = inner.split(',').next()?.trim();
    name.starts_with("--").then_some(name)
}

/// Reads variables and themes out of a stylesheet. Existing variables are matched by CSS name.
pub fn import(system: &DesignSystem, css: &str) -> Result<Import, String> {
    if css.len() > 8 * 1024 * 1024 {
        return Err("The stylesheet is larger than 8 MiB".into());
    }
    let (css, names) = uncommented(css);
    let mut names = names.unwrap_or_default();
    for (name, property) in slugs(system.variables.keys(), "--") {
        let known = (name.to_owned(), system.variables[name].kind);
        names.variables.entry(property).or_insert(known);
    }
    for (axis, attribute) in slugs(system.themes.keys(), "data-") {
        let known = (axis.to_owned(), system.themes[axis].clone());
        names.themes.entry(attribute).or_insert(known);
    }

    let mut out = Import {
        themes: system.themes.clone(),
        ..Import::default()
    };
    for (axis, values) in names.themes.values() {
        let known = out.themes.entry(axis.clone()).or_default();
        for value in values {
            if !known.contains(value) {
                known.push(value.clone());
            }
        }
    }
    let mut found: Vec<(&str, Theme, &str)> = Vec::new();
    let mut skipped = BTreeSet::new();
    for block in parse(&css) {
        if block.body.is_empty() {
            continue;
        }
        let mut theme = Theme::new();
        let mut clear = true;
        for prelude in &block.preludes {
            match condition(prelude, &names) {
                Some(part) => theme.extend(part),
                None => {
                    skipped.insert(prelude.chars().take(80).collect::<String>());
                    clear = false;
                }
            }
        }
        if clear {
            found.extend(block.body.iter().map(|(p, v)| (*p, theme.clone(), *v)));
        }
    }
    for prelude in skipped {
        out.notes.push(format!("Skipped {prelude}, which is not a theme"));
    }

    let name_of = |property: &str| match names.variables.get(property) {
        Some((name, _)) => name.clone(),
        None => property.trim_start_matches('-').to_owned(),
    };
    let kind_of = |property: &str| names.variables.get(property).map(|(_, kind)| *kind);
    let mut entries: BTreeMap<&str, Vec<ThemedValue>> = BTreeMap::new();
    let mut kinds: BTreeMap<&str, VariableKind> = BTreeMap::new();
    let mut plain: BTreeSet<&str> = BTreeSet::new();
    for (property, theme, value) in found {
        let value = value.trim_end_matches("!important").trim();
        let term = if let Some(target) = reference(value) {
            Term::alias(target)
        } else if let Some((kind, term)) = literal(value, kind_of(property)) {
            let wanted = kind_of(property).unwrap_or(*kinds.entry(property).or_insert(kind));
            let term = match (wanted, term) {
                (VariableKind::Text, Term::Number(_) | Term::Boolean(_)) => {
                    Term::Text(value.to_owned())
                }
                (_, term) => term,
            };
            if !term.suits(wanted) {
                out.notes
                    .push(format!("Skipped {property}: {value}, which has another type"));
                continue;
            }
            kinds.insert(property, wanted);
            // Zero needs no unit whatever it measures.
            if matches!(term, Term::Number(number) if number != 0.) && value.parse::<f32>().is_ok() {
                plain.insert(property);
            }
            term
        } else {
            out.notes
                .push(format!("Skipped {property}: {value}, which Ink cannot read"));
            continue;
        };
        for (axis, value) in &theme {
            let known = out.themes.entry(axis.clone()).or_default();
            // Dark comes second, so plain :root values stay the default.
            if axis == "mode" && known.is_empty() {
                known.push("light".into());
            }
            if !known.contains(value) {
                known.push(value.clone());
            }
        }
        let list = entries.entry(property).or_default();
        list.retain(|entry| entry.theme != theme);
        list.push(ThemedValue { value: term, theme });
    }

    // Aliases take their type from what they lead to.
    for _ in 0..entries.len() {
        let mut changed = false;
        for (property, values) in &entries {
            if kinds.contains_key(property) {
                continue;
            }
            let kind = kind_of(property).or_else(|| {
                values.iter().find_map(|entry| match &entry.value {
                    Term::Alias(to) => kinds
                        .get(to.alias.as_str())
                        .copied()
                        .or_else(|| kind_of(&to.alias)),
                    _ => None,
                })
            });
            if let Some(kind) = kind {
                kinds.insert(property, kind);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let known = |property: &str| {
        kinds.get(property).copied().or_else(|| {
            let kind = kind_of(property)?;
            system
                .variables
                .contains_key(&name_of(property))
                .then_some(kind)
        })
    };
    for (property, mut values) in entries.clone() {
        let Some(kind) = known(property) else {
            out.notes
                .push(format!("Skipped {property}, which refers to nothing here"));
            continue;
        };
        values.retain_mut(|entry| {
            let Term::Alias(target) = &mut entry.value else {
                return true;
            };
            if known(&target.alias) != Some(kind) {
                out.notes
                    .push(format!("Skipped a link from {property} to {}", target.alias));
                return false;
            }
            target.alias = name_of(&target.alias);
            true
        });
        values.sort_by_key(|entry| entry.theme.len());
        let name = name_of(property);
        let old = system.variables.get(&name).filter(|old| old.kind == kind);
        if values.first().is_none_or(|entry| !entry.theme.is_empty()) {
            let default = old
                .and_then(|old| old.values.first())
                .or(values.first())
                .map(|entry| entry.value.clone());
            let Some(value) = default else { continue };
            values.insert(
                0,
                ThemedValue {
                    value,
                    theme: Theme::new(),
                },
            );
        }
        if values[0].theme.is_empty() && old.is_none() && system.variables.contains_key(&name) {
            out.notes
                .push(format!("Skipped {property}, because {name} has another type"));
            continue;
        }
        out.variables.insert(
            name,
            Variable {
                kind,
                values,
                unitless: plain.contains(property),
                ..old.cloned().unwrap_or_default()
            },
        );
    }
    let mut merged = system.clone();
    merged.themes.clone_from(&out.themes);
    merged.variables.extend(out.variables.clone());
    merged.validate()?;
    out.notes.truncate(50);
    Ok(out)
}

/// Commands that add what a file defines, replacing variables and styles of the same name.
pub fn import_commands(import: &Import) -> Vec<Command> {
    vec![set_design(json!({
        "themes": import.themes,
        "variables": import.variables,
        "styles": import.styles,
    }))]
}
