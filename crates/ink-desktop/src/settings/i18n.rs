//! The interface language. English text is the key, so anything untranslated stays readable.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::Path,
    sync::{OnceLock, RwLock},
};

use super::{fr::FRENCH, prefs};

/// Largest translation file read, well above the whole interface.
const MAX_FILE: u64 = 1024 * 1024;

pub struct Language {
    tag: String,
    strings: HashMap<Cow<'static, str>, Cow<'static, str>>,
}

/// `None` shows the English in the source.
static ACTIVE: RwLock<Option<&'static Language>> = RwLock::new(None);

fn active() -> Option<&'static Language> {
    *ACTIVE.read().unwrap()
}

/// `text` in the interface language, or `text` itself.
pub fn t(text: &str) -> &str {
    active()
        .and_then(|language| language.strings.get(text))
        .map_or(text, |found| found.as_ref())
}

/// A translated sentence with `{0}`, `{1}` and so on filled in.
pub fn tf(text: &str, values: &[&str]) -> String {
    fill(t(text), values)
}

/// `one` or `many` by the language's own rule, with `{0}` as the count.
pub fn tn(count: usize, one: &str, many: &str) -> String {
    // French counts none as singular.
    let french = active().is_some_and(|language| language.tag.starts_with("fr"));
    let single = count == 1 || (french && count == 0);
    tf(if single { one } else { many }, &[&count.to_string()])
}

fn fill(text: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let slot = rest.find('}').and_then(|close| {
            let value = values.get(rest[1..close].parse::<usize>().ok()?)?;
            Some((*value, close + 1))
        });
        match slot {
            Some((value, end)) => {
                out.push_str(value);
                rest = &rest[end..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn french() -> &'static Language {
    static LANGUAGE: OnceLock<Language> = OnceLock::new();
    LANGUAGE.get_or_init(|| Language {
        tag: "fr".into(),
        strings: FRENCH
            .iter()
            .map(|(english, french)| (Cow::Borrowed(*english), Cow::Borrowed(*french)))
            .collect(),
    })
}

/// Whether `choice` needs its file read before `use_language` can show it.
pub fn is_added(choice: &str) -> bool {
    !matches!(choice, "system" | "en" | "fr")
}

/// Shows a built-in language, or the system's when Ink has it.
pub fn use_language(choice: &str) {
    let french_system = || {
        rune::system_languages()
            .first()
            .is_some_and(|tag| tag.to_lowercase().starts_with("fr"))
    };
    let language = match choice {
        "fr" => Some(french()),
        "system" if french_system() => Some(french()),
        _ => None,
    };
    *ACTIVE.write().unwrap() = language;
}

pub fn use_added(language: Language) {
    // Text is handed out as `&'static`-like borrows for as long as it is on screen, so a loaded
    // language is kept. Loading is a deliberate action and files are at most `MAX_FILE`.
    *ACTIVE.write().unwrap() = Some(Box::leak(Box::new(language)));
}

#[derive(serde::Deserialize)]
struct File {
    name: String,
    #[serde(default)]
    strings: HashMap<String, String>,
}

fn read(path: &Path) -> Result<File, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err("The file is larger than 1 MB".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Reads an added language. Does file access, so call it off the UI thread.
pub fn load(tag: &str) -> Result<Language, String> {
    let known = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if tag.is_empty() || !tag.chars().all(known) {
        return Err("That isn’t a language tag".into());
    }
    let folder = prefs::languages_folder().ok_or("There is no settings folder")?;
    let file = read(&folder.join(format!("{tag}.json")))?;
    Ok(Language {
        tag: tag.into(),
        strings: file
            .strings
            .into_iter()
            .filter(|(_, translated)| !translated.trim().is_empty())
            .map(|(english, translated)| (Cow::Owned(english), Cow::Owned(translated)))
            .collect(),
    })
}

/// The languages in the folder as tag and name. Does file access.
pub fn added() -> Vec<(String, String)> {
    let Some(entries) = prefs::languages_folder().and_then(|dir| std::fs::read_dir(dir).ok())
    else {
        return vec![];
    };
    let mut out: Vec<(String, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let tag = path.file_stem()?.to_str()?.to_owned();
            if path.extension()? != "json" || tag == TEMPLATE || !is_added(&tag) {
                return None;
            }
            Some((tag, read(&path).ok()?.name))
        })
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

const TEMPLATE: &str = "template";

/// Writes a file with every known string to translate, and returns its folder. Does file access.
pub fn write_template() -> Result<std::path::PathBuf, String> {
    let folder = prefs::languages_folder().ok_or("There is no settings folder")?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let strings: serde_json::Map<String, serde_json::Value> = FRENCH
        .iter()
        .map(|(english, _)| ((*english).to_owned(), "".into()))
        .collect();
    let file = serde_json::json!({ "name": "Your language", "strings": strings });
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(folder.join(format!("{TEMPLATE}.json")), text).map_err(|e| e.to_string())?;
    Ok(folder)
}
