//! Named checkpoints outlive both their source draft and its local undo history.

mod publication;

use super::{Library, Place, checked, now};
use crate::{
    Authority, Owner, history,
    storage::{LIMIT, Trouble, hash, write_own},
};
use anyhow::{Context, Result, ensure};
use ink_model::Document;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NamedCheckpoint {
    pub id: String,
    pub name: String,
    pub note: String,
    pub created: u64,
    pub revision: u64,
    pub size: u64,
    pub design: String,
    document: String,
    place: Option<Place>,
    checksum: u64,
}

impl NamedCheckpoint {
    pub fn belongs_to(&self, document: &str, place: &Place) -> bool {
        self.document == document && self.place.as_ref().is_some_and(|p| p.key() == place.key())
    }
}

#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    entries: Vec<NamedCheckpoint>,
}

pub struct FrozenCheckpoint {
    owner: Owner,
    document: Arc<Document>,
    fork: Arc<OnceLock<Place>>,
    created: u64,
}

impl Owner {
    /// Capture the published revision without waiting for the disk or a later edit.
    pub fn freeze_checkpoint(&self) -> Result<FrozenCheckpoint> {
        ensure!(
            matches!(self.authority, Authority::Local),
            "Only the designer can save checkpoints."
        );
        let live = self.live.lock();
        ensure!(
            live.place.is_some(),
            "Save this design in the library first."
        );
        Ok(FrozenCheckpoint {
            owner: self.clone(),
            document: live.document.clone(),
            fork: live.checkpoint_fork.clone(),
            created: now(),
        })
    }
}

impl FrozenCheckpoint {
    /// Run on a worker. Serialize before taking the store lock shared with rename and first save.
    pub fn save(self, name: &str, note: &str) -> Result<NamedCheckpoint> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Enter a checkpoint name.");
        let bytes = encode(&*self.document)?;
        let checksum = hash(&bytes);
        let store = self.owner.store.lock();
        let library = store
            .home
            .library
            .as_ref()
            .context("The local library is unavailable.")?;
        let live = self.owner.live.lock();
        ensure!(
            live.document.id == self.document.id,
            "The design changed. Try again."
        );
        let entry = NamedCheckpoint {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            note: note.trim().into(),
            created: self.created,
            document: self.document.id.clone(),
            revision: self.document.revision,
            design: live.document.name.clone(),
            place: self.fork.get().cloned().or_else(|| store.place()),
            size: bytes.len() as u64,
            checksum,
        };
        drop(live);
        let folder = library.root.join("checkpoints");
        fs::create_dir_all(&folder)?;
        ensure!(fs::symlink_metadata(&folder)?.is_dir(), Trouble::Folder);
        let _lock = library.lock_index("checkpoints.lock")?;
        let mut index = library.checkpoint_index()?;
        let path = library.snapshot_path(&entry.id)?;
        index.entries.push(entry.clone());
        publication::publish(&path, &bytes, &encode(&index)?, write_own)?;
        Ok(entry)
    }
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut buffer = history::Limited(Vec::new());
    serde_json::to_writer(&mut buffer, value)?;
    Ok(buffer.0)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file() && meta.len() <= LIMIT, Trouble::Damaged);
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, Trouble::TooLarge);
    Ok(bytes)
}

