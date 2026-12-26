//! What the user has allowed agents to do, in the open documents and outside them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, PoisonError, RwLock, Weak,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use ink_owner::{Owner, links};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::wire::Fault;

/// Permissions shared by every document served with it. By default agents can edit open documents,
/// write nothing else and read no other file.
#[derive(Clone, Default)]
pub struct Access(Arc<Shared>);

#[derive(Default)]
struct Shared {
    folders: RwLock<Vec<Folder>>,
    libraries: RwLock<Vec<LibraryFile>>,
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
    edit_permissions: Vec<(String, Weak<AtomicBool>)>,
}

#[derive(Clone)]
struct Folder {
    /// The only name agents see.
    alias: String,
    path: PathBuf,
}

/// A design agents can read to link or refresh a library. They cannot write to it.
#[derive(Clone, Debug)]
pub struct LibraryFile {
    /// What agents use to name it. A file that is allowed again gets another one.
    pub id: String,
    /// The file's name, which agents see.
    pub name: String,
    pub path: PathBuf,
}

impl Levels {
    fn revoke(&mut self) {
        self.edit_permissions.retain(|(session, weak)| {
            let Some(flag) = weak.upgrade() else {
                return false;
            };
            if self.agents.get(session).copied().unwrap_or(self.usual) == Level::Review {
                flag.store(false, Ordering::Release);
                return false;
            }
            true
        });
    }
}

impl Access {
    /// None means this session follows the window default, including future changes.
    pub fn level_override(&self, session: &str) -> Option<Level> {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.agents.get(session).copied()
    }

    pub fn level(&self, session: &str) -> Level {
        let levels = self.0.levels.read().unwrap_or_else(PoisonError::into_inner);
        levels.agents.get(session).copied().unwrap_or(levels.usual)
    }

    /// Applies from the agent's next request. One that is being committed still finishes.
    pub fn set_level(&self, session: &str, level: Level) {
        self.set_override(session, Some(level));
    }

    pub fn set_override(&self, session: &str, level: Option<Level>) {
        let mut levels = self
            .0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(level) = level {
            levels.agents.insert(session.into(), level);
        } else {
            levels.agents.remove(session);
        }
        levels.revoke();
    }

    pub(crate) fn edit_permission(&self, session: &str) -> Result<Arc<AtomicBool>, Fault> {
        let mut levels = self
            .0
            .levels
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if levels.agents.get(session).copied().unwrap_or(levels.usual) != Level::Edit {
            return Err(Fault::new(
                "not_allowed",
                "this operation requires edit access",
            ));
        }
        let allowed = Arc::new(AtomicBool::new(true));
        levels.revoke();
        levels
            .edit_permissions
            .push((session.to_owned(), Arc::downgrade(&allowed)));
        Ok(allowed)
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
        levels.revoke();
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

    /// Lets agents read one design, to use it as a library.
    pub fn allow_library(&self, file: &Path) -> Result<LibraryFile> {
        let path = links::resolve(file).map_err(anyhow::Error::msg)?;
        ensure!(path.is_file(), "{} is not available", links::display(file));
        let mut libraries = self
            .0
            .libraries
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = libraries.iter().find(|known| known.path == path) {
            return Ok(known.clone());
        }
        let library = LibraryFile {
            id: format!("file-{}", &Uuid::new_v4().simple().to_string()[..12]),
            name: unique_alias(&path, libraries.iter().map(|known| known.name.as_str())),
            path,
        };
        libraries.push(library.clone());
        Ok(library)
    }

    /// Applies from the next read. Copies that are already in a document stay there.
    pub fn revoke_library(&self, id: &str) {
        self.0
            .libraries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|known| known.id != id);
    }

    pub fn library_files(&self) -> Vec<LibraryFile> {
        self.0
            .libraries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn library_file(&self, id: &str) -> Option<LibraryFile> {
        self.library_files()
            .into_iter()
            .find(|known| known.id == id)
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
