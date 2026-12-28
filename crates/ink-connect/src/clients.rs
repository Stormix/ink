//! Where each client keeps its MCP servers and what an entry looks like there. Every path and
//! shape is from that client's own documentation: see `docs/agents.md` for the pages.

use std::path::PathBuf;

use anyhow::Result;
use serde_json::{Value, json};

use crate::jsonc::{self, Out, Set};
use crate::{Env, NAME, toml};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    ClaudeCode,
    Codex,
    Cursor,
    OpenCode,
    GeminiCli,
    ClaudeDesktop,
    Kiro,
    Zed,
}

pub(crate) enum Format {
    /// JSON, read with comments and trailing commas in case the client allows them.
    Json,
    Toml,
}

pub(crate) enum Shape {
    /// `command` and `args`.
    Command,
    /// The same with `"type": "stdio"`.
    Stdio,
    /// OpenCode: `"type": "local"` and the program with its arguments in `command`.
    Local,
}

pub(crate) struct Spec {
    pub file: PathBuf,
    pub format: Format,
    /// The objects that lead to the entry.
    pub path: Vec<&'static str>,
    pub shape: Shape,
    /// Files and folders the client makes, which show it was used here.
    pub signs: Vec<PathBuf>,
    pub programs: &'static [&'static str],
}

impl Client {
    pub const ALL: [Self; 8] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::Cursor,
        Self::OpenCode,
        Self::GeminiCli,
        Self::ClaudeDesktop,
        Self::Kiro,
        Self::Zed,
    ];

    /// The name to type on a command line.
    pub fn id(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::OpenCode => "opencode",
            Self::GeminiCli => "gemini",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Kiro => "kiro",
            Self::Zed => "zed",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::OpenCode => "OpenCode",
            Self::GeminiCli => "Gemini CLI",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Kiro => "Kiro",
            Self::Zed => "Zed",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|client| client.id() == id)
    }

    /// What has to happen in the client before it sees a change to its file.
    pub fn after(self) -> &'static str {
        match self {
            Self::ClaudeCode | Self::Codex | Self::OpenCode | Self::GeminiCli => {
                "Start a new session to use the change."
            }
            Self::Cursor => "Restart the editor, then turn Ink on under its MCP settings.",
            Self::ClaudeDesktop => "Quit Claude Desktop completely and start it again.",
            Self::Kiro => "Kiro reads the file again when it is saved.",
            Self::Zed => "Look for Ink under Settings, AI, MCP Servers in Zed.",
        }
    }

    pub(crate) fn spec(self, env: &Env) -> Spec {
        let home = &env.home;
        let config = || {
            env.var("XDG_CONFIG_HOME")
                .unwrap_or_else(|| home.join(".config"))
        };
        let json = |folder: PathBuf, file: &str, key: &'static str, shape, programs| Spec {
            file: folder.join(file),
            format: Format::Json,
            path: vec![key, NAME],
            shape,
            signs: vec![folder],
            programs,
        };
        match self {
            Self::ClaudeCode => {
                let folder = env.var("CLAUDE_CONFIG_DIR");
                let file = folder
                    .clone()
                    .unwrap_or_else(|| home.clone())
                    .join(".claude.json");
                Spec {
                    signs: vec![file.clone(), folder.unwrap_or_else(|| home.join(".claude"))],
                    file,
                    format: Format::Json,
                    path: vec!["mcpServers", NAME],
                    shape: Shape::Command,
                    programs: &["claude"],
                }
            }
            Self::Codex => {
                let folder = env.var("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
                Spec {
                    file: folder.join("config.toml"),
                    format: Format::Toml,
                    path: vec!["mcp_servers", NAME],
                    shape: Shape::Command,
                    signs: vec![folder],
                    programs: &["codex"],
                }
            }
            Self::Cursor => json(
                home.join(".cursor"),
                "mcp.json",
                "mcpServers",
                Shape::Stdio,
                &[],
            ),
            Self::OpenCode => {
                // The documentation names only this folder, on every system.
                let folder = home.join(".config").join("opencode");
                let file = match folder.join("opencode.jsonc") {
                    with_comments if with_comments.is_file() => with_comments,
                    _ => folder.join("opencode.json"),
                };
                Spec {
                    file,
                    ..json(folder, "", "mcp", Shape::Local, &["opencode"])
                }
            }
            Self::GeminiCli => {
                let root = env.var("GEMINI_CLI_HOME").unwrap_or_else(|| home.clone());
                json(
                    root.join(".gemini"),
                    "settings.json",
                    "mcpServers",
                    Shape::Command,
                    &["gemini"],
                )
            }
            Self::ClaudeDesktop => {
                let folder = if cfg!(windows) {
                    env.roaming().join("Claude")
                } else if cfg!(target_os = "macos") {
                    home.join("Library")
                        .join("Application Support")
                        .join("Claude")
                } else {
                    home.join(".config").join("Claude")
                };
                json(
                    folder,
                    "claude_desktop_config.json",
                    "mcpServers",
                    Shape::Command,
                    &[],
                )
            }
            Self::Kiro => {
                let spec = json(
                    home.join(".kiro").join("settings"),
                    "mcp.json",
                    "mcpServers",
                    Shape::Command,
                    &[],
                );
                Spec {
                    signs: vec![home.join(".kiro")],
                    ..spec
                }
            }
            Self::Zed => {
                let folder = if cfg!(windows) {
                    env.roaming().join("Zed")
                } else {
                    config().join("zed")
                };
                json(
                    folder,
                    "settings.json",
                    "context_servers",
                    Shape::Command,
                    &["zed"],
                )
            }
        }
    }
}

