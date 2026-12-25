//! What a library refresh changes, item by item, and which edits made here it meets.

use super::library::to_value;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryItem {
    Variable,
    Style,
    Component,
    Theme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryAction {
    /// Changed in the library and here. The library's version is used unless this one is kept.
    Conflict,
    Changed,
    Renamed,
    Added,
    Removed,
    /// Gone from the library but kept, because this document uses it.
    Retired,
    /// Changed only here. It stays as it is until the library changes it too.
    Edited,
}

/// One value before and after, such as a variable's value in the dark theme.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Difference {
    /// The theme, the property or the layer. Empty for a default value.
    pub label: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LibraryChange {
    pub item: LibraryItem,
    pub action: LibraryAction,
    /// The variable, style, component or theme here.
    pub id: String,
    /// Its name in the library.
    pub name: String,
    /// The name it had here, when the library renamed it.
    pub was: Option<String>,
    pub details: Vec<Difference>,
    /// Layers outside the library's copies that change with it.
    pub layers: Vec<String>,
}

/// What to do where the document and the library differ.
#[derive(Clone, Debug, Default)]
pub struct Choices {
    /// Conflicts where this document's version stays.
    pub keep: BTreeSet<String>,
    /// Edits made here to undo, so the library's version returns.
    pub restore: BTreeSet<String>,
}

/// How the copy here, the library's version and the one both came from compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Standing {
    pub edited: bool,
    pub changed: bool,
}

impl Standing {
    /// `mark` identifies the version both came from. Without it, any difference is the library's.
    pub fn new(mark: Option<&String>, here: &str, wanted: &str) -> Self {
        Self {
            edited: here != wanted && mark.is_some_and(|mark| mark != here),
            changed: here != wanted && mark.is_none_or(|mark| mark != wanted),
        }
    }

    /// Whether the copy here stays as it is.
    pub fn stays(self, id: &str, choices: &Choices) -> bool {
        self.edited
            && if self.changed {
                choices.keep.contains(id)
            } else {
                !choices.restore.contains(id)
            }
    }

    pub fn action(self) -> Option<LibraryAction> {
        match (self.edited, self.changed) {
            (true, true) => Some(LibraryAction::Conflict),
            (true, false) => Some(LibraryAction::Edited),
            (false, true) => Some(LibraryAction::Changed),
            (false, false) => None,
        }
    }
}

fn theme_name(theme: &Theme) -> String {
    let parts = theme.iter().map(|(axis, value)| format!("{axis}: {value}"));
    parts.collect::<Vec<_>>().join(", ")
}

fn term(term: &Term) -> String {
    match term {
        Term::Alias(target) => format!("→ {}", target.alias),
        other => other.to_string(),
    }
}

pub(super) fn variable_details(before: &Variable, after: &Variable) -> Vec<Difference> {
    let find = |variable: &Variable, theme: &Theme| {
        let entry = variable.values.iter().find(|entry| entry.theme == *theme);
        entry.map(|entry| term(&entry.value)).unwrap_or_default()
    };
    let mut themes: Vec<&Theme> = Vec::new();
    for entry in before.values.iter().chain(&after.values) {
        if !themes.contains(&&entry.theme) {
            themes.push(&entry.theme);
        }
    }
    themes
        .into_iter()
        .map(|theme| Difference {
            label: theme_name(theme),
            before: find(before, theme),
            after: find(after, theme),
        })
        .filter(|detail| detail.before != detail.after)
        .collect()
}

pub(super) fn style_details(before: &Style, after: &Style) -> Vec<Difference> {
    fn flat(value: &Value, at: &str, out: &mut BTreeMap<String, String>) {
        let inner = |key: &str| {
            if at.is_empty() {
                key.to_owned()
            } else {
                format!("{at}.{key}")
            }
        };
        match value {
            Value::Object(map) => map.iter().for_each(|(k, v)| flat(v, &inner(k), out)),
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    flat(item, &inner(&(index + 1).to_string()), out);
                }
            }
            Value::Null => {}
            Value::String(text) => {
                out.insert(at.into(), text.clone());
            }
            Value::Number(number) => {
                let number = number.as_f64().unwrap_or_default() as f32;
                out.insert(at.into(), number.to_string());
            }
            other => {
                out.insert(at.into(), other.to_string());
            }
        }
    }
    let read = |style: &Style| {
        let mut out = BTreeMap::new();
        flat(&to_value(&style.text).unwrap_or_default(), "", &mut out);
        flat(&to_value(&style.effects).unwrap_or_default(), "", &mut out);
        for (path, name) in &style.bindings {
            let path = path.strip_prefix("typography.").unwrap_or(path);
            out.insert(path.into(), format!("→ {name}"));
        }
        out
    };
    let (before, after) = (read(before), read(after));
    let labels: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    labels
        .into_iter()
        .map(|label| Difference {
            label: label.clone(),
            before: before.get(label).cloned().unwrap_or_default(),
            after: after.get(label).cloned().unwrap_or_default(),
        })
        .filter(|detail| detail.before != detail.after)
        .collect()
}
