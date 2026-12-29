//! What setup installs, and where Windows and Ink keep things.

#[cfg(debug_assertions)]
use std::path::Path;
use std::path::PathBuf;

use rune_update::win_install::{ProductSpec, folders};

pub use rune_update::win_install::same_path as same;

pub const APP_ID: &str = "dev.ink.editor";
pub const PROG_ID: &str = "dev.ink.editor.design";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const EDITOR: &str = "ink.exe";
pub const ADAPTER: &str = "ink-mcp.exe";
pub const HOST: &str = "ink-host.exe";
pub const UNINSTALLER: &str = "ink-uninstall.exe";
pub const DOCUMENT_ICON: &str = "ink-document.ico";
pub const RECEIPT: &str = "ink-install.json";
/// Every build of setup carries at least these. The workers have to sit beside what starts them.
pub const TOOLS: [&str; 7] = [
    EDITOR,
    ADAPTER,
    HOST,
    "ink-cli.exe",
    "ink-script-worker.exe",
    "ink-image-worker.exe",
    "ink-voice-worker.exe",
];

/// The folders setup works in.
#[derive(Clone, Debug)]
pub struct Places {
    /// Where setup installs unless the user chooses another folder.
    pub root: PathBuf,
    pub start_menu: PathBuf,
    pub desktop: PathBuf,
    /// Drafts, recovery copies, thumbnails and speech models. `Library::default_root` in ink-owner
    /// decides this.
    pub library: PathBuf,
    /// Preferences. `rune::prefs` decides this from Ink's app id.
    pub settings: PathBuf,
    /// These stand in for the user's own folders, so Windows is not told about changes.
    pub sandbox: bool,
}

impl Places {
    pub fn system() -> Result<Self, String> {
        let missing = |what: &str| format!("Windows has no {what} folder for this account");
        Ok(Self {
            root: folders::user_programs()
                .ok_or_else(|| missing("Programs"))?
                .join("Ink"),
            start_menu: folders::programs().ok_or_else(|| missing("Start menu"))?,
            desktop: folders::desktop().ok_or_else(|| missing("Desktop"))?,
            library: folders::local_app_data()
                .ok_or_else(|| missing("local data"))?
                .join("Ink"),
            settings: folders::roaming_app_data()
                .ok_or_else(|| missing("app data"))?
                .join(APP_ID),
            sandbox: false,
        })
    }

    #[cfg(debug_assertions)]
    pub fn within(sandbox: &Path) -> Self {
        Self {
            root: sandbox.join("Programs").join("Ink"),
            start_menu: sandbox.join("Start menu"),
            desktop: sandbox.join("Desktop"),
            library: sandbox.join("Local").join("Ink"),
            settings: sandbox.join("Roaming").join(APP_ID),
            sandbox: true,
        }
    }

    /// Whether someone has already used Ink here, so it won't offer its first-run setup.
    pub fn is_used(&self) -> bool {
        self.settings.join("prefs.json").exists() || self.library.join("library.json").exists()
    }
}

/// Ink as Rune's installation helpers describe a product.
pub fn spec(places: &Places) -> ProductSpec {
    ProductSpec::new("Ink", APP_ID, EDITOR, VERSION)
        .with_protected_data_dirs(vec![places.library.clone(), places.settings.clone()])
}

/// A name that stays inside the folder it is joined to.
pub fn is_plain(name: &str) -> bool {
    let bad = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    !name.is_empty() && !name.contains(bad) && !name.ends_with(['.', ' '])
}
