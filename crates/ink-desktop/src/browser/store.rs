//! What Ink keeps of a design's pages on the canvas between sessions: where each one is, its
//! address, where it was scrolled to and a picture. It stays in Ink's data folder on this
//! computer and never goes into the design file, which other people and agents read.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{OnceLock, mpsc},
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

/// A design nobody opened for this long loses what was kept for it.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub frames: Vec<Frame>,
    /// Where imported layers came from, by layer.
    pub sources: BTreeMap<String, Source>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    pub id: String,
    pub page: String,
    /// The design frame it was opened beside.
    pub source: Option<String>,
    pub area: [f32; 4],
    pub url: String,
    pub title: String,
    /// Where the page was scrolled to, as the page itself describes it.
    pub place: String,
    /// The addresses before this one, oldest first.
    pub back: Vec<String>,
}

/// The page and the element a layer was imported from, so it can be imported again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub url: String,
    pub selector: String,
    /// How wide the page was.
    pub width: u32,
}

enum Job {
    Write(PathBuf, Vec<u8>),
    Remove(PathBuf),
    Sweep(PathBuf),
}

/// One thread writes everything, so a later change never lands before an earlier one.
fn post(job: Job) {
    static WRITER: OnceLock<Option<mpsc::Sender<Job>>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (jobs, queue) = mpsc::channel();
        std::thread::Builder::new()
            .name("ink-browser-store".into())
            .spawn(move || {
                for job in queue {
                    match job {
                        Job::Write(path, bytes) => write(&path, &bytes),
                        Job::Remove(path) if path.is_dir() => drop(fs::remove_dir_all(path)),
                        Job::Remove(path) => drop(fs::remove_file(path)),
                        Job::Sweep(root) => sweep(&root),
                    }
                }
            })
            .ok()
            .map(|_| jobs)
    });
    if let Some(writer) = writer {
        let _ = writer.send(job);
    }
}

/// Replaces the file in one step, so a crash leaves the old one or the new one.
fn write(path: &Path, bytes: &[u8]) {
    let Some(folder) = path.parent() else { return };
    let partial = path.with_extension("part");
    if fs::create_dir_all(folder).is_ok() && fs::write(&partial, bytes).is_ok() {
        let _ = fs::rename(&partial, path);
    }
}

fn sweep(root: &Path) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let used = entry
            .path()
            .join(LIST)
            .metadata()
            .and_then(|file| file.modified());
        let old = match used {
            Ok(used) => SystemTime::now()
                .duration_since(used)
                .is_ok_and(|age| age > KEEP),
            // A folder without a list is left over from a design that closed its last page.
            Err(_) => true,
        };
        if old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

const LIST: &str = "pages.json";

fn root() -> Option<PathBuf> {
    let root = ink_owner::Library::default_root().ok()?;
    Some(root.join("browser").join("pages"))
}

/// The folder of one design. Its id is part of a path here, so only plain ones get a folder.
fn folder(document: &str) -> Option<PathBuf> {
    let plain = !document.is_empty()
        && document.len() <= 80
        && document
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    plain.then(|| root().map(|root| root.join(document)))?
}

fn picture(document: &str, frame: &str) -> Option<PathBuf> {
    Some(folder(document)?.join(format!("{frame}.png")))
}

/// What was kept for a design, and removes what other designs no longer need.
pub fn open(document: &str) -> Kept {
    static SWEPT: OnceLock<()> = OnceLock::new();
    SWEPT.get_or_init(|| {
        if let Some(root) = root() {
            post(Job::Sweep(root));
        }
    });
    folder(document)
        .and_then(|folder| fs::read(folder.join(LIST)).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(document: &str, kept: &Kept) {
    let Some(folder) = folder(document) else {
        return;
    };
    if kept.frames.is_empty() && kept.sources.is_empty() {
        return post(Job::Remove(folder));
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(kept) {
        post(Job::Write(folder.join(LIST), bytes));
    }
}

/// A PNG of the page as it last looked.
pub fn save_picture(document: &str, frame: &str, file: Vec<u8>) {
    if let Some(path) = picture(document, frame) {
        post(Job::Write(path, file));
    }
}

pub fn read_picture(document: &str, frame: &str) -> Option<Vec<u8>> {
    fs::read(picture(document, frame)?).ok()
}

pub fn forget_picture(document: &str, frame: &str) {
    if let Some(path) = picture(document, frame) {
        post(Job::Remove(path));
    }
}
