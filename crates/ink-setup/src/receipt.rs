//! What an installation put on this computer. Removal goes by this list and nothing else.

use std::{
    fs::File,
    path::{Path, PathBuf},
};

use rune_update::win_install::{file_sha256, registry::entry_root};
use serde::{Deserialize, Serialize};

use crate::product::{APP_ID, RECEIPT, is_plain, same};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub name: String,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choices {
    /// Open .ink files with Ink.
    pub files: bool,
    pub desktop: bool,
    /// Put the folder on PATH.
    pub path: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            files: true,
            desktop: false,
            path: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    pub app: String,
    pub version: String,
    pub root: PathBuf,
    pub files: Vec<Installed>,
    pub choices: Choices,
    /// Setup put the folder on PATH, rather than finding it there.
    pub added_path: bool,
    /// What opened .ink files before, to put back.
    pub opened_with: Option<String>,
}

impl Receipt {
    /// The receipt in `root`, if it is Ink's and was written for that folder.
    pub fn read(root: &Path) -> Option<Self> {
        let bytes = std::fs::read(root.join(RECEIPT)).ok()?;
        let receipt: Self = serde_json::from_slice(&bytes).ok()?;
        let valid = receipt.app == APP_ID
            && same(&receipt.root, root)
            && receipt.files.iter().all(|file| is_plain(&file.name));
        valid.then_some(receipt)
    }

    /// The installation Windows lists for this account.
    pub fn registered() -> Option<Self> {
        Self::read(&registered_folder()?)
    }

    /// Files that are still exactly as installed, and the receipt itself.
    pub fn untouched(&self) -> Result<Vec<String>, String> {
        let mut names = vec![];
        for file in &self.files {
            let path = self.root.join(&file.name);
            if path.exists() && hash(&path)? == file.sha256 {
                names.push(file.name.clone());
            }
        }
        names.push(RECEIPT.into());
        Ok(names)
    }
}

/// Where Windows says Ink is installed.
pub fn registered_folder() -> Option<PathBuf> {
    entry_root(APP_ID)
}

pub fn hash(path: &Path) -> Result<String, String> {
    let read = || file_sha256(&mut File::open(path)?, &mut [0; 64 * 1024]);
    let digest = read().map_err(|error| crate::swap::explain(&error, path))?;
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}
