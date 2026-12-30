//! Chat history belongs to one design in the local library. A .ink file never carries it.

use super::{Library, Place};
use crate::{
    Authority, Owner,
    storage::{self, LIMIT, Trouble, write_own},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs, io::ErrorKind, path::PathBuf};

/// A pending write. Reserve it on the editor thread before dispatching to a worker.
pub struct ChatStore {
    owner: Owner,
    write: u64,
}

impl Owner {
    /// No file means the designer has not opted in.
    pub fn load_chats(&self) -> Result<Option<Vec<u8>>> {
        self.check_chat_access()?;
        let store = self.store.lock();
        let (Some(library), Some(place)) = (&store.home.library, store.place()) else {
            return Ok(None);
        };
        let document = self.live.lock().document.clone();
        let path = library.chat_path(&place, &document.id)?;
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
            Ok(meta) => {
                ensure!(meta.is_file(), Trouble::Damaged);
                Ok(Some(storage::read_whole(&path)?.0))
            }
        }
    }

    fn check_chat_access(&self) -> Result<()> {
        ensure!(
            matches!(self.authority, Authority::Local),
            "Only the designer can access chat history."
        );
        Ok(())
    }

    /// Supersede any older write, including a queued write overtaken by a deletion.
    pub fn chat_store(&self) -> ChatStore {
        let mut live = self.live.lock();
        if matches!(self.authority, Authority::Local) {
            live.chat_write += 1;
        }
        ChatStore {
            owner: self.clone(),
            write: live.chat_write,
        }
    }
}

impl ChatStore {
    /// Passing None also turns off history for this design.
    pub fn save(self, chats: Option<&[u8]>) -> Result<()> {
        let owner = self.owner;
        owner.check_chat_access()?;
        let mut store = owner.store.lock();
        let document = {
            let live = owner.live.lock();
            if self.write != live.chat_write {
                return Ok(());
            }
            live.document.clone()
        };
        let library = store
            .home
            .library
            .as_ref()
            .context("The local library is unavailable.")?;
        let place = store
            .place()
            .context("Save this design in the library first.")?;
        let path = library.chat_path(&place, &document.id)?;
        let Some(chats) = chats else {
            return remove(path);
        };
        ensure!(
            chats.len() as u64 <= LIMIT,
            "Chat history exceeds 256 MB. Delete older chats and try again."
        );
        fs::create_dir_all(library.root.join("chats"))?;
        // Without a first canvas edit a blank draft normally disappears on close.
        if matches!(place, Place::Draft(_))
            && store
                .home
                .project
                .as_ref()
                .is_some_and(|p| p.seen.is_none())
        {
            ensure!(
                owner.write_draft(&mut store, &owner.current()),
                "Save the design before keeping chat history."
            );
        }
        write_own(&path, chats)
    }
}

impl Library {
    fn chat_folder(&self) -> Result<PathBuf> {
        let folder = self.root.join("chats");
        if folder.try_exists()? {
            ensure!(fs::symlink_metadata(&folder)?.is_dir(), Trouble::Folder);
        }
        Ok(folder)
    }

    fn chat_path(&self, place: &Place, document: &str) -> Result<PathBuf> {
        let key = Sha256::new()
            .chain_update(place.key())
            .chain_update([0])
            .chain_update(document)
            .finalize();
        let name = match place {
            Place::Draft(id) => format!("{id}-{key:x}.chat"),
            Place::File(_) => format!("{key:x}.chat"),
        };
        Ok(self.chat_folder()?.join(name))
    }

    pub(crate) fn rebind_chats(
        &self,
        from: Option<&Place>,
        to: &Place,
        document: &str,
    ) -> Result<()> {
        let target = self.chat_path(to, document)?;
        if let Some(from) = from {
            let source = self.chat_path(from, document)?;
            if source == target {
                return Ok(());
            }
            if source.try_exists()? {
                return Ok(fs::rename(source, target)?);
            }
        }
        // A new file can reuse the path and ID of a deleted copy.
        remove(target)
    }

    pub(super) fn delete_draft_chats(&self, id: &str) -> Result<()> {
        let folder = self.chat_folder()?;
        if folder.try_exists()? {
            let prefix = format!("{id}-");
            for entry in fs::read_dir(folder)? {
                let entry = entry?;
                let name = entry.file_name();
                if name
                    .to_str()
                    .is_some_and(|s| s.starts_with(&prefix) && s.ends_with(".chat"))
                {
                    remove(entry.path())?;
                }
            }
        }
        Ok(())
    }
}

fn remove(path: PathBuf) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}
