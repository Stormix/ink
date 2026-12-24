//! Prepares schema JSON for conversion: checks the version and IDs, resolves variables and turns
//! every instance Ink cannot express into ordinary layers.

use crate::report::Report;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub type Object = Map<String, Value>;
pub type Theme = BTreeMap<String, String>;

const MAX_DEPTH: usize = 64;
const MAX_LAYERS: usize = 100_000;

/// Checks the schema version and returns its minor part.
pub fn check_version(document: &Object, report: &mut Report) -> Result<u32, String> {
    let version = document
        .get("version")
        .and_then(Value::as_str)
        .ok_or("The file has no Pen schema version")?;
    let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
    match (
        major.parse::<u32>(),
        minor.split('.').next().unwrap_or("").parse::<u32>(),
    ) {
        (Ok(2), Ok(minor)) => {
            if minor > 28 {
                report.note(format!(
                    "The file uses Pen schema {version}, which is newer than the {} that Ink \
                     knows. Compare the result with the original",
                    crate::SCHEMA
                ));
            } else if version != crate::SCHEMA && version != crate::BRIDGE_SCHEMA {
                report.note(format!(
                    "The file uses the older Pen schema {version}, and a copy saved for Pen will \
                     use {}",
                    crate::SCHEMA
                ));
            }
            Ok(minor)
        }
        _ => Err(format!(
            "Pen schema {version} is not supported. Ink reads {}",
            crate::SCHEMA
        )),
    }
}

pub struct Variables {
    values: Object,
    /// First value of every theme axis.
    defaults: Theme,
}

impl Variables {
    pub fn new(document: &Object) -> Self {
        let defaults = document
            .get("themes")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(axis, values)| Some((axis.clone(), values.get(0)?.as_str()?.to_owned())))
            .collect();
        let values = document
            .get("variables")
            .and_then(Value::as_object)
            .cloned();
        Self {
            values: values.unwrap_or_default(),
            defaults,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn values(&self) -> &Object {
        &self.values
    }

    pub fn defaults(&self) -> &Theme {
        &self.defaults
    }

    /// The variable a value refers to, when there is one.
    pub fn name<'v>(&self, value: &'v Value) -> Option<&'v str> {
        let name = value.as_str()?.strip_prefix('$')?;
        self.values.contains_key(name).then_some(name)
    }

    /// The variable's value in a theme. `None` when `name` is not a variable reference.
    pub fn resolve(&self, reference: &str, theme: &Theme) -> Option<Value> {
        let mut name = reference.strip_prefix('$')?.to_owned();
        for _ in 0..32 {
            let value = self.values.get(&name)?.get("value")?;
            let value = match value.as_array() {
                Some(options) => options
                    .iter()
                    .rev()
                    .find(|option| self.matches(option, theme))
                    .or(options.first())?
                    .get("value")?,
                None => value,
            };
            match value.as_str().and_then(|text| text.strip_prefix('$')) {
                Some(next) if self.values.contains_key(next) => name = next.to_owned(),
                _ => return Some(value.clone()),
            }
        }
        None
    }

    fn matches(&self, option: &Value, theme: &Theme) -> bool {
        option
            .get("theme")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .all(|(axis, value)| {
                theme
                    .get(axis)
                    .or(self.defaults.get(axis))
                    .map(String::as_str)
                    == value.as_str()
            })
    }
}

pub fn text<'a>(object: &'a Object, key: &str) -> &'a str {
    object.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn children(object: &Object) -> &[Value] {
    object
        .get("children")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn children_mut(object: &mut Object) -> impl Iterator<Item = &mut Object> {
    object
        .get_mut("children")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
}

/// The new layers an instance puts in place of its component's.
fn replaced_mut(instance: &mut Object) -> impl Iterator<Item = &mut Value> {
    instance
        .get_mut("descendants")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|patches| patches.values_mut())
        .flat_map(|patch| {
            let whole = patch.get("type").is_some();
            let (own, inside) = if whole {
                (Some(patch), None)
            } else {
                (
                    None,
                    patch.get_mut("children").and_then(Value::as_array_mut),
                )
            };
            own.into_iter().chain(inside.into_iter().flatten())
        })
}

