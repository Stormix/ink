//! Replaces a set of files in one folder, or puts everything back.
//!
//! New files are written to a folder of their own inside the target, so that each one moves into
//! place with a rename. A journal on disk lets the next run undo a swap that lost power halfway.

use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    product::is_plain,
    words::{t, tf},
};

const PREFIX: &str = ".ink-setup-";
const JOURNAL: &str = "journal.json";
pub const REPARSE_POINT: u32 = 0x400;
/// Virus scanners hold a new file for a moment.
const ATTEMPTS: u32 = 20;
const PAUSE: Duration = Duration::from_millis(100);

/// Files that move. Written after every new file is complete and before the first move.
#[derive(Serialize, Deserialize)]
struct Journal {
    old: Vec<String>,
    new: Vec<String>,
}

pub struct Swap {
    root: PathBuf,
    work: PathBuf,
    /// Folders that did not exist before, innermost last.
    made: Vec<PathBuf>,
}

pub fn explain(error: &io::Error, path: &Path) -> String {
    let what = match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            return t("The disk is full. Free some space, then try again.").into();
        }
        io::ErrorKind::PermissionDenied => "Windows refused access to {0}.",
        _ => "Setup couldn’t use {0}.",
    };
    format!("{}\n{error}", tf(what, &[&path.display()]))
}

fn retry<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..ATTEMPTS {
        match work() {
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32)) => sleep(PAUSE),
            result => return result,
        }
    }
    work()
}

/// Moves a file and never replaces one.
fn shift(from: &Path, to: &Path) -> Result<(), String> {
    if to.symlink_metadata().is_ok() {
        return Err(tf(
            "{0} appeared while setup was running.",
            &[&to.display()],
        ));
    }
    retry(|| fs::rename(from, to)).map_err(|error| explain(&error, from))
}

impl Swap {
    pub fn begin(root: &Path) -> Result<Self, String> {
        let mut missing: Vec<_> = root
            .ancestors()
            .take_while(|dir| !dir.exists())
            .map(Path::to_owned)
            .collect();
        missing.reverse();
        let mut swap = Self {
            root: root.to_owned(),
            work: root.join(format!("{PREFIX}{}", Uuid::new_v4())),
            made: vec![],
        };
        for folder in missing {
            if let Err(error) = fs::create_dir(&folder) {
                swap.leave();
                return Err(explain(&error, &folder));
            }
            swap.made.push(folder);
        }
        for folder in [
            swap.work.clone(),
            swap.work.join("new"),
            swap.work.join("old"),
        ] {
            if let Err(error) = fs::create_dir(&folder) {
                swap.undo().ok();
                return Err(explain(&error, &folder));
            }
        }
        Ok(swap)
    }

    /// Where to write a new file.
    pub fn staged(&self, name: &str) -> PathBuf {
        self.work.join("new").join(name)
    }

    /// Moves `old` out of the folder and `new` in.
    pub fn exchange(&self, old: &[String], new: &[String]) -> Result<(), String> {
        let journal = Journal {
            old: old.to_vec(),
            new: new.to_vec(),
        };
        let path = self.work.join(JOURNAL);
        let written = serde_json::to_vec(&journal)
            .map_err(io::Error::from)
            .and_then(|bytes| {
                // Half a journal would look like damage to the next run.
                let draft = path.with_extension("tmp");
                let mut file = fs::File::create(&draft)?;
                io::Write::write_all(&mut file, &bytes)?;
                file.sync_all()?;
                drop(file);
                fs::rename(draft, &path)
            });
        written.map_err(|error| explain(&error, &path))?;
        for name in old {
            shift(&self.root.join(name), &self.work.join("old").join(name))?;
        }
        for name in new {
            shift(&self.staged(name), &self.root.join(name))?;
        }
        Ok(())
    }

