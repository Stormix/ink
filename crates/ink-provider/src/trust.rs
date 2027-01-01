//! Whether the user trusts a folder. Its settings, hooks and Git configuration can run programs, and
//! Claude Code and Codex ask about that only when someone opens the folder in a terminal. A design
//! can come with a repository from someone else.
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml_edit::DocumentMut;

use crate::{Driver, Provider, models};

#[derive(Deserialize)]
struct Claude {
    #[serde(default)]
    projects: HashMap<String, Project>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    #[serde(default)]
    has_trust_dialog_accepted: bool,
}

/// Trust given to either program counts for every provider, because it is about the folder.
pub fn trusts(provider: &Provider, folder: &Path) -> bool {
    let chosen = |driver| {
        let home = provider.home.as_ref().filter(|_| provider.driver == driver);
        home.map(|home| home.path.clone())
    };
    // Without a folder of its own, Claude Code keeps this file beside `.claude` and not in it.
    let claude = BTreeSet::from([
        chosen(Driver::Claude),
        models::home("CLAUDE_CONFIG_DIR", ""),
        std::env::home_dir(),
    ]);
    let codex = BTreeSet::from([chosen(Driver::Codex), models::home("CODEX_HOME", ".codex")]);
    let claude = claude.into_iter().flatten();
    let codex = codex.into_iter().flatten();
    let trusted: Vec<_> = claude
        .flat_map(|home| claude_trusts(&home.join(".claude.json")))
        .chain(codex.flat_map(|home| codex_trusts(&home.join("config.toml"))))
        .map(|path| comparable(&path))
        .collect();
    folder
        .ancestors()
        .any(|folder| trusted.contains(&comparable(folder)))
}

fn claude_trusts(file: &Path) -> Vec<PathBuf> {
    let state = std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Claude>(&bytes).ok());
    state
        .into_iter()
        .flat_map(|state| state.projects)
        .filter(|(_, project)| project.has_trust_dialog_accepted)
        .map(|(path, _)| path.into())
        .collect()
}

fn codex_trusts(file: &Path) -> Vec<PathBuf> {
    let config = std::fs::read_to_string(file)
        .ok()
        .and_then(|text| text.parse::<DocumentMut>().ok());
    let projects = config
        .as_ref()
        .and_then(|config| config.get("projects")?.as_table_like());
    projects
        .into_iter()
        .flat_map(|projects| projects.iter())
        .filter(|(_, project)| {
            project.get("trust_level").and_then(|level| level.as_str()) == Some("trusted")
        })
        .map(|(path, _)| path.into())
        .collect()
}

/// The same folder can be written with either slash, and on Windows in any case.
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.trim_start_matches("//?/").trim_end_matches('/');
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}