/// Calls `f` for every layer, including the ones instances bring along.
pub fn each_layer(value: &mut Value, f: &mut impl FnMut(&mut Object)) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    f(object);
    if let Some(list) = object.get_mut("children").and_then(Value::as_array_mut) {
        list.iter_mut().for_each(|child| each_layer(child, f));
    }
    replaced_mut(object).for_each(|child| each_layer(child, f));
}

/// Gives every layer an ID of its own. References keep meaning the first layer with an ID.
pub fn check_ids(roots: &mut [Value], report: &mut Report) -> Result<(), String> {
    fn visit(
        value: &mut Value,
        seen: &mut HashSet<String>,
        report: &mut Report,
        depth: usize,
    ) -> Result<(), String> {
        let object = value.as_object_mut().ok_or("A layer is not an object")?;
        if depth > MAX_DEPTH || seen.len() > MAX_LAYERS {
            return Err("The document has too many or too deeply nested layers".into());
        }
        let id = text(object, "id").to_owned();
        let usable = !id.trim().is_empty()
            && id.len() <= 200
            && !id.contains(|c: char| c == '/' || c.is_control());
        if !usable || seen.contains(&id) {
            let mut fresh = Uuid::new_v4().to_string();
            if usable {
                // `same_layer` still finds it by its own ID.
                fresh = format!("{fresh}~{id}");
            }
            if !id.is_empty() {
                report.add(
                    "Layers with a repeated or unusable ID got a new one",
                    &label(object),
                );
            }
            object.insert("id".into(), fresh.into());
        }
        seen.insert(text(object, "id").to_owned());
        if let Some(list) = object.get_mut("children").and_then(Value::as_array_mut) {
            list.iter_mut()
                .try_for_each(|child| visit(child, seen, report, depth + 1))?;
        }
        replaced_mut(object).try_for_each(|child| visit(child, seen, report, depth + 1))
    }
    let mut seen = HashSet::new();
    roots
        .iter_mut()
        .try_for_each(|root| visit(root, &mut seen, report, 0))
}

fn index(object: &Object, out: &mut HashMap<String, Object>) {
    out.insert(text(object, "id").to_owned(), object.clone());
    for child in children(object).iter().filter_map(Value::as_object) {
        index(child, out);
    }
}

/// Matches an id, the original id of a detached layer, or a unique name.
pub fn same_layer(id: &str, wanted: &str) -> bool {
    id == wanted
        || id
            .strip_suffix(wanted)
            .is_some_and(|prefix| prefix.ends_with('~'))
}

fn find<'a>(root: &'a mut Object, wanted: &str) -> Option<&'a mut Object> {
    fn locate(
        object: &Object,
        path: &mut Vec<usize>,
        test: &dyn Fn(&Object) -> bool,
        found: &mut Vec<Vec<usize>>,
    ) {
        for (index, child) in children(object).iter().enumerate() {
            let Some(child) = child.as_object() else {
                continue;
            };
            path.push(index);
            if test(child) {
                found.push(path.clone());
            }
            locate(child, path, test, found);
            path.pop();
        }
    }
    let mut found = Vec::new();
    locate(
        root,
        &mut vec![],
        &|layer| same_layer(text(layer, "id"), wanted),
        &mut found,
    );
    if found.is_empty() {
        locate(
            root,
            &mut vec![],
            &|layer| text(layer, "name") == wanted,
            &mut found,
        );
    }
    let [path] = found.as_slice() else {
        return None;
    };
    let mut object = root;
    for index in path {
        object = object
            .get_mut("children")?
            .get_mut(*index)?
            .as_object_mut()?;
    }
    Some(object)
}

/// Turns instances that replace all of their component's layers into ordinary layers.
pub struct Detacher<'a> {
    originals: HashMap<String, Object>,
    report: &'a mut Report,
    budget: usize,
}