    /// Keeps the result. The old files go once nothing holds them.
    pub fn keep(self) -> Result<(), (Self, String)> {
        let journal = self.work.join(JOURNAL);
        if let Err(error) = retry(|| fs::remove_file(&journal)) {
            let message = explain(&error, &journal);
            return Err((self, message));
        }
        clear(&self.work);
        Ok(())
    }

    /// Puts everything back as it was.
    pub fn undo(self) -> Result<(), String> {
        let result = restore(&self.root, &self.work);
        self.leave();
        result
    }

    /// Removes the folders this made, unless something is in them.
    fn leave(&self) {
        for folder in self.made.iter().rev() {
            fs::remove_dir(folder).ok();
        }
    }
}

fn restore(root: &Path, work: &Path) -> Result<(), String> {
    let path = work.join(JOURNAL);
    match fs::read(&path) {
        Ok(bytes) => {
            let damaged = || {
                tf(
                    "{0} is damaged, so setup left the files as they are.",
                    &[&path.display()],
                )
            };
            let journal: Journal = serde_json::from_slice(&bytes).map_err(|_| damaged())?;
            if !journal
                .old
                .iter()
                .chain(&journal.new)
                .all(|name| is_plain(name))
            {
                return Err(damaged());
            }
            for name in &journal.new {
                let staged = work.join("new").join(name);
                // Only a file that has left the staging folder is in the target.
                if !staged.exists() && root.join(name).exists() {
                    shift(&root.join(name), &staged)?;
                }
            }
            for name in &journal.old {
                let kept = work.join("old").join(name);
                if kept.exists() {
                    shift(&kept, &root.join(name))?;
                }
            }
            retry(|| fs::remove_file(&path)).map_err(|error| explain(&error, &path))?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(explain(&error, &path)),
    }
    clear(work);
    Ok(())
}

/// Deletes a folder of setup's own. An agent's connection can still be running from it, and then
/// the next run gets another chance.
fn clear(work: &Path) {
    // Shorter than `retry`, since an agent can hold its file for days.
    const ATTEMPTS: u32 = 5;
    for _ in 0..ATTEMPTS {
        if fs::remove_dir_all(work).is_ok() {
            return;
        }
        sleep(PAUSE);
    }
    // That stops at the first file it can't delete.
    for folder in ["old", "new"] {
        for file in fs::read_dir(work.join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            fs::remove_file(file.path()).ok();
        }
    }
}

/// Setup's own folders in `root`, left by a run that didn't finish.
fn leftovers(root: &Path) -> Vec<PathBuf> {
    let ours = |entry: &fs::DirEntry| {
        let name = entry.file_name();
        let id = name.to_str().and_then(|name| name.strip_prefix(PREFIX));
        id.is_some_and(|id| Uuid::parse_str(id).is_ok())
            && entry
                .metadata()
                .is_ok_and(|meta| meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0)
    };
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(ours)
        .map(|entry| entry.path())
        .collect()
}

fn journals(root: &Path) -> impl Iterator<Item = Vec<u8>> {
    leftovers(root)
        .into_iter()
        .filter_map(|work| fs::read(work.join(JOURNAL)).ok())
}

/// Whether an earlier run stopped while it was moving files here.
pub fn is_unfinished(root: &Path) -> bool {
    journals(root).next().is_some()
}

/// Whether that run was putting files here for the first time.
pub fn is_unfinished_first(root: &Path) -> bool {
    journals(root)
        .filter_map(|bytes| serde_json::from_slice::<Journal>(&bytes).ok())
        .any(|journal| journal.old.is_empty())
}

/// Undoes what an earlier run left halfway, and clears what it had only copied.
pub fn recover(root: &Path) -> Result<(), String> {
    leftovers(root)
        .iter()
        .try_for_each(|work| restore(root, work))
}

/// Whether the folder has nothing in it but setup's own leftovers.
pub fn is_empty(root: &Path) -> io::Result<bool> {
    let ours = leftovers(root);
    for entry in fs::read_dir(root)? {
        if !ours.contains(&entry?.path()) {
            return Ok(false);
        }
    }
    Ok(true)
}
