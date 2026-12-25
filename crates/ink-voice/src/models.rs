//! Gets the model files and keeps them on this computer.

use std::env;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use crate::Files;

const DAMAGED: &str = "The download is damaged. Try again.";
/// How every model file starts.
const MAGIC: &[u8] = b"GGUF";
/// Attempts in a row that may end without getting further.
const ATTEMPTS: u32 = 3;

/// A file on Hugging Face, pinned to one revision.
pub struct Model {
    pub repository: String,
    pub revision: String,
    pub name: String,
    pub size: u64,
    /// In lowercase hexadecimal.
    pub sha256: String,
}

impl Model {
    fn url(&self) -> String {
        let Self {
            repository,
            revision,
            name,
            ..
        } = self;
        format!("https://huggingface.co/{repository}/resolve/{revision}/{name}")
    }

    /// Where other programs keep this same file.
    fn copies(&self) -> Vec<PathBuf> {
        let Some(home) = env::home_dir() else {
            return Vec::new();
        };
        let data = if cfg!(windows) {
            home.join("AppData/Roaming")
        } else {
            home.join("Library/Application Support")
        };
        let cached = format!(
            ".cache/huggingface/hub/models--{}/snapshots/{}",
            self.repository.replace('/', "--"),
            self.revision
        );
        [
            home.join(".t3/userdata/speech/models"),
            data.join("com.pais.handy/models"),
            home.join(cached),
        ]
        .map(|folder| folder.join(&self.name))
        .into()
    }
}

/// What the store needs from the app that uses it.
pub trait Host {
    /// Passes the file at `url` to `take` as it arrives, from byte `from` on. `false` when the
    /// server can only send it from the start.
    fn fetch(
        &self,
        url: &str,
        from: u64,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<bool, String>;

    /// Whether the file has the size and SHA-256 of `model`.
    fn matches(&self, file: File, model: &Model) -> Result<bool, String>;
}

/// Shared with the thread that shows the progress.
#[derive(Default)]
pub struct Transfer {
    /// Bytes here so far, out of [`Store::size`].
    pub done: AtomicU64,
    pub cancelled: AtomicBool,
}

impl Transfer {
    fn check(&self) -> Result<(), String> {
        match self.cancelled.load(Relaxed) {
            true => Err(String::new()),
            false => Ok(()),
        }
    }
}

pub struct Store {
    pub folder: PathBuf,
    pub speech: Model,
    pub silence: Model,
}

impl Store {
    /// `data` is Ink's data folder.
    pub fn new(data: &Path) -> Self {
        // Development sessions start with an empty data folder each.
        #[cfg(debug_assertions)]
        let shared = env::var_os("INK_SPEECH_MODELS").map(PathBuf::from);
        #[cfg(not(debug_assertions))]
        let shared = None;
        Self {
            folder: shared.unwrap_or_else(|| data.join("speech").join("models")),
            speech: Model {
                repository: "handy-computer/parakeet-unified-en-0.6b-gguf".into(),
                revision: "7e948f21b7bdbac698d3318db9d350f1096f3b6c".into(),
                name: "parakeet-unified-en-0.6b-Q8_0.gguf".into(),
                size: 731_357_568,
                sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795".into(),
            },
            silence: Model {
                repository: "handy-computer/silero-vad-v6.2-gguf".into(),
                revision: "97bbd75179f535e4708bccdf61e9278b8b60dfc7".into(),
                name: "silero-vad-v6.2-F32.gguf".into(),
                size: 1_241_056,
                sha256: "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6".into(),
            },
        }
    }

    /// The smaller one comes first, so a download that can't work fails early.
    fn models(&self) -> [&Model; 2] {
        [&self.silence, &self.speech]
    }

    pub fn size(&self) -> u64 {
        self.models().iter().map(|model| model.size).sum()
    }

    pub fn files(&self) -> Files {
        Files {
            model: self.folder.join(&self.speech.name),
            silence: self.folder.join(&self.silence.name),
        }
    }

    /// Whether both files are here and were checked. Quick enough to ask often.
    pub fn is_ready(&self) -> bool {
        self.models().iter().all(|model| self.is_checked(model))
    }

    /// Blocking. Downloads what is missing, or uses a copy that another program has. Goes on from
    /// where an earlier download stopped. The error is empty when it was cancelled.
    pub fn install(&self, host: &impl Host, transfer: &Transfer) -> Result<(), String> {
        fs::create_dir_all(&self.folder).map_err(explain)?;
        let _lock = self.wait(transfer)?;
        let mut before = 0;
        for model in self.models() {
            if !self.is_checked(model) && !self.find(host, model)? {
                self.download(host, model, before, transfer)?;
            }
            before += model.size;
            transfer.done.store(before, Relaxed);
        }
        Ok(())
    }

