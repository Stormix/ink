//! How a program from T3 Code reaches its provider.
//!
//! Ink starts programs without the user's own settings, so hooks, plugins, skills and MCP servers
//! stay out of its chats. A server address or a login in those settings would stay out too. This
//! reads only them from the program's home folder, each time the program starts.
//!
//! Logins go to the program in its environment, never in its arguments. Parser errors can quote
//! the file, so they are replaced instead of passed on.
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use reqwest::Url;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::Value;
use toml_edit::{DocumentMut, InlineTable, Item, TableLike};

use crate::{Driver, Provider};

/// The folder where a program keeps its settings and its login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub path: PathBuf,
    /// Whether the program has to be told. Naming even its usual folder makes Claude Code look for
    /// the login elsewhere.
    pub custom: bool,
}

#[derive(Default)]
pub(crate) struct Connection {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl Connection {
    pub fn load(provider: &Provider) -> Result<Self> {
        let Some(home) = &provider.home else {
            return Ok(Self::default());
        };
        let mut connection = match provider.driver {
            Driver::Claude => claude(&home.path)?,
            Driver::Codex => codex(&home.path)?,
            Driver::Acp | Driver::T3 => return Ok(Self::default()),
        };
        if home.custom {
            let path = home
                .path
                .to_str()
                .context("Its home folder has an unusual name.")?;
            let variable = match provider.driver {
                Driver::Claude => "CLAUDE_CONFIG_DIR",
                _ => "CODEX_HOME",
            };
            connection.env.push((variable.into(), path.into()));
        }
        Ok(connection)
    }

