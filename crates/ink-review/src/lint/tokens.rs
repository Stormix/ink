//! Token matches use the theme at the layer. Binding previews cover every reachable theme.

mod index;
mod inventory;

use std::collections::{BTreeMap, BTreeSet};

use ink_model::{Command, Document, Term, Theme, VariableKind, property_kind};
use serde::{Deserialize, Serialize};

use super::{Coverage, Finding, Report};
use index::{Index, Match};
pub use inventory::{PaintUse, paints, themes};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub theme: Theme,
    pub before: Term,
    pub after: Term,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub document: String,
    pub revision: u64,
    pub id: String,
    pub property: String,
    pub token: String,
    pub preview: Vec<Preview>,
}

fn plan(
    doc: &Document,
    layer: &inventory::Layer<'_>,
    property: &str,
    before: &Term,
    token: &str,
) -> Result<Fix, String> {
    let variable = &doc.design.variables[token];
    let mut preview = Vec::new();
    for theme in inventory::combinations(doc, &layer.pinned)? {
        let after = doc.design.resolve(token, &theme)?;
        if property_kind(property) != Some(variable.kind)
            || !after.suits(variable.kind)
            || matches!(after, Term::Number(n) if n.abs() > 10_000_000. || (*n < 0. && property.starts_with("layout.padding")))
        {
            return Err(format!("{token} cannot set {property} in every theme"));
        }
        preview.push(Preview {
            theme,
            before: before.clone(),
            after: after.clone(),
        });
    }
    Ok(Fix {
        document: doc.id.clone(),
        revision: doc.revision,
        id: layer.node.id.clone(),
        property: property.into(),
        token: token.into(),
        preview,
    })
}

const EXACT: &str = "token_exact";
const NEAR: &str = "token_near";
const OFF_SCALE: &str = "spacing_off_scale";

fn describe(hit: Match<'_>, value: &Term) -> (&'static str, f32, String) {
    match hit {
        Match::Exact(names) => {
            let message = if names.len() == 1 {
                format!("{value} matches {}", names[0])
            } else {
                format!(
                    "{value} matches several variables. Choose from {}",
                    names.join(", ")
                )
            };
            (EXACT, 0., message)
        }
        Match::Near(name, distance) => (NEAR, distance, format!("{value} is close to {name}")),
        Match::OffScale(name, nearest, distance) => (
            OFF_SCALE,
            distance,
            format!("{value} px is off scale. The nearest value is {name} ({nearest} px)"),
        ),
    }
}

pub fn check(doc: &Document, roots: &[String], report: &mut Report) {
    scan(doc, roots, report, &BTreeMap::new());
}

/// Return every compatible exact match for a designer to choose from.
pub fn choices(doc: &Document, id: &str, property: &str) -> Vec<Fix> {
    scan(
        doc,
        &[id.into()],
        &mut Report::default(),
        &BTreeMap::from([((id, property), None)]),
    )
}

/// Collect ambiguous bindings in one traversal when opening a grouped preview.
pub fn alternatives(doc: &Document, report: &Report) -> Vec<Fix> {
    let requests: BTreeMap<_, _> = report
        .findings
        .iter()
        .filter(|f| f.rule == EXACT && f.fix.is_none())
        .map(|f| ((f.id.as_str(), f.property.as_str()), None))
        .collect();
    if requests.is_empty() {
        return vec![];
    }
    let roots: Vec<_> = requests.keys().map(|(id, _)| id.to_string()).collect();
    scan(doc, &roots, &mut Report::default(), &requests)
}

// An explicit request either lists all choices for a property or rechecks one selected token.
fn scan(
    doc: &Document,
    roots: &[String],
    report: &mut Report,
    requests: &BTreeMap<(&str, &str), Option<&str>>,
) -> Vec<Fix> {
    let scale = index::spacing(doc);
    let colors = doc
        .design
        .variables
        .values()
        .any(|v| v.kind == VariableKind::Color);
    let mut indices = BTreeMap::new();
    let mut selected = Vec::new();
    let mut skipped = None;
    let mut incomplete = None;
    let base = doc.design.base_theme();
    let result = inventory::visit(doc, roots, |layer| {
        let id = layer.node.id.as_str();
        let mut theme = base.clone();
        theme.extend(layer.pinned.clone());
        let space = layer.node.appearance.color_space;
        let index = indices
            .entry((theme.clone(), space.is_some()))
            .or_insert_with(|| Index::new(doc, &scale, &theme, space));
        if let Some(error) = &index.unresolved {
            incomplete = Some(error.clone());
        }
        layer.literals(|property, value| {
            let request = requests.get(&(id, property));
            if !requests.is_empty() && request.is_none() {
                return;
            }
            let Some(hit) = index.lookup(&value) else {
                return;
            };
            let mut fix = None;
            if let Match::Exact(names) = &hit
                && !layer.locked
                && (names.len() == 1 || request.is_some())
            {
                for &name in names {
                    if let Some(Some(chosen)) = request
                        && *chosen != name
                    {
                        continue;
                    }
                    match plan(doc, &layer, property, &value, name) {
                        Ok(candidate) if request.is_some() => selected.push(candidate),
                        Ok(candidate) => fix = Some(candidate),
                        Err(reason) => skipped = Some(reason),
                    }
                }
            }
            if requests.is_empty() {
                let (rule, magnitude, message) = describe(hit, &value);
                report.findings.push(Finding {
                    rule: rule.into(),
                    id: id.into(),
                    property: property.into(),
                    theme: theme.clone(),
                    magnitude,
                    message,
                    fix,
                    ..Default::default()
                });
            }
        });
    });
    if let Err(error) = result {
        incomplete = Some(error);
    }
    let missing = (!colors && scale.is_empty()).then(|| "No color or spacing variables".to_owned());
    for (check, reason) in [
        (EXACT, missing.clone()),
        (NEAR, (!colors).then(|| "No color variables".into())),
        (
            OFF_SCALE,
            scale.is_empty().then(|| "No spacing scale".into()),
        ),
        ("token_preview", skipped.or(missing)),
    ] {
        report.coverage.push(Coverage {
            check: check.into(),
            skipped: incomplete.clone().or(reason),
        });
    }
    selected
}

