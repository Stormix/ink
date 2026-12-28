//! Variables as custom properties and themes as attribute selectors, named as
//! `ink_model::css::export` names them.

use ink_model::{Document, Term, Theme, Variable, VariableKind, css::Named};
use std::{collections::BTreeSet, fmt::Write};

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => {
                let _ = write!(out, "\\{:x} ", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn value(document: &Document, names: &Named, name: &str, term: &Term) -> Option<String> {
    let variable = &document.design.variables[name];
    Some(match term {
        Term::Alias(target) => format!("var({})", names.properties.get(&target.alias)?.0),
        Term::Boolean(on) => on.to_string(),
        Term::Number(number) if names.properties[name].1 => number.to_string(),
        Term::Number(number) => format!("{number}px"),
        Term::Text(color) if variable.kind == VariableKind::Color => color.to_lowercase(),
        Term::Text(text) => quoted(text),
    })
}

fn selector(names: &Named, theme: &Theme) -> String {
    theme
        .iter()
        .filter_map(|(axis, value)| {
            Some(format!("[{}={}]", names.attributes.get(axis)?, quoted(value)))
        })
        .collect()
}

/// A stylesheet with every variable. A theme's block also has the variables that refer to one it
/// changes, so a themed layer inside another theme gets all of its values.
pub fn variables(document: &Document, names: &Named) -> String {
    let system = &document.design;
    if system.variables.is_empty() {
        return String::new();
    }
    let mut out = String::from(":root {\n");
    for (name, variable) in &system.variables {
        let default = variable.values.first().map(|entry| &entry.value);
        if let Some(value) = default.and_then(|term| value(document, names, name, term)) {
            let _ = writeln!(out, "  {}: {value};", names.properties[name].0);
        }
    }
    out.push_str("}\n");

    // Themes with values of their own, the general ones first.
    let mut themes: Vec<Theme> = Vec::new();
    let entries = system.variables.values().flat_map(|variable| &variable.values);
    for entry in entries.filter(|entry| !entry.theme.is_empty()) {
        if !themes.contains(&entry.theme) {
            themes.push(entry.theme.clone());
        }
        // A layer can go back to the first value inside another one.
        for axis in entry.theme.keys() {
            let first = system.themes.get(axis).and_then(|values| values.first());
            let rest = first.map(|first| Theme::from([(axis.clone(), first.clone())]));
            if let Some(rest) = rest.filter(|rest| !themes.contains(rest)) {
                themes.push(rest);
            }
        }
    }
    themes.sort_by_key(Theme::len);

    for theme in themes {
        let touches = |variable: &Variable| {
            let mut entries = variable.values.iter();
            entries.any(|entry| entry.theme.keys().any(|axis| theme.contains_key(axis)))
        };
        let mut changed: BTreeSet<&str> = system
            .variables
            .iter()
            .filter(|(_, variable)| touches(variable))
            .map(|(name, _)| name.as_str())
            .collect();
        loop {
            let follows = |variable: &Variable| match variable.pick(&theme) {
                Some(Term::Alias(target)) => changed.contains(target.alias.as_str()),
                _ => false,
            };
            let more: Vec<_> = system
                .variables
                .iter()
                .filter(|(name, variable)| !changed.contains(name.as_str()) && follows(variable))
                .map(|(name, _)| name.as_str())
                .collect();
            if more.is_empty() {
                break;
            }
            changed.extend(more);
        }
        let mut body = String::new();
        for name in changed {
            let term = system.variables[name].pick(&theme);
            if let Some(value) = term.and_then(|term| value(document, names, name, term)) {
                let _ = writeln!(body, "  {}: {value};", names.properties[name].0);
            }
        }
        if !body.is_empty() {
            let _ = write!(out, "\n{} {{\n{body}}}\n", selector(names, &theme));
        }
    }
    out
}

/// Tailwind's names for the colours, which follow the custom properties and so the theme.
pub fn tailwind_theme(document: &Document, names: &Named) -> String {
    let mut body = String::new();
    for (name, variable) in &document.design.variables {
        if variable.kind == VariableKind::Color {
            let property = &names.properties[name].0;
            let _ = writeln!(
                body,
                "  --color-{}: var({property});",
                property.trim_start_matches('-')
            );
        }
    }
    if body.is_empty() {
        String::new()
    } else {
        format!("@theme inline {{\n{body}}}\n")
    }
}
