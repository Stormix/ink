//! Finds programs without starting them.
use std::env;
use std::path::{Path, PathBuf};

pub mod catalog;
pub mod managed;

/// Looks for `command` on the PATH and in the folders installers use.
pub fn find(command: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .collect();
    if let Some(home) = env::home_dir() {
        dirs.extend([".local/bin", ".opencode/bin", ".bun/bin"].map(|dir| home.join(dir)));
    }
    #[cfg(target_os = "macos")]
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        dirs.push(Path::new(&local).join("Programs/OpenAI/Codex/bin"));
    }
    dirs.iter().find_map(|dir| launcher(&dir.join(command)))
}

/// The program at `path`, whose ending can be left out on Windows.
pub(crate) fn launcher(path: &Path) -> Option<PathBuf> {
    let named = path.extension().is_some_and(|end| {
        ["exe", "cmd", "bat"]
            .iter()
            .any(|known| end.eq_ignore_ascii_case(known))
    });
    let endings: &[&str] = if cfg!(windows) && !named {
        &[".exe", ".cmd"]
    } else {
        &[""]
    };
    endings.iter().find_map(|end| {
        let mut file = path.as_os_str().to_owned();
        file.push(end);
        let file = PathBuf::from(file);
        (file.is_absolute() && executable(&file)).then_some(file)
    })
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
