//! Files that are deleted unless someone saves them.

use super::FilmError;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(extension: &str) -> Result<Self, FilmError> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let name = format!(
            "ink-film-{}-{:x}-{}.{extension}",
            process::id(),
            now.unwrap_or_default().as_nanos(),
            COUNT.fetch_add(1, Ordering::Relaxed),
        );
        let path = std::env::temp_dir().join(name);
        fs::File::create_new(&path)
            .map_err(|error| format!("Could not create a temporary file: {error}"))?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn len(&self) -> u64 {
        fs::metadata(&self.0).map_or(0, |about| about.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn read(&self) -> io::Result<Vec<u8>> {
        fs::read(&self.0)
    }

    /// Copies it to a file that must not exist yet, and leaves nothing behind when that fails.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut to = fs::File::create_new(path)?;
        let copied = fs::File::open(&self.0).and_then(|mut from| io::copy(&mut from, &mut to));
        if copied.is_err() {
            drop(to);
            fs::remove_file(path).ok();
        }
        copied.map(|_| ())
    }

    pub(super) fn check_size(&self, most: u64) -> Result<(), FilmError> {
        if self.len() <= most {
            return Ok(());
        }
        Err(too_large(most))
    }
}

pub(super) fn too_large(most: u64) -> FilmError {
    FilmError::TooLarge(format!(
        "The file is larger than {} MB. Choose a smaller scale, fewer frames per second or a \
         shorter length",
        most / 1024 / 1024
    ))
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // A program that was just stopped can hold on to its files for a moment.
        for _ in 0..20 {
            match fs::remove_file(&self.0) {
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    thread::sleep(Duration::from_millis(50));
                }
                _ => return,
            }
        }
    }
}
