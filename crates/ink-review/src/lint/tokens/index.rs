use std::collections::{BTreeMap, BTreeSet};

use ink_model::{
    ColorSpace, Document, Term, Theme, VariableKind, color_channels, parse_color, to_oklab,
};

pub(super) enum Match<'a> {
    Exact(Vec<&'a str>),
    Near(&'a str, f32),
    OffScale(&'a str, f32, f32),
}

pub(super) fn spacing(doc: &Document) -> BTreeSet<&str> {
    let bound: BTreeSet<_> = doc
        .nodes
        .values()
        .flat_map(|node| &node.design.bindings)
        .filter(|(path, _)| {
            matches!(
                path.as_str(),
                "layout.gap" | "layout.line_gap" | "layout.padding"
            ) || path.starts_with("layout.padding.")
        })
        .map(|(_, name)| name.as_str())
        .collect();
    doc.design
        .variables
        .iter()
        .filter_map(|(name, variable)| {
            let named = name.split(['/', '.']).any(|part| {
                let group = part.split(['-', '_']).next().unwrap_or_default();
                matches!(
                    group.to_ascii_lowercase().as_str(),
                    "space" | "spacing" | "gap" | "padding"
                )
            });
            (variable.kind == VariableKind::Number
                && !variable.unitless
                && (named || bound.contains(name.as_str())))
            .then_some(name.as_str())
        })
        .collect()
}

struct Color<'a> {
    name: &'a str,
    lab: [f32; 3],
    alpha: f32,
}

fn channels(code: &str, space: Option<ColorSpace>) -> ([f32; 3], f32) {
    let [r, g, b, alpha] = color_channels(code);
    (to_oklab([r, g, b], space), alpha)
}

#[derive(Default)]
pub(super) struct Index<'a> {
    exact: BTreeMap<String, Vec<&'a str>>,
    colors: Vec<Color<'a>>,
    scale: Vec<(&'a str, f32)>,
    space: Option<ColorSpace>,
    pub unresolved: Option<String>,
}

impl<'a> Index<'a> {
    pub fn new(
        doc: &'a Document,
        scale: &BTreeSet<&str>,
        theme: &Theme,
        space: Option<ColorSpace>,
    ) -> Self {
        let mut index = Self {
            space,
            ..Default::default()
        };
        for (name, variable) in &doc.design.variables {
            if variable.kind != VariableKind::Color && !scale.contains(name.as_str()) {
                continue;
            }
            match doc.design.resolve(name, theme) {
                Ok(Term::Text(code)) if variable.kind == VariableKind::Color => {
                    if let Some(code) = parse_color(code) {
                        let (lab, alpha) = channels(&code, space);
                        index.exact.entry(code).or_default().push(name);
                        index.colors.push(Color { name, lab, alpha });
                    }
                }
                Ok(Term::Number(n)) if n.is_finite() => index.scale.push((name, *n)),
                Err(error) => index.unresolved = Some(error),
                _ => index.unresolved = Some(format!("Check the type of {name}")),
            }
        }
        index.colors.sort_by(|a, b| a.lab[0].total_cmp(&b.lab[0]));
        index.scale.sort_by(|a, b| a.1.total_cmp(&b.1));
        index
    }

    pub fn lookup(&self, value: &Term) -> Option<Match<'a>> {
        match value {
            Term::Text(code) => self.color(code),
            Term::Number(value) => self.distance(*value),
            _ => None,
        }
    }

    fn color(&self, code: &str) -> Option<Match<'a>> {
        let code = parse_color(code)?;
        if let Some(names) = self.exact.get(&code) {
            return Some(Match::Exact(names.clone()));
        }
        // One approximate just-noticeable difference in OKLab, keeping alpha separate.
        const NEAR: f32 = 0.02;
        let ([l, a, b], alpha) = channels(&code, self.space);
        let start = self.colors.partition_point(|c| c.lab[0] < l - NEAR);
        self.colors[start..]
            .iter()
            .take_while(|c| c.lab[0] <= l + NEAR)
            .filter(|c| c.alpha == alpha)
            .filter_map(|c| {
                let [cl, ca, cb] = c.lab;
                let distance = ((l - cl).powi(2) + (a - ca).powi(2) + (b - cb).powi(2)).sqrt();
                (distance <= NEAR).then_some((c.name, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(b.0)))
            .map(|(name, distance)| Match::Near(name, distance))
    }

    fn distance(&self, value: f32) -> Option<Match<'a>> {
        let at = self.scale.partition_point(|(_, n)| *n < value);
        let names: Vec<_> = self.scale[at..]
            .iter()
            .take_while(|(_, n)| *n == value)
            .map(|(name, _)| *name)
            .collect();
        if !names.is_empty() {
            return Some(Match::Exact(names));
        }
        self.scale[at.saturating_sub(1)..]
            .iter()
            .take(2)
            .min_by(|a, b| (a.1 - value).abs().total_cmp(&(b.1 - value).abs()))
            .map(|(name, n)| Match::OffScale(name, *n, (*n - value).abs()))
    }
}
