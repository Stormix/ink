//! Three-way sync of authored DTCG inputs and the variables a theme derives from them.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use ink_model::{Batch, Document, Term, ThemedValue, Variable, VariableKind, set_design};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{Owner, storage::write_own};

pub type Variables = BTreeMap<String, Variable>;
type Values = BTreeMap<String, Vec<ThemedValue>>;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Baseline {
    document: String,
    values: Values,
}

pub struct Plan {
    pub baseline: Baseline,
    pub patch: Variables,
    pub source: Option<String>,
    pub changes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub id: String,
    pub base: Vec<ThemedValue>,
    pub ink: Vec<ThemedValue>,
    pub code: Vec<ThemedValue>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflicts(pub Vec<Conflict>);

impl fmt::Display for Conflicts {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "Resolve the conflicting values before syncing:\n{}",
            json!(self)
        )
    }
}

impl std::error::Error for Conflicts {}

// Variable origins survive renames. Resolve both sides of aliases in the same namespace.
fn names(doc: &Document) -> Result<BTreeMap<String, String>> {
    let mut ids = BTreeMap::new();
    for (name, var) in &doc.design.variables {
        let id = var.origin.as_ref().unwrap_or(name);
        ensure!(
            ids.insert(id.clone(), name.clone()).is_none(),
            "Ambiguous token origin {id}"
        );
    }
    Ok(ids)
}

fn remap(values: &[ThemedValue], names: &BTreeMap<String, String>) -> Vec<ThemedValue> {
    let mut result = values.to_vec();
    for item in &mut result {
        if let Term::Alias(a) = &mut item.value
            && let Some(name) = names.get(&a.alias)
        {
            a.alias.clone_from(name);
        }
    }
    result
}

fn write_value(file: &mut Value, id: &str, values: &[ThemedValue]) -> Result<()> {
    let [single] = values else {
        bail!("{id} needs one unthemed value")
    };
    ensure!(single.theme.is_empty(), "{id} needs an unthemed value");
    let token = file
        .pointer_mut(&format!("/{id}"))
        .context("Missing input token")?;
    let value = match (&single.value, token["$type"].as_str()) {
        (Term::Alias(to), _) if to.alias.starts_with("input/") => {
            json!(format!("{{{}}}", to.alias.replace('/', ".")))
        }
        (Term::Number(n), Some("dimension")) => {
            json!({"unit":"px","value":n.to_string().parse::<Value>()?})
        }
        (Term::Number(n), Some("number" | "fontWeight")) => n.to_string().parse::<Value>()?,
        (Term::Text(rgb), Some("color")) => {
            ensure!(
                rgb.len() == 7 && rgb.is_ascii() && rgb.starts_with('#'),
                "{id} needs an opaque sRGB color"
            );
            let mut channels = Vec::new();
            for i in [1, 3, 5] {
                let v = u8::from_str_radix(&rgb[i..i + 2], 16)?;
                channels.push((v as f64 / 255. * 1e6).round() / 1e6);
            }
            json!({"colorSpace":"srgb", "components":channels})
        }
        _ => bail!("Unsupported edit to {id}"),
    };
    token["$value"] = value;
    Ok(())
}

fn formatted(value: &Value, depth: usize) -> String {
    let Some(map) = value.as_object().filter(|v| !v.contains_key("$value")) else {
        return value.to_string();
    };
    let indent = "  ".repeat(depth);
    let lines: Vec<_> = map
        .iter()
        .map(|(key, v)| format!("{indent}  {}: {}", json!(key), formatted(v, depth + 1)))
        .collect();
    format!("{{\n{}\n{indent}}}", lines.join(",\n"))
}

pub fn plan(
    doc: &Document,
    source: &str,
    base: Option<&Baseline>,
    resolve: impl Fn(&str) -> Result<Variables>,
) -> Result<Plan> {
    reviewed_plan(doc, source, base, resolve, None)
}

