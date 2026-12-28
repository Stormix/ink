//! Copies the libraries a Pen file links to into the document.
//!
//! Pen gives a library's layers, variables and theme axes its alias as a prefix, as in `ui:button`
//! and `$ui:accent`. No name in a Pen file may hold a colon, so Ink writes `ui.button`, which
//! stays valid when the document is saved for Pen as one file.

use crate::jsonc;
use crate::report::Report;
use crate::source::{self, Object};
use serde_json::{Value, json};
use std::path::{Component, Path};

const MAX_LIBRARIES: usize = 32;
/// The scheme of a library address that names no file.
const BUILT_IN: &str = "pencil:";

/// A library whose layers are now part of the document.
pub struct Library {
    /// What its layer IDs start with.
    pub prefix: String,
    /// Minor part of its schema version, which decides the defaults of its layers.
    pub schema: u32,
}

/// Replaces `imports` with a page of layers for each library that can be read.
pub fn link(
    root: &mut Object,
    layers: &mut Vec<Value>,
    base: Option<&Path>,
    is_library: bool,
    report: &mut Report,
) -> Vec<Library> {
    let Some(Value::Object(imports)) = root.remove("imports") else {
        return Vec::new();
    };
    if is_library {
        // Pen does not follow the links of a library either.
        if !imports.is_empty() {
            report
                .note("A Pen library does not load the libraries it names, so they were not read");
        }
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut pages = Vec::new();
    for (index, (alias, place)) in imports.iter().enumerate() {
        let place = place.as_str().unwrap_or_default();
        let named = format!("{alias} ({place})");
        if index >= MAX_LIBRARIES {
            report.missing(
                "A file can link 32 Pen libraries, so the rest were not read",
                &named,
            );
            continue;
        }
        let loaded = read(base, place).and_then(|(library, folder)| {
            let schema = source::check_version(&library, &mut Report::default())?;
            Ok((library, folder, schema))
        });
        let (mut library, folder, schema) = match loaded {
            Ok(loaded) => loaded,
            Err(reason) => {
                let message = format!(
                    "A linked Pen library was not read, so its components are missing. {reason}"
                );
                report.missing(message, &named);
                continue;
            }
        };
        let mut roots = flat(library.remove("children"));
        let mut variables = object(library.remove("variables"));
        let mut themes = object(library.remove("themes"));
        adopt(alias, &folder, &mut roots, &mut variables, &mut themes);
        merge(root, "variables", variables, report);
        merge(root, "themes", themes, report);
        let page = format!("{alias} library");
        report.note(format!(
            "The Pen library {alias} was copied to the page {page}. Later changes to {place} will \
             not arrive"
        ));
        pages.push(json!({ "type": "page", "name": page, "children": roots }));
        found.push(Library {
            prefix: format!("{alias}."),
            schema,
        });
    }
    if !found.is_empty() {
        let dotted = |name: &str| {
            let (alias, rest) = name.split_once(':')?;
            let prefix = format!("{alias}.");
            let read = found.iter().any(|library| library.prefix == prefix);
            read.then(|| format!("{prefix}{rest}"))
        };
        let names = Names {
            id: &dotted,
            variable: &dotted,
            axis: &dotted,
        };
        layers
            .iter_mut()
            .for_each(|layer| names.apply(layer, false));
        if let Some(variables) = root.get_mut("variables") {
            names.apply(variables, false);
        }
    }
    layers.extend(pages);
    found
}

/// Reads a library that lies in the folder of the design, with the folder it is in.
fn read(base: Option<&Path>, place: &str) -> Result<(Object, String), String> {
    let built_in = place.strip_prefix(BUILT_IN);
    let name = built_in.unwrap_or(place);
    let relative = Path::new(name);
    let inside = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    let is_pen = relative
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pen"));
    if name.contains(':') || !inside || !is_pen || built_in.is_some_and(|name| name.contains('/')) {
        return Err("Ink reads .pen libraries in the folder of the file only".into());
    }
    let base = base.ok_or("The folder of the file is unknown")?;
    let base = if base.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base
    };
    let missing = |_| match built_in {
        Some(name) => format!(
            "The library is not in the folder of the file. Put a copy named {name} beside the file and import again"
        ),
        None => "The library file is missing".to_owned(),
    };
    let root = base.canonicalize().map_err(missing)?;
    let path = root.join(relative).canonicalize().map_err(missing)?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err("Ink reads .pen libraries in the folder of the file only".into());
    }
    let unreadable = |_| "The library file could not be read".to_owned();
    if std::fs::metadata(&path).map_err(unreadable)?.len() > crate::MAX_FILE {
        return Err("The library is larger than 256 MB".into());
    }
    let bytes = std::fs::read(&path).map_err(unreadable)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "The library is not a Pen JSON file")?;
    let value = serde_json::from_str(&jsonc::strip(text.trim_start_matches('\u{feff}')))
        .map_err(|error| format!("The library is not valid JSON: {error}"))?;
    let Value::Object(library) = value else {
        return Err("The library is not a Pen document".into());
    };
    let folder = relative.parent().unwrap_or(Path::new(""));
    Ok((library, folder.to_string_lossy().replace('\\', "/")))
}

fn object(value: Option<Value>) -> Object {
    match value {
        Some(Value::Object(object)) => object,
        _ => Object::new(),
    }
}