    pub fn delete(&self) -> Result<(), String> {
        if !self.folder.exists() {
            return Ok(());
        }
        let lock = self.lock()?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => "Another Ink window is downloading these files".into(),
            TryLockError::Error(error) => explain(error),
        })?;
        for model in self.models() {
            for ending in ["", ".verified", ".part", ".copy"] {
                remove(&self.path(model, ending)).map_err(explain)?;
            }
        }
        Ok(())
    }

    fn path(&self, model: &Model, ending: &str) -> PathBuf {
        self.folder.join(format!("{}{ending}", model.name))
    }

    fn lock(&self) -> Result<File, String> {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.folder.join("download.lock"))
            .map_err(explain)
    }

    /// Lets one download run at a time and shows the progress of another window's meanwhile.
    fn wait(&self, transfer: &Transfer) -> Result<File, String> {
        let lock = self.lock()?;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(lock),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Err(explain(error)),
            }
            transfer.check()?;
            let here = self.models().map(|model| {
                let part = length(&self.path(model, ".part"));
                length(&self.path(model, "")).max(part).min(model.size)
            });
            transfer.done.store(here.iter().sum(), Relaxed);
            thread::sleep(Duration::from_millis(250));
        }
    }

    fn is_checked(&self, model: &Model) -> bool {
        let stamp = stamp(&self.path(model, ""), model);
        stamp.is_some() && fs::read_to_string(self.path(model, ".verified")).ok() == stamp
    }

    /// Checks a file that is here already, or takes one from another program.
    fn find(&self, host: &impl Host, model: &Model) -> Result<bool, String> {
        if self.check(host, model, &self.path(model, ""))? {
            return Ok(true);
        }
        let staged = self.path(model, ".copy");
        for copy in model.copies() {
            // The Hugging Face cache has links here, and a link to a link can break.
            let Some(copy) = copy.canonicalize().ok().filter(|c| length(c) == model.size) else {
                continue;
            };
            remove(&staged).map_err(explain)?;
            let staging =
                fs::hard_link(&copy, &staged).or_else(|_| fs::copy(&copy, &staged).map(drop));
            if staging.is_ok() && self.check(host, model, &staged)? {
                return Ok(true);
            }
            remove(&staged).map_err(explain)?;
        }
        Ok(false)
    }

    fn download(
        &self,
        host: &impl Host,
        model: &Model,
        before: u64,
        transfer: &Transfer,
    ) -> Result<(), String> {
        let path = self.path(model, ".part");
        let mut furthest = length(&path);
        let mut failures = 0;
        loop {
            transfer.check()?;
            let from = length(&path);
            if from >= model.size {
                break;
            }
            let mut file = File::options()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(explain)?;
            let mut done = from;
            transfer.done.store(before + done, Relaxed);
            let result = host.fetch(&model.url(), from, &mut |bytes| {
                transfer.check()?;
                // Public networks can answer with a page of their own.
                if done == 0 && !bytes.starts_with(&MAGIC[..bytes.len().min(MAGIC.len())]) {
                    return Err("The server sent something else. Check your connection.".into());
                }
                file.write_all(bytes).map_err(explain)?;
                done += bytes.len() as u64;
                transfer.done.store(before + done.min(model.size), Relaxed);
                match done > model.size {
                    true => Err(DAMAGED.into()),
                    false => Ok(()),
                }
            });
            drop(file);
            transfer.check()?;
            let error = match result {
                Ok(false) => {
                    remove(&path).map_err(explain)?;
                    "The server can’t continue this download".into()
                }
                Ok(true) => "The download stopped early".into(),
                Err(error) => error,
            };
            if done > furthest {
                furthest = done;
                failures = 0;
            } else {
                failures += 1;
            }
            if failures == ATTEMPTS {
                return Err(error);
            }
        }
        // The check may read what isn't on the disk yet.
        let file = File::options().append(true).open(&path);
        file.and_then(|file| file.sync_all()).map_err(explain)?;
        if self.check(host, model, &path)? {
            return Ok(());
        }
        remove(&path).map_err(explain)?;
        Err(DAMAGED.into())
    }

    /// Puts the file at `path` in its place if it is the right one.
    fn check(&self, host: &impl Host, model: &Model, path: &Path) -> Result<bool, String> {
        if length(path) != model.size || !host.matches(File::open(path).map_err(explain)?, model)? {
            return Ok(false);
        }
        let place = self.path(model, "");
        if path != place {
            fs::rename(path, &place).map_err(explain)?;
        }
        let stamp = stamp(&place, model).ok_or(DAMAGED)?;
        fs::write(self.path(model, ".verified"), stamp).map_err(explain)?;
        Ok(true)
    }
}

/// Changes whenever the file might have, so it isn't read in full each time.
fn stamp(path: &Path, model: &Model) -> Option<String> {
    let file = path.metadata().ok()?;
    let changed = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    (file.len() == model.size)
        .then(|| format!("{}:{}:{}", model.sha256, model.size, changed.as_nanos()))
}

fn length(path: &Path) -> u64 {
    path.metadata().map_or(0, |file| file.len())
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn explain(error: io::Error) -> String {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            "There isn’t enough space on this disk".into()
        }
        _ => error.to_string(),
    }
}
