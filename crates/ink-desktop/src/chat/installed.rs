//! Discover launchers without starting a program or modifying the user's settings.
use std::path::Path;

use ink_provider::{Driver, Provider, program};

pub(super) fn discover() -> Vec<Provider> {
    [
        ("claude", "Claude Code", Driver::Claude),
        ("codex", "Codex", Driver::Codex),
        ("opencode", "OpenCode", Driver::Acp),
    ]
    .into_iter()
    .filter_map(|(command, name, driver)| {
        let path = program::find(command)?;
        Some(Provider {
            id: format!("local:{command}"),
            name: name.into(),
            executable: path.into_os_string().into_string().ok()?,
            args: if driver == Driver::Acp {
                vec!["acp".into()]
            } else {
                Vec::new()
            },
            driver,
            model: String::new(),
            options: Default::default(),
            home: None,
        })
    })
    .collect()
}

pub(super) fn configured(found: &Provider, saved: &Provider) -> bool {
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
