use std::fmt;

use ink_model::{Document, Kind, Node, StyleKind, Term};
use ink_scene::{Item, Scene};
use serde::{Deserialize, Serialize};

use super::public;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Token {
    property: String,
    name: String,
    aliases: Vec<String>,
    value: Option<Term>,
}

impl fmt::Display for Token {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{} = {}", self.property, self.name)?;
        for alias in &self.aliases {
            write!(out, " → {alias}")?;
        }
        match &self.value {
            Some(Term::Text(text)) => write!(out, " ({text:?})"),
            Some(value) => write!(out, " ({value})"),
            None => write!(out, " (missing value)"),
        }
    }
}

pub(super) fn used(doc: &Document, scene: &Scene, item: &Item) -> Vec<Token> {
    let node = &item.node;
    let mut bindings = node.design.bindings.clone();
    for (kind, name) in &node.design.styles {
        let Some(style) = doc.design.styles.get(name) else {
            continue;
        };
        for (path, name) in &style.bindings {
            let property = match kind {
                StyleKind::Text if node.kind == Kind::Text => path.clone(),
                StyleKind::Text => continue,
                StyleKind::Effects => {
                    let Some((index, part)) = path.split_once('.') else {
                        continue;
                    };
                    let Ok(index) = index.parse() else { continue };
                    node.effect_property(index, part)
                }
            };
            if let Some(key) = kind.covering(&property)
                && node.design.local.get(key) != Some(&true)
            {
                bindings.entry(property).or_insert_with(|| name.clone());
            }
        }
    }
    if bindings.is_empty() {
        return Vec::new();
    }
    let mut theme = doc.design.base_theme();
    let ancestry = std::iter::successors(Some(item), |layer| scene.get(layer.parent.as_deref()?));
    for layer in ancestry.collect::<Vec<_>>().into_iter().rev() {
        theme.extend(layer.node.design.theme.clone());
    }
    let mut tokens = Vec::new();
    for (property, name) in &bindings {
        if !shown(node, property) {
            continue;
        }
        let mut token = Token {
            property: public(property),
            name: public(name),
            aliases: Vec::new(),
            value: None,
        };
        let mut key = name.as_str();
        for _ in 0..=doc.design.variables.len() {
            match doc.design.variables.get(key).and_then(|v| v.pick(&theme)) {
                Some(Term::Alias(next)) => {
                    key = &next.alias;
                    token.aliases.push(public(key));
                }
                value => {
                    token.value = match value {
                        Some(Term::Text(text)) => Some(Term::Text(public(text))),
                        other => other.cloned(),
                    };
                    break;
                }
            }
        }
        tokens.push(token);
    }
    tokens
}

// Bindings survive when their paint is hidden or removed.
fn shown(node: &Node, path: &str) -> bool {
    let look = &node.appearance;
    let index = |rest: &str| rest.split('.').next()?.parse::<usize>().ok();
    if path == "fill" || path.starts_with("fill.") || path.starts_with("appearance.fill.") {
        return node.fill.is_some() && look.fill.visible && look.fill.opacity > 0.;
    }
    if path.starts_with("shadow.") || path.starts_with("appearance.shadow.") {
        return node.shadow.is_some() && look.shadow.visible && look.shadow.opacity > 0.;
    }
    if let Some(rest) = path.strip_prefix("appearance.effects.") {
        return index(rest)
            .and_then(|i| look.effects.get(i))
            .is_some_and(|e| e.visible);
    }
    if let Some(rest) = path.strip_prefix("appearance.fills.") {
        return index(rest)
            .and_then(|i| look.fills.get(i))
            .is_some_and(|p| p.visible && p.opacity > 0. && p.pattern.is_none());
    }
    if let Some(rest) = path.strip_prefix("appearance.stroke.paints.") {
        return node.stroke.is_some()
            && index(rest)
                .and_then(|i| look.stroke.paints.get(i))
                .is_some_and(|p| p.visible && p.opacity > 0. && p.pattern.is_none());
    }
    if path == "stroke.color" || path.starts_with("appearance.stroke.base.") {
        return node.stroke.is_some() && look.stroke.base.visible && look.stroke.base.opacity > 0.;
    }
    if path.starts_with("stroke.") || path.starts_with("appearance.stroke.") {
        return node.stroke_style().is_some();
    }
    if path == "text" || path.starts_with("font_") || path.starts_with("typography.") {
        return node.kind == Kind::Text;
    }
    true
}