/// Recheck the selection against the live document. Submit the commands as one batch at
/// the preview revision through the caller's normal permission and history checks.
pub fn apply(doc: &Document, fixes: &[Fix]) -> Result<Vec<Command>, String> {
    if fixes.is_empty() {
        return Err("Choose a binding to apply".into());
    }
    let mut requests = BTreeMap::new();
    let mut roots = BTreeSet::new();
    for fix in fixes {
        if fix.document != doc.id || fix.revision != doc.revision {
            return Err("The design changed. Review the bindings again".into());
        }
        let key = (fix.id.as_str(), fix.property.as_str());
        if requests.insert(key, Some(fix.token.as_str())).is_some() {
            return Err(format!(
                "Choose one variable for {} on {}",
                fix.property, fix.id
            ));
        }
        roots.insert(fix.id.clone());
    }
    let roots: Vec<_> = roots.into_iter().collect();
    let checked = scan(doc, &roots, &mut Report::default(), &requests);
    let current: BTreeMap<_, _> = checked
        .iter()
        .map(|fix| ((&fix.id, &fix.property), fix))
        .collect();
    if fixes
        .iter()
        .any(|fix| current.get(&(&fix.id, &fix.property)).copied() != Some(fix))
    {
        return Err("A binding is no longer available. Review the selection again".into());
    }
    let choices: Vec<_> = fixes
        .iter()
        .map(|fix| (fix.id.as_str(), fix.property.as_str(), fix.token.as_str()))
        .collect();
    bind(doc, &choices)
}

/// Combine revalidated (layer, property, variable) choices into one edit. The caller
/// checks the preview revision and direct targets. This also checks indirect overrides.
pub fn bind(doc: &Document, choices: &[(&str, &str, &str)]) -> Result<Vec<Command>, String> {
    let requested: BTreeSet<_> = choices.iter().map(|&(id, path, _)| (id, path)).collect();
    if requested.len() != choices.len() {
        return Err("Choose one variable per property".into());
    }
    let mut commands = Vec::new();
    let mut pages = BTreeSet::new();
    let mut pins = Vec::new();
    let mut pin_targets = BTreeSet::new();
    for &(id, property, token) in choices {
        let owner = id.split('/').next().unwrap_or(id);
        let layer = doc
            .nodes
            .get(owner)
            .ok_or_else(|| format!("There is no layer {owner}"))?;
        pages.insert(&layer.page_id);
        // Document::bind emits the binding first, then clears inherited bindings on
        // instances with local values. An explicit choice for that override wins.
        let mut primary = true;
        for command in doc.bind(id, property, Some(token))? {
            if matches!(command, Command::DocumentScope) {
                continue;
            }
            if primary {
                commands.push(command);
                primary = false;
            } else if let Command::Override { id, target, .. } = &command {
                let path = if doc.nodes[id].master.as_ref() == Some(target) {
                    id.clone()
                } else {
                    format!("{id}/{target}")
                };
                if !requested.contains(&(path.as_str(), property)) {
                    pin_targets.insert(path);
                    pins.push(command);
                }
            }
        }
    }
    if !pins.is_empty() {
        let targets = pin_targets.iter().cloned().collect::<Vec<_>>();
        inventory::visit(doc, &targets, |layer| {
            if !layer.locked {
                pin_targets.remove(&layer.node.id);
            }
        })?;
        if let Some(id) = pin_targets.first() {
            return Err(format!("Unlock {id} before changing its component binding"));
        }
    }
    if !pins.is_empty() || pages.len() > 1 {
        commands.insert(0, Command::DocumentScope);
    }
    commands.extend(pins);
    Ok(commands)
}
