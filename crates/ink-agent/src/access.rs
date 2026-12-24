//! What the user has allowed agents to do, in the open documents and outside them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use anyhow::{Context, Result, ensure};
use ink_owner::Owner;
use serde_json::{Value, json};

use crate::wire::Fault;

/// Permissions shared by every document served with it. By default agents can edit open documents
/// and write nothing else.
#[derive(Clone, Default)]
pub struct Access(Arc<Shared>);

#[derive(Default)]
struct Shared {
    folders: RwLock<Vec<Folder>>,
    levels: RwLock<Levels>,
}

/// What an agent may do in open documents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Change, undo and save, and everything below.
    #[default]
    Edit,
    /// Read, capture, point at layers and comment.
    Review,
}

#[derive(Default)]
struct Levels {
    usual: Level,
    /// By session, which is the same for an agent in every document.
    agents: HashMap<String, Level>,
}

#[derive(Clone)]
struct Folder {
    /// The only name agents see.
    alias: String,
    path: PathBuf,
}

impl Access {
    pub fn level(&self, session: &str) -> Level {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.agents.get(session).copied().unwrap_or(levels.usual)
    }

    /// Applies from the agent's next request. One that is being committed still finishes.
    pub fn set_level(&self, session: &str, level: Level) {
        let mut levels = self
            .0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        levels.agents.insert(session.into(), level);
    }

    pub fn usual_level(&self) -> Level {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.usual
    }

    /// For every agent without a level of its own, including those that connect later.
    pub fn set_usual_level(&self, level: Level) {
        let mut levels = self
            .0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        levels.usual = level;
    }

    pub(crate) fn check_edit(&self, session: &str) -> Result<(), Fault> {
        match self.level(session) {
            Level::Edit => Ok(()),
            Level::Review => Err(Fault::new(
                "not_allowed",
                "the user lets you read and comment on this document but not change it; leave a comment, or ask them to allow edits in Ink",
            )),
        }
    }

    /// Lets agents save copies directly inside `folder`. Returns the name they use for it.
    pub fn allow_copies(&self, folder: &Path) -> Result<String> {
        let path = folder
            .canonicalize()
            .with_context(|| format!("{} is not available", folder.display()))?;
        ensure!(path.is_dir(), "{} is not a folder", folder.display());
        let mut folders = self
            .0
            .folders
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = folders.iter().find(|known| known.path == path) {
            return Ok(known.alias.clone());
        }
        let alias = unique_alias(&path, folders.iter().map(|folder| folder.alias.as_str()));
        folders.push(Folder {
            alias: alias.clone(),
            path,
        });
        Ok(alias)
    }

    /// Works for a folder that no longer exists too.
    pub fn revoke_copies(&self, folder: &Path) {
        let path = folder.canonicalize();
        self.0
            .folders
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|known| known.path != folder && path.as_ref().ok() != Some(&known.path));
    }

    pub fn copy_folders(&self) -> Vec<(String, PathBuf)> {
        self.folders()
            .into_iter()
            .map(|folder| (folder.alias, folder.path))
            .collect()
    }

    pub(crate) fn aliases(&self) -> Vec<String> {
        self.folders()
            .into_iter()
            .map(|folder| folder.alias)
            .collect()
    }

    fn folders(&self) -> Vec<Folder> {
        self.0
            .folders
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// A short name for `path` that no other entry uses, ignoring case.
pub(crate) fn unique_alias<'a>(path: &Path, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<_> = taken.map(str::to_lowercase).collect();
    let name = path
        .file_name()
        .map_or_else(|| "root".into(), |name| name.to_string_lossy().into_owned());
    (1..)
        .map(|n| {
            if n == 1 {
                name.clone()
            } else {
                format!("{name} {n}")
            }
        })
        .find(|name| !taken.contains(&name.to_lowercase()))
        .expect("the range is unbounded")
}

pub fn save_copy(owner: &Owner, access: &Access, folder: &str, name: &str) -> Result<Value, Fault> {
    let folders = access.folders();
    let Some(folder) = folders.iter().find(|known| known.alias == folder) else {
        let allowed: Vec<_> = folders.iter().map(|folder| &folder.alias).collect();
        return Err(Fault::new(
            "not_allowed",
            if allowed.is_empty() {
                "the user has not allowed any folder for copies; ask them to add one in Ink".into()
            } else {
                format!("'{folder}' is not an allowed folder; choose one of {allowed:?}")
            },
        ));
    };
    // A folder swapped for a link since it was allowed is not the folder the user chose.
    if folder.path.canonicalize().ok().as_ref() != Some(&folder.path) {
        return Err(Fault::new(
            "not_allowed",
            format!("'{}' has moved or is no longer available", folder.alias),
        ));
    }
    let name = file_name(name)?;
    if folder.path.join(&name).symlink_metadata().is_ok() {
        return Err(Fault::new(
            "exists",
            format!("'{name}' already exists there; choose a new name"),
        ));
    }
    let copy = owner.save_copy(&folder.path, &name).map_err(|error| {
        eprintln!("ink-agent: could not save a copy: {error:#}");
        Fault::new("save_failed", "Ink could not write the copy; try a different file name, or ask the user to check the folder")
    })?;
    Ok(json!({
        "folder": folder.alias,
        "file": name,
        "copy_document_id": copy.document,
        "revision": copy.revision,
    }))
}

fn file_name(name: &str) -> Result<String, Fault> {
    let bad = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    if name.trim().is_empty() || name.len() > 200 || name.contains(bad) || name.starts_with('.') {
        return Err(Fault::invalid(
            "file_name must be a plain file name without a folder",
        ));
    }
    let name = match name.rsplit_once('.') {
        Some((_, extension)) if extension.eq_ignore_ascii_case("ink") => name.to_owned(),
        _ => format!("{name}.ink"),
    };
    Ok(name)
}
