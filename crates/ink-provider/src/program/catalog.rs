//! The same launch settings drive both local discovery and manual setup.
use std::path::{Path, PathBuf};

use crate::{Driver, Provider};

pub struct Agent {
    pub command: &'static str,
    pub name: &'static str,
    pub driver: Driver,
    pub args: &'static [&'static str],
    pub guide: &'static str,
    pub login: &'static str,
}

pub static AGENTS: &[Agent] = &[
    Agent {
        command: "claude",
        name: "Claude Code",
        driver: Driver::Claude,
        args: &[],
        guide: "https://code.claude.com/docs/en/setup",
        login: "auth login",
    },
    Agent {
        command: "codex",
        name: "Codex",
        driver: Driver::Codex,
        args: &[],
        guide: "https://developers.openai.com/codex/cli/",
        login: "login",
    },
    Agent {
        command: "opencode",
        name: "OpenCode",
        driver: Driver::Acp,
        args: &["acp"],
        guide: "https://opencode.ai/docs/",
        login: "auth login",
    },
    Agent {
        command: "gemini",
        name: "Gemini CLI",
        driver: Driver::Acp,
        args: &["--acp"],
        guide: "https://geminicli.com/docs/get-started/installation/",
        login: "",
    },
    Agent {
        command: "copilot",
        name: "GitHub Copilot CLI",
        driver: Driver::Acp,
        args: &["--acp"],
        guide: "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli",
        login: "",
    },
];

impl Agent {
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_ascii_lowercase();
        self.name.to_ascii_lowercase().contains(&query)
            || self.command.contains(&query)
            || self.args.iter().any(|arg| arg.contains(&query))
    }

    /// Keep model checks on the connection Chat actually lists, including alternate paths.
    pub fn saved<'a>(
        &self,
        found: Option<&Provider>,
        saved: &'a [Provider],
    ) -> Option<&'a Provider> {
        saved
            .iter()
            .find(|p| {
                p.driver == self.driver
                    && p.args
                        .iter()
                        .map(String::as_str)
                        .eq(self.args.iter().copied())
                    && p.name.eq_ignore_ascii_case(self.name)
            })
            .or_else(|| {
                let found = found?;
                saved.iter().find(|p| configured(found, p))
            })
    }

    pub fn provider(&self, executable: String) -> Provider {
        Provider {
            id: format!("local:{}", self.command),
            name: self.name.into(),
            executable,
            args: self.args.iter().map(|arg| (*arg).into()).collect(),
            driver: self.driver,
            model: String::new(),
            options: Default::default(),
            home: None,
        }
    }
}

pub fn configured(found: &Provider, saved: &Provider) -> bool {
    if found.id == saved.id {
        return true;
    }
    let path = Path::new(&saved.executable);
    let installed = Path::new(&found.executable);
    found.driver == saved.driver
        && found.args == saved.args
        && (path == installed
            || (cfg!(windows) && saved.executable.eq_ignore_ascii_case(&found.executable))
            || path.file_name() == Some(path.as_os_str())
                && path.file_stem() == installed.file_stem())
}

pub fn discover(mut find: impl FnMut(&Agent) -> Option<PathBuf>) -> Vec<Provider> {
    AGENTS
        .iter()
        .filter_map(|agent| {
            let path = find(agent)?;
            Some(agent.provider(path.into_os_string().into_string().ok()?))
        })
        .collect()
}