impl Spec {
    pub fn installed(&self, env: &Env) -> bool {
        self.signs.iter().any(|sign| sign.exists())
            || self.programs.iter().any(|name| env.has_program(name))
    }

    /// The objects that lead to the entry in this file. OpenCode moved its servers from `mcp` to
    /// `mcp.servers`, and a file that still has the first layout keeps it.
    pub fn path(&self, text: &str) -> Vec<&'static str> {
        if !matches!(self.shape, Shape::Local) {
            return self.path.clone();
        }
        let (new, old) = (vec!["mcp", "servers", NAME], vec!["mcp", NAME]);
        let Ok(root) = jsonc::parse(text) else {
            return new;
        };
        let Some(servers) = jsonc::find(&root, &["mcp"]).and_then(|mcp| mcp.members()) else {
            return new;
        };
        let nested = servers
            .iter()
            .any(|m| m.key == "servers" && m.value.members().is_some());
        let flat = |member: &jsonc::Member| {
            let has = |key| member.value.member(key).is_some();
            member.key != "servers" && (has("type") || has("command"))
        };
        match servers.iter().any(|m| m.key == NAME && flat(m)) {
            true => old,
            false if nested => new,
            false if servers.iter().any(flat) => old,
            false => new,
        }
    }

    /// True when the file holds nothing, which is how a file Ink made looks without its entry.
    pub fn empty(&self, text: &str) -> bool {
        match self.format {
            Format::Json => jsonc::parse(text)
                .is_ok_and(|root| root.members().is_some_and(|members| members.is_empty())),
            Format::Toml => text.trim().is_empty(),
        }
    }

    /// Writes the entry. With `merge`, only what Ink sets changes in an entry that is there.
    pub fn put(
        &self,
        text: &str,
        path: &[&str],
        entry: &[(String, Value)],
        merge: bool,
    ) -> Result<Set> {
        match self.format {
            Format::Toml => toml::put(text, path, entry, merge),
            Format::Json if merge => {
                let mut text = text.to_owned();
                // A member that is new comes first, so the first one goes in last.
                for (key, value) in entry.iter().rev() {
                    let member = [path, &[key.as_str()]].concat();
                    text = jsonc::set(&text, &member, &Out::Value(value.clone()))?.text;
                }
                Ok(Set {
                    text,
                    created: Vec::new(),
                })
            }
            Format::Json => {
                let entry = entry
                    .iter()
                    .map(|(k, v)| (k.clone(), Out::Value(v.clone())));
                jsonc::set(text, path, &Out::Object(entry.collect()))
            }
        }
    }

    pub fn remove(&self, text: &str, path: &[&str], prune: &[String]) -> Result<String> {
        match self.format {
            Format::Json => jsonc::remove(text, path, prune),
            Format::Toml => toml::remove(text, path, prune),
        }
    }
}

impl Shape {
    /// The entry that starts `command` with `args`.
    pub fn entry(&self, command: &str, args: &[String]) -> Vec<(String, Value)> {
        let pair = |key: &str, value: Value| (key.to_owned(), value);
        match self {
            Self::Command => vec![pair("command", command.into()), pair("args", json!(args))],
            Self::Stdio => vec![
                pair("type", "stdio".into()),
                pair("command", command.into()),
                pair("args", json!(args)),
            ],
            Self::Local => {
                let line: Vec<&str> = std::iter::once(command)
                    .chain(args.iter().map(String::as_str))
                    .collect();
                vec![pair("type", "local".into()), pair("command", json!(line))]
            }
        }
    }

    /// The program an entry starts and its arguments, if it is a local program at all.
    pub fn launch(&self, entry: &Value) -> Option<(String, Vec<String>)> {
        let strings = |value: &Value| -> Option<Vec<String>> {
            let items = value.as_array()?.iter();
            items.map(|item| item.as_str().map(str::to_owned)).collect()
        };
        let kind = entry.as_object()?.get("type").map(Value::as_str);
        if entry.get("url").is_some() {
            return None;
        }
        match self {
            Self::Command | Self::Stdio => {
                if !matches!(kind, None | Some(Some("stdio"))) {
                    return None;
                }
                let args = entry.get("args").map_or(Some(Vec::new()), strings)?;
                Some((entry.get("command")?.as_str()?.to_owned(), args))
            }
            Self::Local => {
                if !matches!(kind, None | Some(Some("local"))) {
                    return None;
                }
                let mut line = strings(entry.get("command")?)?.into_iter();
                Some((line.next()?, line.collect()))
            }
        }
    }
}