impl<'a> Detacher<'a> {
    pub fn new(roots: &[Value], report: &'a mut Report) -> Self {
        let mut originals = HashMap::new();
        for root in roots.iter().filter_map(Value::as_object) {
            index(root, &mut originals);
        }
        Self {
            originals,
            report,
            budget: MAX_LAYERS,
        }
    }

    pub fn run(&mut self, value: &mut Value, depth: usize) -> Result<(), String> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("The document has too many layers")?;
        if depth > MAX_DEPTH {
            return Err("Components contain themselves or are nested too deeply".into());
        }
        let Some(object) = value.as_object_mut() else {
            return Ok(());
        };
        if text(object, "type") == "ref" && self.is_structural(object) {
            let name = label(object);
            *object = self.detach(object, depth)?;
            self.report.add(
                "An instance with all of its layers replaced became ordinary layers",
                &name,
            );
        }
        if let Some(list) = object.get_mut("children").and_then(Value::as_array_mut) {
            list.iter_mut()
                .try_for_each(|child| self.run(child, depth + 1))?;
        }
        replaced_mut(object).try_for_each(|child| self.run(child, depth + 1))
    }

    /// Whether the instance replaces everything at its root, which an Ink instance cannot.
    fn is_structural(&self, instance: &Object) -> bool {
        self.originals.contains_key(text(instance, "ref")) && instance.contains_key("children")
    }

    fn detach(&mut self, instance: &Object, depth: usize) -> Result<Object, String> {
        if depth > MAX_DEPTH {
            return Err("Components contain themselves or are nested too deeply".into());
        }
        let source = self
            .originals
            .get(text(instance, "ref"))
            .cloned()
            .unwrap_or_default();
        let mut tree = if text(&source, "type") == "ref" {
            self.detach(&source, depth + 1)?
        } else {
            source
        };
        tree.remove("reusable");
        for (key, value) in instance {
            if !matches!(key.as_str(), "type" | "ref" | "descendants") {
                tree.insert(key.clone(), value.clone());
            }
        }
        for (key, patch) in instance
            .get("descendants")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if !apply(&mut tree, key, patch) {
                self.report.add(
                    format!("Override target {key} was not found"),
                    &label(instance),
                );
            }
        }
        let prefix = text(instance, "id").to_owned();
        for child in children_mut(&mut tree) {
            rename(child, &prefix);
        }
        Ok(tree)
    }
}

pub fn label(object: &Object) -> String {
    let name = text(object, "name");
    if name.is_empty() {
        text(object, "id").to_owned()
    } else {
        name.to_owned()
    }
}

fn rename(object: &mut Object, prefix: &str) {
    let id = match text(object, "id") {
        "" => Uuid::new_v4().to_string(),
        id => format!("{prefix}~{id}"),
    };
    object.insert("id".into(), id.into());
    object.remove("reusable");
    for child in children_mut(object) {
        rename(child, prefix);
    }
}

fn apply(root: &mut Object, key: &str, patch: &Value) -> bool {
    let Some(patch) = patch.as_object() else {
        return false;
    };
    let mut object = root;
    let mut segments = key.split('/');
    while let Some(segment) = segments.next() {
        let Some(next) = find(object, segment) else {
            return false;
        };
        let rest: Vec<_> = segments.clone().collect();
        if text(next, "type") == "ref" && !rest.is_empty() {
            let nested = next
                .entry("descendants")
                .or_insert_with(|| Object::new().into());
            let Some(nested) = nested.as_object_mut() else {
                return false;
            };
            let slot = nested
                .entry(rest.join("/"))
                .or_insert_with(|| Object::new().into());
            match slot.as_object_mut() {
                Some(existing) if !patch.contains_key("type") => existing.extend(patch.clone()),
                _ => *slot = patch.clone().into(),
            }
            return true;
        }
        object = next;
    }
    if patch.contains_key("type") {
        let id = object.get("id").cloned();
        *object = patch.clone();
        if let Some(id) = id {
            object.entry("id").or_insert(id);
        }
    } else {
        object.extend(patch.clone());
    }
    true
}
