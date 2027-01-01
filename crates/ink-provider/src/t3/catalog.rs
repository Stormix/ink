use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use super::direct::{self, Direct};
use crate::models::{Choice, Model, Setting, usual};
use crate::{Driver, Provider};
use serde::Deserialize;
use serde::de::IgnoredAny;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub models: Vec<Model>,
    /// How Ink starts the program itself, or why it can't.
    pub direct: Result<Direct, String>,
}

impl Instance {
    pub fn provider(&self) -> Provider {
        let (driver, executable, home) = match self.direct.clone() {
            Ok(direct) => (direct.driver, direct.executable, Some(direct.home)),
            Err(_) => (Driver::T3, String::new(), None),
        };
        Provider {
            id: format!("{}{}", super::PREFIX, self.id),
            name: self.name.clone(),
            driver,
            executable,
            args: Vec::new(),
            model: self.models[0].slug.clone(),
            options: Default::default(),
            home,
        }
    }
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
pub(super) struct Config {
    pub driver: String,
    display_name: Option<String>,
    enabled: Option<bool>,
    /// Only whether there are any. T3 Code keeps the secret ones elsewhere.
    pub environment: Option<Vec<IgnoredAny>>,
    #[serde(default, rename = "config")]
    pub options: DriverConfig,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct DriverConfig {
    enabled: Option<bool>,
    pub binary_path: Option<String>,
    pub home_path: Option<String>,
    pub shadow_home_path: Option<String>,
    pub launch_args: Option<String>,
    pub setup_mode: Option<String>,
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
    models: Vec<CachedModel>,
}

#[derive(Deserialize)]
struct Auth {
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedModel {
    slug: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    capabilities: serde_json::Value,
    #[serde(default)]
    is_default: bool,
    #[serde(default)]
    is_custom: bool,
}

impl CachedModel {
    fn model(&self) -> Model {
        let mut model = Model::named(&self.slug, &self.name);
        if let Some(descriptors) = self.capabilities["optionDescriptors"].as_array() {
            model.settings = descriptors.iter().filter_map(setting).collect();
        }
        model
    }
}

fn setting(descriptor: &serde_json::Value) -> Option<Setting> {
    // Agent modes can change tool approval policy independently of Ink's canvas access.
    if descriptor["role"] == "mode" {
        return None;
    }
    let id = descriptor["id"].as_str()?;
    let label = descriptor["label"].as_str()?;
    let mut choices: Vec<_> = match descriptor["type"].as_str()? {
        "select" => descriptor["options"]
            .as_array()?
            .iter()
            .filter_map(|option| {
                let value = option["id"].as_str()?;
                if descriptor["promptInjectedValues"]
                    .as_array()
                    .is_some_and(|values| values.contains(&option["id"]))
                {
                    return None;
                }
                Some(Choice {
                    value: value.into(),
                    label: option["label"].as_str().unwrap_or(value).into(),
                    default: if let Some(current) = descriptor["currentValue"].as_str() {
                        value == current
                    } else {
                        option["isDefault"] == true
                    },
                })
            })
            .collect(),
        "boolean" => [false, true]
            .into_iter()
            .map(|on| Choice {
                value: on.into(),
                label: if on { "On" } else { "Off" }.into(),
                default: on == (descriptor["currentValue"] == true),
            })
            .collect(),
        _ => return None,
    };
    if id.to_ascii_lowercase().contains("effort")
        && let Some(usual) =
            usual(choices.iter().filter_map(|choice| choice.value.as_str())).map(str::to_owned)
    {
        for choice in &mut choices {
            choice.default = choice.value == usual.as_str();
        }
    }
    (choices.len() > 1).then(|| Setting {
        id: id.into(),
        label: label.into(),
        choices,
    })
}

pub(super) fn home() -> Option<PathBuf> {
    match std::env::var("T3CODE_HOME").unwrap_or_default().trim() {
        "" => Some(std::env::home_dir()?.join(".t3")),
        path => expand(path),
    }
}

/// An absolute path, which can start with `~`.
pub(super) fn expand(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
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

fn settings(home: &Path) -> Option<Settings> {
    let path = home.join("userdata/settings.json");
    match read(&path) {
        None if matches!(path.try_exists(), Ok(false)) => Some(Settings::default()),
        settings => settings,
    }
}

/// The skills in home folders the user chose in T3 Code, by a name for the place.
pub fn skill_folders() -> Vec<(String, PathBuf)> {
    let settings = home().and_then(|home| settings(&home)).unwrap_or_default();
    settings
        .provider_instances
        .iter()
        .filter(|(id, config)| valid(id) && config.enabled())
        .filter_map(|(id, config)| {
            let home = direct::resolve(config).ok()?.home;
            home.custom
                .then(|| (format!("t3-{id}"), home.path.join("skills")))
        })
        .collect()
}

fn valid(id: &str) -> bool {
    id.len() <= 64
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub fn discover() -> Vec<Instance> {
    let Some(home) = home() else {
        return Vec::new();
    };
    let Some(mut settings) = settings(&home) else {
        return Vec::new();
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
        if !valid(id) || !config.enabled() {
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
        let mut models = self.models(id, config, &snapshot.models);
        let direct = direct::resolve(config).map_err(|error| error.to_string());
        if let Ok(direct) = &direct {
            for model in &mut models {
                direct::fit(direct.driver, model);
            }
        }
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
            direct,
        })
    }

    fn models(&self, id: &str, config: &Config, models: &[CachedModel]) -> Vec<Model> {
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
        let by_slug: BTreeMap<_, _> = models.iter().map(|model| (&model.slug, model)).collect();
        preferred
            .chain(ordered)
            .chain(defaults.chain(models).map(|model| &model.slug))
            .chain(config.custom_models())
            .filter(|slug| available.remove(slug.as_str()))
            .map(|slug| {
                by_slug
                    .get(slug)
                    .map_or_else(|| Model::named(slug, slug), |m| m.model())
            })
            .collect()
    }
}
