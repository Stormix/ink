use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use uuid::Uuid;

use super::Entry;
use crate::{
    Library, Store, history,
    storage::{LIMIT, hash, write_own},
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Archive {
    version: u32,
    document: String,
    pub(super) entries: Vec<Entry>,
    #[serde(skip)]
    pub(super) root: Option<PathBuf>,
    #[serde(skip)]
    pub(super) generation: Arc<()>,
}

fn path(library: Option<&Library>, file: &Path, document: &str) -> Option<PathBuf> {
    Some(
        history::path(library, file)?
            .with_extension("ready")
            .join(format!("{:016x}", hash(document.as_bytes()))),
    )
}

// The destination can have belonged to a since-deleted copy with the same document id.
pub(crate) fn new_file(library: Option<&Library>, file: &Path, document: &str) -> Result<()> {
    if let Some(root) = path(library, file, document)
        && root.try_exists()?
    {
        fs::rename(&root, root.with_file_name(Uuid::new_v4().to_string()))?;
    }
    Ok(())
}

pub(crate) fn moved(store: &mut Store, old: &Path, new: &Path, document: &str) {
    let library = store.home.library.as_ref();
    let (Some(from), Some(to)) = (path(library, old, document), path(library, new, document))
    else {
        return;
    };
    if from == to {
        return;
    }
    let move_files = || -> Result<()> {
        new_file(library, new, document)?;
        if from.try_exists()? {
            fs::create_dir_all(to.parent().context("Missing ready folder")?)?;
            fs::rename(&from, &to)?;
        }
        Ok(())
    };
    if let Err(error) = move_files() {
        eprintln!("ink-owner: could not move ready frames: {error:#}");
    } else if let Some(archive) = &mut store.ready {
        archive.root = Some(to);
    }
}

impl Store {
    pub(super) fn ready(&mut self, document: &str) -> Result<&mut Archive> {
        if self.ready.is_none() {
            let root = self
                .home
                .project
                .as_ref()
                .map(|project| {
                    path(self.home.library.as_ref(), &project.path, document)
                        .context("Ink couldn’t locate the library for this design.")
                })
                .transpose()?;
            self.ready = Some(Archive::open(root, document)?);
        }
        self.ready
            .as_mut()
            .context("Ready records are unavailable.")
    }
}

impl Archive {
    fn open(root: Option<PathBuf>, document: &str) -> Result<Self> {
        if let Some(folder) = &root {
            let index = folder.join("index.json");
            if index.try_exists()? {
                let mut archive: Self = serde_json::from_slice(&read(&index, LIMIT)?)?;
                ensure!(
                    archive.version == 1 && archive.document == document,
                    "These ready records belong to another design or version of Ink."
                );
                for entry in &archive.entries {
                    Uuid::parse_str(&entry.target.handoff_id)
                        .context("Invalid local handoff ID.")?;
                    ensure!(
                        entry.target.document == document,
                        "The handoff belongs to another design."
                    );
                    entry.target.validate().map_err(anyhow::Error::msg)?;
                }
                archive.root = root;
                return Ok(archive);
            }
        }
        Ok(Self {
            version: 1,
            document: document.into(),
            entries: vec![],
            root,
            generation: Arc::new(()),
        })
    }

    pub(super) fn entry(&self, id: &str) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|e| e.target.handoff_id == id)
            .context("Choose a handoff for this design.")
    }

    pub(super) fn commit(&mut self, entries: Vec<Entry>) -> Result<()> {
        let old = std::mem::replace(&mut self.entries, entries);
        if let Err(error) = self.persist() {
            self.entries = old;
            return Err(error);
        }
        self.generation = Arc::new(());
        Ok(())
    }

    fn persist(&self) -> Result<()> {
        if let Some(root) = &self.root {
            let bytes = serde_json::to_vec(self)?;
            ensure!(
                bytes.len() as u64 <= LIMIT,
                "The ready history exceeds 256 MiB."
            );
            write_own(&root.join("index.json"), &bytes)?;
        }
        Ok(())
    }
}

pub(super) fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "Choose a regular file within the size limit."
    );
    let mut bytes = vec![];
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "The file exceeds the size limit."
    );
    Ok(bytes)
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Blob {
    group: String,
    number: u32,
    checksum: u64,
    #[serde(skip)]
    memory: Option<Arc<[u8]>>,
}

impl Blob {
    pub(super) fn read(&self, root: Option<&Path>, limit: u64) -> Result<Vec<u8>> {
        if let Some(bytes) = &self.memory {
            ensure!(
                bytes.len() as u64 <= limit,
                "The file exceeds the size limit."
            );
            return Ok(bytes.to_vec());
        }
        let root = root.context("The saved handoff is missing.")?;
        let group = Uuid::parse_str(&self.group)?;
        let folder = root.join(group.to_string());
        ensure!(
            fs::symlink_metadata(&folder)?.is_dir(),
            "The saved handoff folder is missing."
        );
        let bytes = read(&folder.join(self.number.to_string()), limit)?;
        ensure!(
            hash(&bytes) == self.checksum,
            "The saved handoff is damaged. Mark the frame ready again."
        );
        Ok(bytes)
    }
}

// Until the index is replaced, a failed write only leaves a disposable staging directory.
pub(super) struct Pending {
    folder: Option<TempDir>,
    group: String,
    count: u32,
}

impl Pending {
    pub(super) fn new(root: Option<&Path>) -> Result<Self> {
        let group = Uuid::new_v4().to_string();
        let folder = if let Some(root) = root {
            fs::create_dir_all(root)?;
            Some(
                tempfile::Builder::new()
                    .prefix(&group)
                    .rand_bytes(0)
                    .tempdir_in(root)?,
            )
        } else {
            None
        };
        Ok(Self {
            folder,
            group,
            count: 0,
        })
    }

    pub(super) fn write(&mut self, bytes: &[u8], limit: u64) -> Result<Blob> {
        ensure!(
            bytes.len() as u64 <= limit,
            "The handoff file exceeds the size limit."
        );
        self.count += 1;
        if let Some(folder) = &self.folder {
            write_own(&folder.path().join(self.count.to_string()), bytes)?;
        }
        Ok(Blob {
            group: self.group.clone(),
            number: self.count,
            checksum: hash(bytes),
            memory: self.folder.is_none().then(|| Arc::from(bytes)),
        })
    }

    pub(super) fn keep(self) {
        if let Some(folder) = self.folder {
            let _ = folder.keep();
        }
    }
}
