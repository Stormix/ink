//! Undo data is private to this computer. The design is authoritative even if
//! the process stops between replacing it and replacing its history.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use ink_engine::{Engine, History};
use ink_model::Document;
use serde::{Deserialize, Serialize};

use crate::{
    Home, Library, Owner, activity,
    storage::{LIMIT, fold, hash, write_own},
};

const VERSION: u32 = 1;
type Contents = (u64, u64);

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    document: String,
    contents: Contents,
    payload: Contents,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Saved {
    pub edits: History,
    pub names: HashMap<String, String>,
}

pub(crate) struct Checkpoint {
    pub document: Arc<Document>,
    pub base_version: u32,
    history: Option<Saved>,
    activity: activity::Log,
}

impl Owner {
    pub(crate) fn checkpoint(&self, engine: &Engine) -> Checkpoint {
        let history = engine.save_history().map(|edits| {
            let live = self.live.lock();
            let names = live
                .history
                .iter()
                .filter_map(|entry| {
                    let name = live.authors.get(&entry.author)?;
                    Some((entry.author.clone(), name.clone()))
                })
                .collect();
            Saved { edits, names }
        });
        let live = self.live.lock();
        Checkpoint {
            document: engine.shared_document(),
            base_version: live.saved_version,
            activity: live.activity.clone(),
            history,
        }
    }

    /// Historical authors do not count as connected clients.
    pub fn history_names(&self) -> HashMap<String, String> {
        self.live.lock().authors.clone()
    }
}

pub(crate) fn path(library: Option<&Library>, file: &Path) -> Option<PathBuf> {
    let root = match library {
        Some(library) => library.root.to_path_buf(),
        None => Library::default_root().ok()?,
    };
    let key = hash(fold(file).as_bytes());
    Some(root.join("history").join(format!("{key:016x}.history")))
}

pub(crate) fn project(home: &Home) -> Option<(PathBuf, Contents)> {
    let file = home.project.as_ref()?;
    Some((
        path(home.library.as_ref(), &file.path)?,
        file.seen?.contents(),
    ))
}

pub(crate) fn moved(library: Option<&Library>, old: &Path, new: &Path) {
    if let (Some(from), Some(to)) = (path(library, old), path(library, new))
        && from != to
    {
        activity::moved(&from, &to);
        let _ = fs::rename(from, to);
    }
}

pub(crate) fn contents(bytes: &[u8]) -> Contents {
    (bytes.len() as u64, hash(bytes))
}

pub(crate) type Past = (Option<Saved>, activity::Log);

pub(crate) fn load(path: &Path, design: &Document, expected: Contents) -> Past {
    (
        read(path, design, expected),
        activity::Log::read(path, expected),
    )
}

pub(super) fn read(path: &Path, design: &Document, expected: Contents) -> Option<Saved> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > LIMIT {
        return None;
    }
    let mut bytes = vec![];
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    let split = bytes.iter().rposition(|&b| b == b'\n')?;
    let header: Header = serde_json::from_slice(&bytes[split + 1..]).ok()?;
    let payload = &bytes[..split];
    if bytes.len() as u64 > LIMIT
        || header.version != VERSION
        || header.document != design.id
        || header.contents != expected
        || header.payload != contents(payload)
    {
        return None;
    }
    serde_json::from_slice(payload).ok()
}

impl Checkpoint {
    pub fn store(&self, home: &Home) {
        if let Some((path, expected)) = project(home) {
            self.write(&path, expected);
        }
    }

    pub fn write(&self, path: &Path, expected: Contents) {
        self.activity.store(path, expected);
        let Some(history) = &self.history else {
            let _ = fs::remove_file(path);
            return;
        };
        if let Err(error) = self.persist(path, expected, history) {
            eprintln!("ink-owner: could not save undo history: {error:#}");
        }
    }

    fn persist(&self, path: &Path, expected: Contents, history: &Saved) -> Result<()> {
        let mut bytes = Limited(Vec::new());
        serde_json::to_writer(&mut bytes, history)?;
        let header = Header {
            version: VERSION,
            document: self.document.id.clone(),
            contents: expected,
            payload: contents(&bytes.0),
        };
        bytes.write_all(b"\n")?;
        serde_json::to_writer(&mut bytes, &header)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        write_own(path, &bytes.0)
    }
}

// Deleted assets can add up to much more than the current document.
pub(crate) struct Limited(pub(crate) Vec<u8>);

impl Write for Limited {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > LIMIT as usize - self.0.len() {
            return Err(io::Error::other("The file exceeds 256 MiB."));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
