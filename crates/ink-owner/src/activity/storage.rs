use std::{
    fs::{self, File},
    io::{BufRead, BufReader, ErrorKind, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::{Log, MAX_EVENTS, MAX_TARGETS, RETENTION};
use crate::{Home, Library, history, library::now, storage::write_own};

const VERSION: u8 = 1;
const LIMIT: u64 = 32 * 1024 * 1024;
type Contents = (u64, u64);

#[derive(Serialize, Deserialize)]
struct Header {
    version: u8,
    contents: Contents,
    oldest_ms: u64,
    checksum: Contents,
}

/// A cache hint for one place. Clearing activity does not touch the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActivityStamp {
    design: (u64, SystemTime),
    activity: (u64, SystemTime),
}

impl ActivityStamp {
    pub(crate) fn read(design: &Path, history: &Path) -> Option<Self> {
        let stamp = |path: &Path, limit: u64| {
            let meta = fs::symlink_metadata(path).ok()?;
            if !meta.is_file() || meta.len() > limit {
                return None;
            }
            Some((meta.len(), meta.modified().ok()?))
        };
        Some(Self {
            activity: stamp(&location(history), LIMIT)?,
            design: stamp(design, crate::storage::LIMIT)?,
        })
    }
}

// Project keys are the same 16 hex digits as undo history. Recovery keys are UUIDs.
fn location(history: &Path) -> PathBuf {
    history
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("activity")
        .join(history.file_stem().unwrap())
        .with_extension("activity")
}

fn lock(folder: &Path) -> Result<File> {
    ensure!(
        fs::symlink_metadata(folder)?.is_dir(),
        "Invalid activity folder"
    );
    Library::lock_at(folder, "write.lock")
}

fn unlink(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub(crate) fn remove(history: &Path) -> Result<()> {
    let path = location(history);
    if path.try_exists()? {
        let _guard = lock(path.parent().unwrap())?;
        unlink(&path)?;
    }
    Ok(())
}

pub(crate) fn moved(from: &Path, to: &Path) {
    let (from, to) = (location(from), location(to));
    if let Ok(_guard) = lock(from.parent().unwrap()) {
        let _ = unlink(&to);
        let _ = fs::rename(from, to);
    }
}

fn open(path: &Path) -> Result<(Header, impl Read + use<>)> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "Invalid activity file"
    );
    let mut input = BufReader::new(File::open(path)?.take(LIMIT + 1));
    let mut line = Vec::new();
    input.by_ref().take(512).read_until(b'\n', &mut line)?;
    let header: Header = serde_json::from_slice(&line)?;
    ensure!(header.version == VERSION, "Unknown activity format");
    Ok((header, input))
}

fn decode(mut input: impl Read, header: &Header) -> Result<Log> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    ensure!(
        history::contents(&bytes) == header.checksum,
        "Damaged activity"
    );
    let mut log: Log = serde_json::from_slice(&bytes)?;
    log.expire();
    ensure!(
        log.events.len() <= MAX_EVENTS && log.targets <= MAX_TARGETS,
        "Invalid activity size"
    );
    Ok(log)
}

impl Log {
    pub(crate) fn saved(home: &Home) -> Self {
        history::project(home)
            .map(|(path, key)| Self::read(&path, key))
            .unwrap_or_default()
    }

    pub(crate) fn read(history: &Path, expected: Contents) -> Self {
        if let Ok((header, input)) = open(&location(history))
            && header.contents == expected
            && let Ok(log) = decode(input, &header)
        {
            return log;
        }
        Self::default()
    }

    pub(crate) fn store(&self, history: &Path, contents: Contents) {
        let mut current = self.clone();
        current.expire();
        let path = location(history);
        let save = || -> Result<()> {
            if current.events.is_empty() {
                return remove(history);
            }
            let folder = path.parent().context("Missing activity folder")?;
            fs::create_dir_all(folder)?;
            let bytes = current.encode(contents)?;
            let _guard = lock(folder)?;
            write_own(&path, &bytes)
        };
        if save().is_err() {
            eprintln!("ink-owner: could not save local activity");
        }
    }

    fn encode(&self, contents: Contents) -> Result<Vec<u8>> {
        let payload = serde_json::to_vec(self)?;
        let header = Header {
            version: VERSION,
            contents,
            oldest_ms: self
                .events
                .iter()
                .map(|e| e.time_ms)
                .min()
                .unwrap_or_default(),
            checksum: history::contents(&payload),
        };
        let mut bytes = serde_json::to_vec(&header)?;
        bytes.push(b'\n');
        bytes.extend(payload);
        ensure!(bytes.len() as u64 <= LIMIT, "Activity too large");
        Ok(bytes)
    }
}

/// Read only the header of unexpired logs. Recheck under the writer lock before replacing one.
pub(crate) fn sweep(library: &Library) {
    let folder = library.root.join("activity");
    if !fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    let cutoff = now().saturating_sub(RETENTION);
    for file in fs::read_dir(&folder).into_iter().flatten().flatten() {
        let path = file.path();
        if file
            .file_name()
            .to_str()
            .is_some_and(|s| s.starts_with(".ink-") && s.ends_with(".tmp"))
            && file
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86400)
        {
            let _ = unlink(&path);
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "activity")
            || !open(&path).is_ok_and(|(header, _)| header.oldest_ms <= cutoff)
        {
            continue;
        }
        if let Ok(_guard) = lock(&folder)
            && let Ok((header, input)) = open(&path)
            && header.oldest_ms <= cutoff
            && let Ok(log) = decode(input, &header)
        {
            if log.events.is_empty() {
                let _ = unlink(&path);
            } else if let Ok(bytes) = log.encode(header.contents) {
                let _ = write_own(&path, &bytes);
            }
        }
    }
}