impl Library {
    /// An interrupted publish or deletion can leave a snapshot outside the index.
    pub(super) fn sweep_checkpoints(&self) {
        let root = self.root.join("checkpoints");
        if !root.join("index.json").is_file() {
            return;
        }
        let Ok(Some(_lock)) = crate::storage::lock(&self.root.join("checkpoints.lock")) else {
            return;
        };
        let Ok(index) = self.read_checkpoint_index() else {
            return;
        };
        let retained: HashSet<_> = index.entries.into_iter().map(|e| e.id).collect();
        for file in fs::read_dir(root).into_iter().flatten().flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str() else { continue };
            let staged = name.starts_with(".ink-") && name.ends_with(".tmp");
            let orphan = name
                .strip_suffix(".snapshot")
                .is_some_and(|id| checked(id).is_ok() && !retained.contains(id));
            if (staged || orphan) && super::is_old(&file) {
                let _ = fs::remove_file(file.path());
            }
        }
    }

    fn snapshot_path(&self, id: &str) -> Result<PathBuf> {
        let root = self.root.join("checkpoints");
        ensure!(fs::symlink_metadata(&root)?.is_dir(), Trouble::Folder);
        Ok(root.join(format!("{}.snapshot", checked(id)?)))
    }

    fn checkpoint_index(&self) -> Result<Index> {
        if !self.root.join("checkpoints/index.json").try_exists()? {
            return Ok(Index {
                version: 1,
                entries: vec![],
            });
        }
        self.read_checkpoint_index()
    }

    fn read_checkpoint_index(&self) -> Result<Index> {
        let root = self.root.join("checkpoints");
        ensure!(fs::symlink_metadata(&root)?.is_dir(), Trouble::Folder);
        let path = root.join("index.json");
        let index: Index = serde_json::from_slice(&read(&path)?)?;
        ensure!(
            index.version == 1,
            "This checkpoint library needs another version of Ink."
        );
        let mut seen = HashSet::new();
        for entry in &index.entries {
            let id = Uuid::parse_str(&entry.id)?;
            ensure!(
                id.to_string() == entry.id && seen.insert(id) && entry.size <= LIMIT,
                Trouble::Damaged
            );
        }
        Ok(index)
    }

    fn publish(&self, index: &Index) -> Result<()> {
        write_own(&self.root.join("checkpoints/index.json"), &encode(index)?)
    }

    pub fn checkpoints(&self) -> Result<Vec<NamedCheckpoint>> {
        let mut entries = self.checkpoint_index()?.entries;
        entries.reverse();
        entries.sort_by_key(|e| std::cmp::Reverse(e.created));
        Ok(entries)
    }

    pub(crate) fn rebind_checkpoints(
        &self,
        from: Option<&Place>,
        to: &Place,
        document: &Document,
    ) -> Result<()> {
        if !self.root.join("checkpoints/index.json").try_exists()? {
            return Ok(());
        }
        let _lock = self.lock_index("checkpoints.lock")?;
        let mut index = self.checkpoint_index()?;
        let mut changed = false;
        for entry in &mut index.entries {
            if from.is_some_and(|p| entry.belongs_to(&document.id, p)) {
                entry.place = Some(to.clone());
                entry.design.clone_from(&document.name);
            } else if entry.belongs_to(&document.id, to) {
                // A new file can reuse the path and ID of a deleted copy.
                entry.place = None;
            } else {
                continue;
            }
            changed = true;
        }
        if changed {
            self.publish(&index)?;
        }
        Ok(())
    }

    pub fn delete_checkpoint(&self, id: &str) -> Result<()> {
        let _lock = self.lock_index("checkpoints.lock")?;
        let mut index = self.checkpoint_index()?;
        let i = index
            .entries
            .iter()
            .position(|e| e.id == id)
            .context("This checkpoint is no longer in the library.")?;
        let path = self.snapshot_path(id)?;
        let removed = index.entries.remove(i);
        self.publish(&index)?;
        if let Err(error) = fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            index.entries.insert(i, removed);
            self.publish(&index)?;
            return Err(error).context("Ink couldn’t free the checkpoint’s disk space.");
        }
        Ok(())
    }

    pub fn restore_checkpoint(&self, id: &str) -> Result<Owner> {
        let (entry, mut document) = self.read_checkpoint(id)?;
        document.name = entry.name;
        self.independent_draft(document)
    }

    pub(crate) fn read_checkpoint(&self, id: &str) -> Result<(NamedCheckpoint, Document)> {
        let entry = self
            .checkpoint_index()?
            .entries
            .into_iter()
            .find(|e| e.id == id)
            .context("This checkpoint is no longer in the library.")?;
        let path = self.snapshot_path(id)?;
        let bytes = read(&path)?;
        ensure!(
            history::contents(&bytes) == (entry.size, entry.checksum),
            Trouble::Damaged
        );
        drop(bytes);
        let document = crate::read_saved(&path).map_err(anyhow::Error::msg)?;
        ensure!(
            document.id == entry.document && document.revision == entry.revision,
            Trouble::Damaged
        );
        Ok((entry, document))
    }

    pub(crate) fn independent_draft(&self, mut document: Document) -> Result<Owner> {
        document.id = Uuid::new_v4().to_string();
        document.revision = 0;
        for comment in &mut document.comments {
            comment.request_to = None;
            comment.variation = None;
        }
        let owner = self.create(document)?;
        // Even a blank restored design needs its own durable draft, never a recovery fallback.
        {
            let mut store = owner.store.lock();
            let document = owner.live.lock().document.clone();
            let project = store
                .home
                .project
                .as_mut()
                .context("The draft is unavailable.")?;
            if project.seen.is_none() {
                project.write(&document)?;
                owner.live.lock().saved = Some(document.revision);
                owner.settled(&mut store, &document);
            }
        }
        Ok(owner)
    }
}