/// The layers of every page. Older files list them directly.
fn flat(children: Option<Value>) -> Vec<Value> {
    let Some(Value::Array(children)) = children else {
        return Vec::new();
    };
    let mut layers = Vec::new();
    for mut child in children {
        if child.get("type").and_then(Value::as_str) != Some("page") {
            layers.push(child);
        } else if let Some(Value::Array(inside)) = child.get_mut("children").map(Value::take) {
            layers.extend(inside);
        }
    }
    layers
}

/// Gives everything a library defines its alias, and points its files at their own folder.
fn adopt(
    alias: &str,
    folder: &str,
    roots: &mut [Value],
    variables: &mut Object,
    themes: &mut Object,
) {
    let own = |name: &str| (!name.is_empty()).then(|| format!("{alias}.{name}"));
    let known: Vec<String> = variables.keys().cloned().collect();
    let variable = |name: &str| known.iter().any(|known| known == name).then(|| own(name))?;
    let names = Names {
        id: &own,
        variable: &variable,
        axis: &own,
    };
    for root in roots.iter_mut() {
        names.apply(root, true);
        if !folder.is_empty() {
            rebase(root, folder);
        }
    }
    let renamed = |map: &mut Object| -> Object {
        std::mem::take(map)
            .into_iter()
            .map(|(name, value)| (own(&name).unwrap_or(name), value))
            .collect()
    };
    *variables = renamed(variables);
    variables
        .values_mut()
        .for_each(|value| names.apply(value, false));
    *themes = renamed(themes);
}

/// Adds a library's variables or theme axes. What the file defines itself stays.
fn merge(root: &mut Object, key: &str, from: Object, report: &mut Report) {
    if from.is_empty() {
        return;
    }
    let into = root.entry(key).or_insert_with(|| Object::new().into());
    let Some(into) = into.as_object_mut() else {
        return;
    };
    for (name, value) in from {
        if into.contains_key(&name) {
            report.add(
                "The file and a library both define this name, so the library's was left out",
                &name,
            );
        } else {
            into.insert(name, value);
        }
    }
}

fn rebase(value: &mut Value, folder: &str) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                let relative =
                    |url: &str| !url.is_empty() && !url.contains(':') && !Path::new(url).has_root();
                match value {
                    Value::String(url)
                        if matches!(key.as_str(), "url" | "scriptUri") && relative(url) =>
                    {
                        *url = format!("{folder}/{}", url.trim_start_matches("./"));
                    }
                    _ => rebase(value, folder),
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|value| rebase(value, folder)),
        _ => {}
    }
}

/// New names for layers, variables and theme axes. `None` keeps a name.
struct Names<'a> {
    id: &'a dyn Fn(&str) -> Option<String>,
    variable: &'a dyn Fn(&str) -> Option<String>,
    axis: &'a dyn Fn(&str) -> Option<String>,
}

impl Names<'_> {
    fn path(&self, path: &str) -> String {
        let segments = path.split('/');
        let renamed: Vec<String> = segments
            .map(|id| (self.id)(id).unwrap_or_else(|| id.to_owned()))
            .collect();
        renamed.join("/")
    }

    fn keys(&self, object: &mut Object, rename: &dyn Fn(&str) -> String) {
        *object = std::mem::take(object)
            .into_iter()
            .map(|(key, value)| (rename(&key), value))
            .collect();
    }

    /// `own` also renames the IDs of the layers themselves. Inside values that a script or shader
    /// names freely, only variables are followed.
    fn apply(&self, value: &mut Value, own: bool) {
        self.visit(value, own, false);
    }

    fn visit(&self, value: &mut Value, own: bool, free: bool) {
        match value {
            Value::String(text) => {
                let name = text
                    .strip_prefix('$')
                    .and_then(|name| (self.variable)(name));
                if let Some(name) = name {
                    *text = format!("${name}");
                }
            }
            Value::Array(list) => list
                .iter_mut()
                .for_each(|value| self.visit(value, own, free)),
            Value::Object(object) if free => object
                .values_mut()
                .for_each(|value| self.visit(value, own, true)),
            Value::Object(object) => {
                for (key, value) in object.iter_mut() {
                    match (key.as_str(), &mut *value) {
                        ("id", Value::String(id)) if own => {
                            *id = (self.id)(id).unwrap_or_else(|| id.clone());
                        }
                        ("ref", Value::String(target)) => *target = self.path(target),
                        ("slot", Value::Array(ids)) => {
                            for id in ids.iter_mut().filter_map(|id| match id {
                                Value::String(id) => Some(id),
                                _ => None,
                            }) {
                                *id = self.path(id);
                            }
                        }
                        ("theme", Value::Object(theme)) => self.keys(theme, &|axis| {
                            (self.axis)(axis).unwrap_or_else(|| axis.to_owned())
                        }),
                        ("descendants", Value::Object(patches)) => {
                            self.keys(patches, &|path| self.path(path));
                            patches
                                .values_mut()
                                .for_each(|patch| self.visit(patch, own, false));
                        }
                        // The ends of a connection.
                        ("source" | "target", Value::Object(end)) => {
                            if let Some(Value::String(path)) = end.get_mut("path") {
                                *path = self.path(path);
                            }
                        }
                        ("inputs" | "uniforms" | "metadata", _) => self.visit(value, own, true),
                        _ => self.visit(value, own, false),
                    }
                }
            }
            _ => {}
        }
    }
}
