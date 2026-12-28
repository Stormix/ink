//! Decides whether Ink can start a provider's program itself, with the program and the home folder
//! from T3 Code's settings. T3 Code doesn't have to run for that.
use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};

use super::catalog::{Config, expand};
use crate::models::Model;
use crate::{Driver, Home, connection, models, program};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Direct {
    pub driver: Driver,
    pub executable: String,
    pub home: Home,
}

/// The error tells the user why this provider goes through T3 Code.
pub(super) fn resolve(config: &Config) -> Result<Direct> {
    let (driver, command, variable, folder) = match config.driver.as_str() {
        "claudeAgent" => (Driver::Claude, "claude", "CLAUDE_CONFIG_DIR", ".claude"),
        "codex" => (Driver::Codex, "codex", "CODEX_HOME", ".codex"),
        _ => bail!("Ink can’t start this kind of program yet."),
    };
    let options = &config.options;
    ensure!(
        options.setup_mode.as_deref() != Some("managed"),
        "T3 Code manages its login."
    );
    ensure!(
        config.environment.as_ref().is_none_or(Vec::is_empty),
        "It has environment variables that only T3 Code can set."
    );
    ensure!(
        set(&options.launch_args).is_none(),
        "It has launch arguments that only T3 Code adds."
    );
    let executable = executable(set(&options.binary_path).unwrap_or(command))?;
    // T3 Code keeps a second Codex account in a shadow of the first one's home folder.
    let home = match set(&options.shadow_home_path).or(set(&options.home_path)) {
        Some(path) => {
            let folder = expand(path).filter(|folder| folder.is_dir());
            let folder = folder.with_context(|| format!("Its home folder {path} is missing."))?;
            Home {
                path: folder.components().collect(),
                custom: true,
            }
        }
        None => Home {
            path: models::home(variable, folder).context("This user has no home folder.")?,
            custom: false,
        },
    };
    connection::check(driver, &home.path)?;
    Ok(Direct {
        driver,
        executable,
        home,
    })
}

fn set(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

fn executable(value: &str) -> Result<String> {
    let found: Option<PathBuf> = if value.contains(['/', '\\']) {
        expand(value).and_then(|path| program::launcher(&path))
    } else {
        program::find(value)
    };
    found
        .and_then(|path| path.into_os_string().into_string().ok())
        .with_context(|| format!("Ink couldn’t find its program {value}."))
}

/// Leaves the settings Ink can pass to the program, with the values it takes.
pub(super) fn fit(driver: Driver, model: &mut Model) {
    let known: &[&str] = match driver {
        Driver::Claude => &["effort", "fastMode", "thinking", "contextWindow"],
        _ => &["reasoningEffort", "serviceTier"],
    };
    model.settings.retain_mut(|setting| {
        for choice in &mut setting.choices {
            if setting.id == "serviceTier" && choice.value == "priority" {
                choice.value = "fast".into();
            }
        }
        if setting.id == "effort" {
            setting.choices.retain(|choice| choice.value != "default");
        }
        known.contains(&setting.id.as_str()) && setting.choices.len() > 1
    });
}