    /// Login values a program could repeat in its output.
    pub fn secrets(&self) -> Vec<String> {
        const SIGNS: &[&str] = &["TOKEN", "KEY", "SECRET", "HEADER", "PASS", "PROXY"];
        self.env
            .iter()
            .filter(|(name, _)| SIGNS.iter().any(|sign| name.to_uppercase().contains(sign)))
            .flat_map(|(_, value)| value.lines())
            .map(|line| {
                line.split_once(": ")
                    .map_or(line, |(_, value)| value)
                    .trim()
            })
            .filter(|value| value.len() >= 8)
            .map(str::to_owned)
            .collect()
    }
}

/// Whether Ink can start the program with the settings in `home`. Claude Code's are checked by name
/// alone, because their values include logins.
pub(crate) fn check(driver: Driver, home: &Path) -> Result<()> {
    match driver {
        Driver::Claude => claude_settings::<IgnoredAny>(home).map(drop),
        Driver::Codex => codex(home).map(drop),
        Driver::Acp | Driver::T3 => Ok(()),
    }
}

fn read(home: &Path, name: &str) -> Result<Option<String>> {
    match std::fs::read_to_string(home.join(name)) {
        Ok(text) => Ok(Some(text.trim_start_matches('\u{feff}').into())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => bail!("{name} in its home folder can’t be read."),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeSettings<T> {
    #[serde(default = "BTreeMap::new")]
    env: BTreeMap<String, T>,
    api_key_helper: Option<IgnoredAny>,
    aws_auth_refresh: Option<IgnoredAny>,
    aws_credential_export: Option<IgnoredAny>,
    gcp_auth_refresh: Option<IgnoredAny>,
}

fn claude_settings<T: DeserializeOwned>(home: &Path) -> Result<BTreeMap<String, T>> {
    let Some(text) = read(home, "settings.json")? else {
        return Ok(BTreeMap::new());
    };
    let Ok(settings) = serde_json::from_str::<ClaudeSettings<T>>(&text) else {
        bail!("settings.json in its home folder can’t be read.");
    };
    ensure!(
        settings.api_key_helper.is_none()
            && settings.aws_auth_refresh.is_none()
            && settings.aws_credential_export.is_none()
            && settings.gcp_auth_refresh.is_none(),
        "Its settings sign in with a command."
    );
    Ok(settings.env)
}

/// An entry of Claude Code's `env` counts when it says which server to use, how to sign in to it or
/// how to get there over the network. `docs/agents.md` has the same rule for users.
fn is_connection(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "ALL_PROXY",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_FOUNDRY",
        "CLAUDE_CODE_USE_VERTEX",
        "CLOUD_ML_REGION",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "GOOGLE_CLOUD_PROJECT",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NODE_EXTRA_CA_CERTS",
        "NO_PROXY",
    ];
    const STARTS: &[&str] = &[
        "ANTHROPIC_",
        "AWS_",
        "CLAUDE_CODE_CLIENT_",
        "VERTEX_REGION_",
    ];
    let name = name.to_ascii_uppercase();
    NAMES.contains(&name.as_str())
        || STARTS.iter().any(|start| name.starts_with(start))
        || (name.starts_with("CLAUDE_CODE_SKIP_") && name.ends_with("_AUTH"))
}

fn claude(home: &Path) -> Result<Connection> {
    let env = claude_settings::<Value>(home)?
        .into_iter()
        .filter(|(name, _)| is_connection(name))
        .filter_map(|(name, value)| {
            let value = match value {
                Value::String(text) => text,
                Value::Number(_) | Value::Bool(_) => value.to_string(),
                _ => return None,
            };
            Some((name, value))
        })
        .collect();
    Ok(Connection { args: vec![], env })
}

/// Settings of Codex itself that say where it connects and where its login is.
const CODEX: &[&str] = &[
    "model_provider",
    "openai_base_url",
    "chatgpt_base_url",
    "cli_auth_credentials_store",
    "forced_login_method",
    "forced_chatgpt_workspace_id",
];

/// Settings of one of its providers that are safe to show in a list of running programs.
const CODEX_PROVIDER: &[&str] = &[
    "name",
    "base_url",
    "model_catalog_url",
    "wire_api",
    "requires_openai_auth",
    "supports_websockets",
    "env_key",
    "request_max_retries",
    "stream_max_retries",
    "stream_idle_timeout_ms",
    "websocket_connect_timeout_ms",
];

fn codex(home: &Path) -> Result<Connection> {
    let mut connection = Connection::default();
    let Some(text) = read(home, "config.toml")? else {
        return Ok(connection);
    };
    let Ok(config) = text.parse::<DocumentMut>() else {
        bail!("config.toml in its home folder can’t be read.");
    };
    ensure!(
        config.get("profile").is_none(),
        "Its config.toml chooses a profile."
    );
    for &name in CODEX {
        if let Some(value) = config.get(name).and_then(Item::as_value) {
            check_address(name, value.as_str())?;
            connection
                .args
                .extend(["-c".into(), format!("{name}={}", bare(value))]);
        }
    }
    let table = config
        .get("model_provider")
        .and_then(Item::as_str)
        .and_then(|id| Some((id, config.get("model_providers")?.get(id)?.as_table_like()?)));
    if let Some((id, table)) = table {
        let mut providers = InlineTable::new();
        providers.insert(id, codex_provider(table, &mut connection.env)?.into());
        // An ID can contain dots, which a dotted path can’t.
        connection
            .args
            .extend(["-c".into(), format!("model_providers={providers}")]);
    }
    Ok(connection)
}

fn codex_provider(table: &dyn TableLike, env: &mut Vec<(String, String)>) -> Result<InlineTable> {
    const HEADERS: &str = "Its Codex headers can’t be read.";
    let mut provider = InlineTable::new();
    let mut headers = InlineTable::new();
    let text = |item: &Item| item.as_str().map(str::to_owned);
    for (name, item) in table.iter() {
        match name {
            "env_key_instructions" => {}
            "experimental_bearer_token" => {
                // Codex prefers `env_key` when a provider has both.
                if table.get("env_key").is_none() {
                    let token = text(item).context("Its Codex login can’t be read.")?;
                    provider.insert("env_key", "INK_CODEX_TOKEN".into());
                    env.push(("INK_CODEX_TOKEN".into(), token));
                }
            }
            "http_headers" => {
                let fields = item.as_table_like().context(HEADERS)?;
                for (index, (header, value)) in fields.iter().enumerate() {
                    let value = text(value).context(HEADERS)?;
                    let variable = format!("INK_CODEX_HEADER_{index}");
                    headers.insert(header, variable.as_str().into());
                    env.push((variable, value));
                }
            }
            "env_http_headers" => {
                let fields = item.as_table_like().context(HEADERS)?;
                for (header, variable) in fields.iter() {
                    let variable = variable.as_str().context(HEADERS)?;
                    headers.insert(header, variable.into());
                }
            }
            _ if CODEX_PROVIDER.contains(&name) => {
                let value = item
                    .as_value()
                    .with_context(|| format!("Its Codex setting {name} can’t be read."))?;
                check_address(name, value.as_str())?;
                if let ("env_key", Some(variable)) = (name, value.as_str()) {
                    ensure!(
                        std::env::var_os(variable).is_some(),
                        "Its login is in {variable}, which Ink doesn’t have."
                    );
                }
                provider.insert(name, bare(value));
            }
            _ => bail!("Ink doesn’t know its Codex setting {name}."),
        }
    }
    if !headers.is_empty() {
        provider.insert("env_http_headers", headers.into());
    }
    Ok(provider)
}

/// The value without the comments and spaces around it in the file.
fn bare(value: &toml_edit::Value) -> toml_edit::Value {
    let mut value = value.clone();
    value.decor_mut().clear();
    value
}

/// Addresses go in arguments, which other programs on the computer can see.
fn check_address(name: &str, value: Option<&str>) -> Result<()> {
    if let Some(value) = value.filter(|_| name.ends_with("_url")) {
        let open = Url::parse(value).is_ok_and(|url| {
            url.username().is_empty() && url.password().is_none() && url.query().is_none()
        });
        ensure!(open, "Its Codex setting {name} could contain a login.");
    }
    Ok(())
}
