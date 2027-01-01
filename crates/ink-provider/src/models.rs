use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub type Options = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub slug: String,
    pub name: String,
    pub settings: Vec<Setting>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub id: String,
    pub label: String,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: Value,
    pub label: String,
    pub default: bool,
}

impl Model {
    pub fn named(slug: &str, name: &str) -> Self {
        Self {
            slug: slug.into(),
            name: if name.trim().is_empty() { slug } else { name }.into(),
            settings: Vec::new(),
        }
    }

    fn reasoning(&mut self, id: &str, levels: &[&str], default: &str) {
        if levels.is_empty() {
            return;
        }
        let default = usual(levels.iter().copied()).unwrap_or(default);
        let choices = levels
            .iter()
            .map(|&level| {
                let label = match level {
                    "xhigh" => "Extra high".into(),
                    _ => {
                        let mut label = level.to_owned();
                        if let Some(first) = label.get_mut(..1) {
                            first.make_ascii_uppercase();
                        }
                        label
                    }
                };
                Choice {
                    value: level.into(),
                    label,
                    default: level == default,
                }
            })
            .collect();
        self.settings.push(Setting {
            id: id.into(),
            label: "Reasoning".into(),
            choices,
        });
    }
}

/// The reasoning level a chat uses until the user picks one. The levels programs start with are
/// made for short answers, not for designing.
pub(crate) fn usual<'a>(mut levels: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    levels.find(|level| *level == "high")
}

mod discover;
pub use discover::query;

/// A provider's settings folder: the one `variable` names, or `fallback` in the home folder.
pub fn home(variable: &str, fallback: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(variable)
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::home_dir().map(|dir| dir.join(fallback)))
}

fn read<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    use std::{
        fs::File,
        io::{BufReader, Read},
    };
    let file = File::open(path).ok()?;
    serde_json::from_reader(BufReader::new(file).take(16 * 1024 * 1024)).ok()
}

pub fn claude() -> Vec<Model> {
    let Some(dir) = home("CLAUDE_CONFIG_DIR", ".claude")
        .and_then(|dir| dir.join("cache/model-catalog").read_dir().ok())
    else {
        return Vec::new();
    };
    // Catalogs are account-specific. Never combine accounts or guess which one is active.
    let mut paths = dir.flatten().map(|entry| entry.path()).filter(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with("-cc.json"))
    });
    let Some(path) = paths.next() else {
        return vec![];
    };
    if paths.next().is_some() {
        return vec![];
    }
    let Some(data) = read::<Value>(&path) else {
        return vec![];
    };
    if data["catalog"]["surface"] != "cc" {
        return vec![];
    }
    data["catalog"]["config"]["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["disabled"] != true && matches!(m["section"].as_str(), Some("main" | "overflow"))
        })
        .filter_map(|m| {
            claude_model(
                m["id"].as_str()?,
                m["name"].as_str()?,
                &m["runtime"]["effort_levels"],
                &m["runtime"]["default_effort"],
            )
        })
        .collect()
}

fn claude_model(id: &str, name: &str, levels: &Value, default: &Value) -> Option<Model> {
    if id.trim().is_empty() {
        return None;
    }
    let mut model = Model::named(id, name);
    let levels: Vec<_> = levels
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    model.reasoning("effort", &levels, default.as_str().unwrap_or_default());
    Some(model)
}

#[derive(Deserialize)]
struct Cache {
    models: Vec<CodexModel>,
}

#[derive(Deserialize)]
struct CodexModel {
    #[serde(alias = "model")]
    slug: String,
    #[serde(default, alias = "displayName")]
    display_name: String,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    hidden: bool,
    #[serde(default, alias = "supportedReasoningEfforts")]
    supported_reasoning_levels: Vec<Level>,
    #[serde(default, alias = "defaultReasoningEffort")]
    default_reasoning_level: String,
    #[serde(default, alias = "additionalSpeedTiers")]
    additional_speed_tiers: Vec<String>,
    #[serde(default, alias = "serviceTiers")]
    service_tiers: Vec<Tier>,
    #[serde(default, alias = "defaultServiceTier")]
    default_service_tier: Option<String>,
}

#[derive(Deserialize)]
struct Tier {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Level {
    #[serde(alias = "reasoningEffort")]
    effort: String,
}

fn codex_cache(home: Option<&crate::Home>) -> Option<std::path::PathBuf> {
    let dir = match home {
        Some(home) => home.path.clone(),
        None => self::home("CODEX_HOME", ".codex")?,
    };
    Some(dir.join("models_cache.json"))
}

pub fn codex() -> Vec<Model> {
    let Some(cache) = codex_cache(None).and_then(|path| read::<Cache>(&path)) else {
        return vec![];
    };
    cache
        .models
        .into_iter()
        .filter(|m| m.visibility.as_deref() == Some("list"))
        .filter_map(CodexModel::visible)
        .collect()
}

impl CodexModel {
    fn visible(self) -> Option<Model> {
        let m = self;
        if m.hidden || m.slug.is_empty() {
            return None;
        }
        let mut model = Model::named(&m.slug, &m.display_name);
        let levels: Vec<_> = m
            .supported_reasoning_levels
            .iter()
            .map(|l| l.effort.as_str())
            .collect();
        model.reasoning("reasoningEffort", &levels, &m.default_reasoning_level);
        let mut choices = vec![Choice {
            value: "default".into(),
            label: "Standard".into(),
            default: false,
        }];
        for (id, label) in [("fast", "Fast"), ("ultrafast", "Ultrafast")] {
            let matches = |s: &str| s == id || (id == "fast" && s == "priority");
            let tier = m.service_tiers.iter().find(|t| matches(&t.id));
            if tier.is_some()
                || (m.service_tiers.is_empty()
                    && m.additional_speed_tiers.iter().any(|s| matches(s)))
            {
                choices.push(Choice {
                    value: id.into(),
                    label: tier.map_or(label, |t| &t.name).into(),
                    default: m.default_service_tier.as_deref().is_some_and(matches),
                });
            }
        }
        if choices.len() > 1 {
            choices[0].default = !choices.iter().any(|c| c.default);
            model.settings.push(Setting {
                id: "serviceTier".into(),
                label: "Speed".into(),
                choices,
            });
        }
        Some(model)
    }
}
