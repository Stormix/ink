use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub models: Vec<String>,
}

// Deserialize just the catalog fields. Settings also contain provider environments.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    provider_instances: BTreeMap<String, Config>,
    default_model_selection: Option<Selection>,
    favorites: Option<Vec<Selection>>,
    provider_model_preferences: Option<BTreeMap<String, Preferences>>,
}

#[derive(Deserialize)]
struct Selection {
    #[serde(rename = "instanceId", alias = "provider")]
    id: String,
    model: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Preferences {
    hidden_models: HashSet<String>,
    model_order: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    driver: String,
    display_name: Option<String>,
    enabled: Option<bool>,
    #[serde(default, rename = "config")]
    options: DriverConfig,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct DriverConfig {
    enabled: Option<bool>,
    custom_models: Vec<CustomModel>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CustomModel {
    Id(String),
    Named { slug: String },
}

impl Config {
    fn enabled(&self) -> bool {
        // T3 treats either disable flag as authoritative, including legacy driver settings.
        match (self.enabled, self.options.enabled) {
            _ if self.driver == "grok" => false,
            (Some(false), _) | (_, Some(false)) => false,
            (Some(true), _) | (_, Some(true)) => true,
            (None, None) => !matches!(
                self.driver.as_str(),
                "cursor" | "fx" | "kiro" | "muse" | "pi" | "opencode" | "antigravity"
            ),
        }
    }

    fn custom_models(&self) -> impl Iterator<Item = &String> {
        self.options.custom_models.iter().map(|entry| match entry {
            CustomModel::Id(slug) | CustomModel::Named { slug } => slug,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    instance_id: String,
    driver: String,
    display_name: Option<String>,
    enabled: bool,
    installed: bool,
    status: String,
    availability: Option<String>,
    auth: Auth,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Auth {
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    slug: String,
    #[serde(default)]
    is_default: bool,
    #[serde(default)]
    is_custom: bool,
}

pub(super) fn home() -> Option<PathBuf> {
    let path = std::env::var("T3CODE_HOME").unwrap_or_default();
    let path = Path::new(path.trim());
    if path.as_os_str().is_empty() {
        return Some(std::env::home_dir()?.join(".t3"));
    }
    if let Ok(rest) = path.strip_prefix("~") {
        return Some(std::env::home_dir()?.join(rest));
    }
    path.is_absolute().then(|| path.to_owned())
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    if !path.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let reader = BufReader::new(file).take(16 * 1024 * 1024);
    serde_json::from_reader(reader).ok()
}

pub fn discover() -> Vec<Instance> {
    let Some(home) = home() else {
        return Vec::new();
    };
    let path = home.join("userdata/settings.json");
    let mut settings: Settings = match read(&path) {
        Some(settings) => settings,
        None if matches!(path.try_exists(), Ok(false)) => Settings::default(),
        None => return Vec::new(),
    };
    // T3 enables these two instances even when their settings are implicit.
    for driver in ["codex", "claudeAgent"] {
        settings
            .provider_instances
            .entry(driver.into())
            .or_insert_with(|| Config {
                driver: driver.into(),
                ..Config::default()
            });
    }
    let caches = home.join("caches");
    let mut instances: Vec<_> = settings
        .provider_instances
        .iter()
        .filter_map(|(id, config)| settings.instance(&caches, id, config))
        .collect();
    if let Some(default) = settings.default_model_selection {
        instances.sort_by_key(|instance| instance.id != default.id);
    }
    instances
}

impl Settings {
    fn instance(&self, caches: &Path, id: &str, config: &Config) -> Option<Instance> {
        if id.len() > 64
            || !id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || !config.enabled()
        {
            return None;
        }
        let snapshot: Snapshot = read(&caches.join(format!("{id}.json")))?;
        if snapshot.instance_id != id
            || snapshot.driver != config.driver
            || !snapshot.enabled
            || !snapshot.installed
            || !matches!(snapshot.status.as_str(), "ready" | "warning")
            || snapshot.availability.as_deref() == Some("unavailable")
            || !matches!(snapshot.auth.status.as_str(), "authenticated" | "unknown")
        {
            return None;
        }
        let models = self.models(id, config, &snapshot.models);
        let name = config
            .display_name
            .clone()
            .or(snapshot.display_name)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| id.into());
        (!models.is_empty()).then(|| Instance {
            id: id.into(),
            name,
            models,
        })
    }

    fn models(&self, id: &str, config: &Config, models: &[Model]) -> Vec<String> {
        let preferences = self
            .provider_model_preferences
            .as_ref()
            .and_then(|p| p.get(id));
        // The server cache can lag custom model additions and removals.
        let mut available: HashSet<_> = models
            .iter()
            .filter(|m| {
                !m.is_custom && !preferences.is_some_and(|p| p.hidden_models.contains(&m.slug))
            })
            .map(|model| &model.slug)
            .chain(config.custom_models())
            .map(String::as_str)
            .filter(|slug| !slug.trim().is_empty())
            .collect();
        let preferred = self
            .default_model_selection
            .iter()
            .chain(self.favorites.iter().flatten())
            .filter(|selection| selection.id == id)
            .map(|selection| &selection.model);
        let ordered = preferences.into_iter().flat_map(|p| &p.model_order);
        let defaults = models.iter().filter(|model| model.is_default);
        preferred
            .chain(ordered)
            .chain(defaults.chain(models).map(|model| &model.slug))
            .chain(config.custom_models())
            .filter(|slug| available.remove(slug.as_str()))
            .cloned()
            .collect()
    }
}
