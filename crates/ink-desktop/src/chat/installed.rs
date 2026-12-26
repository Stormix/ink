//! Discover launchers without starting a program or modifying the user's settings.
use std::{env, path::Path};

use ink_provider::{Driver, Provider};

pub(super) fn discover() -> Vec<Provider> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .collect();
    if let Some(home) = env::home_dir() {
        dirs.extend([".local/bin", ".opencode/bin", ".bun/bin"].map(|dir| home.join(dir)));
    }
    #[cfg(target_os = "macos")]
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from));
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        dirs.push(Path::new(&local).join("Programs/OpenAI/Codex/bin"));
    }
    let extensions: &[&str] = if cfg!(windows) {
        &["exe", "cmd"]
    } else {
        &[""]
    };
    [
        ("claude", "Claude Code", Driver::Claude),
        ("codex", "Codex", Driver::Codex),
        ("opencode", "OpenCode", Driver::Acp),
    ]
    .into_iter()
    .filter_map(|(command, name, driver)| {
        let path = dirs
            .iter()
            .flat_map(|dir| {
                extensions
                    .iter()
                    .map(move |ext| dir.join(command).with_extension(ext))
            })
            .find(|path| path.is_absolute() && executable(path))?;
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
        })
    })
    .collect()
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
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