fn reviewed_plan(
    doc: &Document,
    source: &str,
    base: Option<&Baseline>,
    resolve: impl Fn(&str) -> Result<Variables>,
    review: Option<(&Conflicts, &BTreeSet<String>)>,
) -> Result<Plan> {
    let ids = names(doc)?;
    let reverse = ids.iter().map(|(k, v)| (v.clone(), k.clone())).collect();
    let mut code = resolve(source)?;
    ensure!(!code.is_empty(), "No managed variables");
    if let Some(base) = base {
        ensure!(
            base.document == doc.id,
            "The baseline belongs to another document"
        );
        for id in base.values.keys() {
            ensure!(
                code.contains_key(id),
                "Removed token {id}. Migrate its references before syncing"
            );
            ensure!(
                ids.contains_key(id),
                "Missing {id} in Ink. Restore it before syncing"
            );
        }
    }
    for id in ids.keys().filter(|key| key.starts_with("input/")) {
        ensure!(code.contains_key(id), "Unknown authored input {id}");
    }
    let mut file: Value = serde_json::from_str(source.trim_start_matches('\u{feff}'))?;
    let mut changes = vec![];
    let mut conflicts = vec![];
    let mut edited = Values::new();
    for (id, variable) in &code {
        let Some(name) = ids.get(id) else {
            ensure!(
                !doc.design.variables.contains_key(id),
                "The name {id} is already in use"
            );
            continue;
        };
        let local = &doc.design.variables[name];
        ensure!(variable.kind == local.kind, "Type changed for {id}");
        ensure!(variable.unitless == local.unitless, "Unit changed for {id}");
        let mut here = remap(&local.values, &reverse);
        if variable.kind == VariableKind::Color {
            for entry in &mut here {
                if let Term::Text(hex) = &mut entry.value {
                    hex.make_ascii_uppercase();
                }
            }
        }
        let old = base.and_then(|b| b.values.get(id));
        if here == variable.values || old == Some(&here) {
            continue;
        }
        ensure!(
            id.starts_with("input/"),
            "{name} is computed. Edit its input instead. {}",
            variable.description
        );
        if old != Some(&variable.values) {
            conflicts.push(Conflict {
                id: id.clone(),
                base: old.cloned().unwrap_or_default(),
                code: variable.values.clone(),
                ink: here.clone(),
            });
            if !review.is_some_and(|(_, keep_ink)| keep_ink.contains(id)) {
                continue;
            }
        }
        write_value(&mut file, id, &here).with_context(|| format!("Cannot sync {name}"))?;
        changes.push(format!("Ink → code  {name}"));
        edited.insert(id.clone(), here);
    }
    if conflicts.is_empty() {
        ensure!(
            review.is_none(),
            "These conflicts no longer exist. Sync again"
        );
    } else if !review.is_some_and(|(previous, _)| previous.0 == conflicts) {
        return Err(Conflicts(conflicts).into());
    } else if let Some((_, keep)) = review {
        ensure!(
            keep.iter()
                .all(|id| conflicts.iter().any(|entry| &entry.id == id)),
            "Unknown conflict choice"
        );
    }
    let source = if edited.is_empty() {
        None
    } else {
        let text = formatted(&file, 0) + "\n";
        code = resolve(&text)?;
        for (id, values) in edited {
            ensure!(
                code.get(&id).is_some_and(|v| v.values == values),
                "Lossy conversion of {id}"
            );
        }
        Some(text)
    };
    let mut baseline = Baseline {
        document: doc.id.clone(),
        values: Values::new(),
    };
    let mut patch = Variables::new();
    for (id, mut desired) in code {
        baseline.values.insert(id.clone(), desired.values.clone());
        desired.values = remap(&desired.values, &ids);
        let name = ids.get(&id).unwrap_or(&id);
        if let Some(here) = doc.design.variables.get(name) {
            if here.values == desired.values {
                continue;
            }
            desired.origin.clone_from(&here.origin);
            desired.description.clone_from(&here.description);
        }
        changes.push(format!("Code → Ink  {name}"));
        patch.insert(name.clone(), desired);
    }
    Ok(Plan {
        baseline,
        patch,
        source,
        changes,
    })
}

pub enum Action<'a> {
    Check(&'a Document),
    Sync(&'a Owner),
    Initialize(&'a Owner),
    Resolve(&'a Owner, &'a Conflicts, &'a BTreeSet<String>),
}

pub fn run(
    action: Action<'_>,
    tokens: &Path,
    baseline: &Path,
    resolve: impl Fn(&str) -> Result<Variables>,
) -> Result<Vec<String>> {
    let source = fs::read_to_string(tokens)?;
    let previous = match fs::read(baseline) {
        Ok(data) => Some(serde_json::from_slice::<Baseline>(&data)?),
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && matches!(action, Action::Initialize(_)) =>
        {
            None
        }
        Err(e) => return Err(e).context("Cannot read the last synchronized token values"),
    };
    ensure!(
        previous.is_none() || !matches!(action, Action::Initialize(_)),
        "Baseline already exists"
    );
    let snapshot;
    let doc = match action {
        Action::Check(doc) => doc,
        Action::Sync(owner) | Action::Initialize(owner) | Action::Resolve(owner, ..) => {
            snapshot = owner.snapshot();
            snapshot.document.as_ref()
        }
    };
    let review = match action {
        Action::Resolve(_, seen, keep) => Some((seen, keep)),
        _ => None,
    };
    let mut update = reviewed_plan(doc, &source, previous.as_ref(), resolve, review)?;
    let advance = previous.as_ref() != Some(&update.baseline);
    if advance && update.changes.is_empty() {
        update
            .changes
            .push("Record converged token values".to_owned());
    }
    let owner = match action {
        Action::Check(_) => {
            ensure!(
                update.changes.is_empty(),
                "Token drift:\n{}",
                update.changes.join("\n")
            );
            return Ok(vec![]);
        }
        Action::Sync(owner) | Action::Initialize(owner) | Action::Resolve(owner, ..) => owner,
    };
    if update.changes.is_empty() {
        return Ok(vec![]);
    }
    let unchanged = |expected: &str| -> Result<()> {
        ensure!(
            fs::read_to_string(tokens)? == expected,
            "Token file changed during sync"
        );
        if let Some(base) = &previous {
            ensure!(
                serde_json::from_slice::<Baseline>(&fs::read(baseline)?)? == *base,
                "Baseline changed during sync"
            );
        } else {
            ensure!(!baseline.try_exists()?, "Baseline was just created");
        }
        Ok(())
    };
    unchanged(&source)?;
    ensure!(
        owner.revision() == doc.revision && !owner.dirty(),
        "Save the current Ink revision before syncing"
    );
    // Code goes first. An interrupted write becomes a one-sided or equal edit on retry.
    if let Some(next) = &update.source {
        write_own(tokens, next.as_bytes())?
    }
    let next = update.source.as_deref().unwrap_or(&source);
    if !update.patch.is_empty() {
        unchanged(next)?;
        let change = owner.apply_on(
            &doc.pages[0].id,
            Batch {
                author: "design-sync".into(),
                request_id: Uuid::new_v4().to_string(),
                label: "Sync design tokens".into(),
                base_revision: doc.revision,
                commands: vec![set_design(json!({"variables":update.patch}))],
            },
        )?;
        ensure!(
            owner.save_revision()? == change.revision,
            "Ink changed while syncing. Retry"
        );
    }
    unchanged(next)?;
    if advance {
        let data = formatted(&json!(update.baseline), 0) + "\n";
        write_own(baseline, data.as_bytes())?;
    }
    Ok(update.changes)
}
