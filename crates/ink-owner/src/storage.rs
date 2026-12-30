//! One Ink file on disk: its lock, atomic replacement and detection of changes made elsewhere.

use anyhow::{Context, Result, bail, ensure};
use ink_model::Document;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempPath;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

pub(crate) const LIMIT: u64 = 256 * 1024 * 1024;
/// Another owner may still be letting go of a file it has just closed.
const LEASE_ATTEMPTS: usize = 10;
const LEASE_PAUSE: Duration = Duration::from_millis(50);

/// A failure in words the user can act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    Busy,
    Open,
    Full,
    Denied,
    Folder,
    Missing,
    Unreachable,
    Exists,
    TooLarge,
    Damaged,
    Unknown,
    Different,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "Another program is using the file. Close it there, then try again.",
            Self::Open => "The design is already open in another Ink window or by an agent.",
            Self::Full => "The disk is full. Free some space, then try again.",
            Self::Denied => platform::DENIED,
            Self::Folder => {
                "Ink can’t write in this folder, which it needs to do to open a design. Copy the file to another folder first."
            }
            Self::Missing => "The file or its folder can’t be found.",
            Self::Unreachable => "The drive or network folder is disconnected.",
            Self::Exists => {
                "A file with that name already exists. Choose another name, since Ink doesn’t replace it."
            }
            Self::TooLarge => "The design is larger than 256 MB, the most one Ink file can hold.",
            Self::Damaged => "The file is incomplete or damaged. Ink left it as it is.",
            Self::Unknown => {
                "The file isn’t a design this version of Ink can read. A newer version may have made it."
            }
            Self::Different => {
                "The file now holds a different design. Save yours somewhere else, then open the file."
            }
        })
    }
}
impl std::error::Error for Trouble {}

impl Trouble {
    fn of(error: &io::Error) -> Option<Self> {
        match error.raw_os_error() {
            Some(code) if platform::BUSY.contains(&code) => return Some(Self::Busy),
            Some(code) if platform::UNREACHABLE.contains(&code) => return Some(Self::Unreachable),
            _ => {}
        }
        Some(match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::Full,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::Denied,
            ErrorKind::NotFound | ErrorKind::NotADirectory => Self::Missing,
            ErrorKind::AlreadyExists => Self::Exists,
            _ => return None,
        })
    }
}

/// What went wrong and what to do about it, or the technical causes when Ink has no advice.
pub fn explain(error: &anyhow::Error) -> String {
    let known = error.downcast_ref::<Trouble>().copied().or_else(|| {
        error
            .chain()
            .filter_map(|cause| cause.downcast_ref())
            .find_map(Trouble::of)
    });
    known.map_or_else(|| format!("{error:#}"), |trouble| trouble.to_string())
}

/// Reads a design, telling a damaged file from one made by something newer.
pub(crate) fn parse(bytes: &[u8]) -> Result<Document> {
    serde_json::from_slice(bytes).map_err(|error| {
        let trouble = if error.is_data() {
            Trouble::Unknown
        } else {
            Trouble::Damaged
        };
        anyhow::Error::new(error).context(trouble)
    })
}

/// Reads only the saved snapshot, including from extensionless Git blobs and checkpoints.
pub fn read_saved(path: &Path) -> Result<Document, String> {
    let (bytes, _) = read_whole(path).map_err(|error| explain(&error))?;
    let document = parse(&bytes).map_err(|error| explain(&error))?;
    drop(bytes);
    document.validate()?;
    Ok(document)
}

/// Identifies file contents. The time only saves rereading a file that nothing has touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fingerprint {
    size: u64,
    modified: u64,
    hash: u64,
}

impl Fingerprint {
    fn of(bytes: &[u8], meta: &Metadata) -> Self {
        Self {
            size: bytes.len() as u64,
            modified: platform::modified(meta),
            hash: hash(bytes),
        }
    }

    fn untouched(&self, meta: &Metadata) -> bool {
        self.size == meta.len() && self.modified == platform::modified(meta)
    }

    pub fn same_contents(&self, other: &Self) -> bool {
        self.size == other.size && self.hash == other.hash
    }

    pub fn contents(self) -> (u64, u64) {
        (self.size, self.hash)
    }
}

/// Stored in recovery files, so it must not vary between builds like the standard hasher may.
pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut state = 0xcbf2_9ce4_8422_2325_u64;
    for chunk in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        state = (state ^ u64::from_le_bytes(word))
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .rotate_left(29);
    }
    state
}

/// The file was edited, replaced or removed by something other than this owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalChange {
    pub path: PathBuf,
    /// The file is gone, rather than different.
    pub missing: bool,
    pub(crate) found: Option<Fingerprint>,
}

impl std::fmt::Display for ExternalChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        if self.missing {
            write!(f, "{name} was moved or deleted outside Ink")
        } else {
            write!(f, "{name} was changed outside Ink")
        }
    }
}
impl std::error::Error for ExternalChange {}

pub(crate) struct Project {
    pub path: PathBuf,
    /// The contents this owner last read or wrote. `None` until the file exists.
    pub seen: Option<Fingerprint>,
    _lease: File,
}

impl Project {
    pub fn normalize(path: &Path) -> Result<PathBuf> {
        let name = path.file_name().context("missing file name")?;
        ensure!(is_ink(path), "choose a file with the .ink extension");
        ensure!(
            !name.to_string_lossy().contains(':'),
            "invalid project filename"
        );
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = parent
            .canonicalize()
            .context("project folder unavailable")?
            .join(name);
        if path.try_exists()? {
            ensure!(path.is_file(), "project is not a regular file");
            let target = path.canonicalize()?;
            ensure!(
                is_ink(&target),
                "project link does not point to an Ink file"
            );
            return Ok(target);
        }
        Ok(path)
    }

    pub fn acquire(path: &Path) -> Result<Self> {
        let path = Self::normalize(path)?;
        Ok(Self {
            _lease: lease(&path)?,
            path,
            seen: None,
        })
    }

    pub fn exists(&self) -> Result<bool> {
        Ok(self.path.try_exists()?)
    }

    pub fn read(&mut self) -> Result<Document> {
        let (document, seen) = self.load()?;
        self.seen = Some(seen);
        Ok(document)
    }

    /// Reads the file without accepting its contents as this owner's own.
    pub fn load(&self) -> Result<(Document, Fingerprint)> {
        let (bytes, meta) = read_whole(&self.path)?;
        Ok((parse(&bytes)?, Fingerprint::of(&bytes, &meta)))
    }

    /// Looks for a change made elsewhere. `known` is the last one found, which avoids rereading.
    pub fn check(&mut self, known: Option<&ExternalChange>) -> Result<Option<ExternalChange>> {
        let Some(seen) = self.seen else {
            return Ok(None);
        };
        Ok(match compare(&self.path, seen, known)? {
            Ok(same) => {
                self.seen = Some(same);
                None
            }
            Err(change) => Some(change),
        })
    }

    /// Writes the whole file or leaves the old one. Refuses to replace contents this owner has not
    /// seen, with an [`ExternalChange`] as the error.
    pub fn write(&mut self, document: &Document) -> Result<()> {
        // Writing a large design only to find the file changed would take a while.
        if let Ok(Some(change)) = self.check(None) {
            bail!(change);
        }
        let staged = Staged::new(&self.path, document)?;
        self.seen = Some(match self.seen {
            Some(seen) => staged.replace(&self.path, seen)?,
            None => staged.place(&self.path)?,
        });
        Ok(())
    }

    /// Renames the file, and never onto another one. The lock moves with it.
    pub fn rename(&mut self, stem: &str) -> Result<()> {
        let target = self.path.with_file_name(format!("{stem}.ink"));
        if target == self.path {
            return Ok(());
        }
        // Changing only the case keeps the same directory entry and the same lock.
        let same = fold(&target) == fold(&self.path);
        let lease = if same { None } else { Some(lease(&target)?) };
        ensure!(
            same || !target.try_exists()?,
            "{stem}.ink already exists in this folder"
        );
        let mut file = TempPath::try_from_path(&self.path)?;
        // This is the user's file, so no failure may delete it.
        file.disable_cleanup(true);
        if let Err(error) = file.persist_noclobber(&target) {
            // The failed move marked the file as temporary.
            let _ = error.path.keep();
            return Err(error.error).context("could not rename the file");
        }
        self.path = target;
        if let Some(lease) = lease {
            self._lease = lease;
        }
        Ok(())
    }
}

/// Paths that name the same file on a case-insensitive volume compare equal.
pub(crate) fn fold(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn is_ink(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ink"))
}

/// The lock is a separate file because it must survive replacement of the document's own entry.
/// Every Ink version uses this name.
fn lease(path: &Path) -> Result<File> {
    let name = path.with_extension("ink.lock");
    for attempt in 0..LEASE_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(LEASE_PAUSE);
        }
        let held =
            lock(&name).map_err(|error| match error.downcast_ref().and_then(Trouble::of) {
                Some(Trouble::Denied) => error.context(Trouble::Folder),
                _ => error,
            })?;
        if let Some(lease) = held {
            return Ok(lease);
        }
    }
    Err(anyhow::Error::new(Trouble::Open).context(format!("{} is in use", path.display())))
}

/// Takes an exclusive lock that ends with the process. `None` when someone else has it.
pub(crate) fn lock(path: &Path) -> Result<Option<File>> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .context("cannot open project lock")?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error).context("cannot lock the project"),
    }
}

/// Compares a file with contents seen earlier. Gives back their current fingerprint, or what is
/// there instead.
pub(crate) fn compare(
    path: &Path,
    seen: Fingerprint,
    known: Option<&ExternalChange>,
) -> Result<Result<Fingerprint, ExternalChange>> {
    let change = |found: Option<Fingerprint>| ExternalChange {
        path: path.to_owned(),
        missing: found.is_none(),
        found,
    };
    // Shares everything, so that looking never gets in another program's way.
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if is_missing(&error) => return Ok(Err(change(None))),
        Err(error) => return Err(error.into()),
    };
    let meta = file.metadata()?;
    if seen.untouched(&meta) {
        return Ok(Ok(seen));
    }
    if let Some(known) = known
        && known.path == path
        && known.found.is_some_and(|found| found.untouched(&meta))
    {
        return Ok(Err(known.clone()));
    }
    let found = fingerprint(&mut file, &meta)?;
    Ok(if found.same_contents(&seen) {
        Ok(found)
    } else {
        Err(change(Some(found)))
    })
}

fn is_missing(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn fingerprint(file: &mut File, meta: &Metadata) -> Result<Fingerprint> {
    if meta.len() > LIMIT {
        // Ink never writes a file this large, so its size alone marks it as someone else's.
        return Ok(Fingerprint {
            size: meta.len(),
            modified: platform::modified(meta),
            hash: 0,
        });
    }
    let bytes = read_bounded(file, meta)?;
    Ok(Fingerprint::of(&bytes, meta))
}

/// Virus scanners and sync clients hold files for a moment after they change.
fn patiently<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..6 {
        match attempt() {
            Err(error) if platform::may_pass(&error) => {
                std::thread::sleep(Duration::from_millis(60));
            }
            result => return result,
        }
    }
    attempt()
}

pub(crate) fn read_whole(path: &Path) -> Result<(Vec<u8>, Metadata)> {
    // Opening a FIFO for reading could wait indefinitely for a writer.
    ensure!(path.metadata()?.is_file(), "Choose a regular file.");
    let mut file = patiently(|| platform::hold(path)).context("could not read the Ink file")?;
    let meta = file.metadata()?;
    let bytes = read_bounded(&mut file, &meta)?;
    Ok((bytes, meta))
}

fn read_bounded(file: &mut File, meta: &Metadata) -> Result<Vec<u8>> {
    const CHANGED: &str = "The file changed while Ink was reading it. Try again.";
    ensure!(meta.is_file(), "Choose a regular file.");
    ensure!(meta.len() <= LIMIT, Trouble::TooLarge);
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    Read::by_ref(file)
        .take(meta.len())
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == meta.len(), CHANGED);
    // Windows hold() denies writes. On macOS even a same-size edit can race the read.
    #[cfg(target_os = "macos")]
    {
        use std::io::Seek;
        file.rewind()?;
        let mut buffer = [0; 64 * 1024];
        for chunk in bytes.chunks(buffer.len()) {
            let part = &mut buffer[..chunk.len()];
            file.read_exact(part)?;
            ensure!(part == chunk, CHANGED);
        }
    }
    // An atomic save can put a different file at the path. Check only the open handle.
    let after = file.metadata()?;
    ensure!(
        after.len() == meta.len() && platform::modified(&after) == platform::modified(meta),
        CHANGED
    );
    Ok(bytes)
}

/// A complete file on disk beside its destination, not yet visible under the final name.
struct Staged {
    file: TempPath,
    contents: Fingerprint,
}

impl Staged {
    fn new(path: &Path, document: &Document) -> Result<Self> {
        let bytes = serde_json::to_vec(document)?;
        ensure!(bytes.len() as u64 <= LIMIT, Trouble::TooLarge);
        let file = stage(path, &bytes)?;
        let contents = Fingerprint::of(&bytes, &fs::metadata(&file)?);
        Ok(Self { file, contents })
    }

    fn place(self, path: &Path) -> Result<Fingerprint> {
        self.file
            .persist_noclobber(path)
            .map_err(|error| error.error)
            .context("choose a new file name; existing files are protected")?;
        Ok(self.contents)
    }

    fn replace(self, path: &Path, seen: Fingerprint) -> Result<Fingerprint> {
        let guard = match patiently(|| platform::hold(path)) {
            Ok(guard) => Some(guard),
            Err(error) if is_missing(&error) => None,
            Err(error) => return Err(error).context("another program is using the Ink file"),
        };
        if let Err(change) = compare(path, seen, None)? {
            bail!(change);
        }
        // Holding the old file keeps others from writing into it before the swap. File systems
        // that cannot replace an open file get a second attempt without it.
        if swap(&self.file, path).is_err() {
            drop(guard);
            if let Err(change) = compare(path, seen, None)? {
                bail!(change);
            }
            patiently(|| swap(&self.file, path)).context("could not replace Ink project")?;
        }
        Ok(self.contents)
    }
}

fn swap(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// Writes bytes to a flushed temporary file in the destination's folder.
fn stage(path: &Path, bytes: &[u8]) -> Result<TempPath> {
    let folder = path.parent().context("invalid project path")?;
    let mut file = tempfile::Builder::new()
        .prefix(".ink-")
        .suffix(".tmp")
        .tempfile_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    // Clears the temporary attribute, which would otherwise stay on the finished file.
    let path = file.into_temp_path().keep()?;
    Ok(TempPath::try_from_path(path)?)
}

/// Replaces one of the library's own files.
pub(crate) fn write_own(path: &Path, bytes: &[u8]) -> Result<()> {
    let file = stage(path, bytes)?;
    patiently(|| swap(&file, path))?;
    Ok(())
}

/// Writes a separate document to a new file, without opening or locking it.
pub(crate) fn write_copy(folder: &Path, name: &str, document: &Document) -> Result<PathBuf> {
    let stem = match name.len().checked_sub(4) {
        Some(end) if name.is_char_boundary(end) && name[end..].eq_ignore_ascii_case(".ink") => {
            &name[..end]
        }
        _ => name,
    };
    ensure!(
        file_stem(stem).is_ok_and(|safe| safe == stem),
        "'{name}' is not a plain file name"
    );
    let folder = folder.canonicalize().context("the folder is unavailable")?;
    ensure!(folder.is_dir(), "the destination is not a folder");
    let path = folder.join(format!("{stem}.ink"));
    Staged::new(&path, document)?.place(&path)?;
    Ok(path)
}

/// Turns a design name into a file name Windows accepts, without the extension.
pub(crate) fn file_stem(name: &str) -> Result<String> {
    let replaced: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let stem = replaced.trim().trim_end_matches(['.', ' ']);
    ensure!(!stem.is_empty(), "enter a name for the file");
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    let numbered = device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|rest| {
            let mut rest = rest.chars();
            rest.next()
                .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c))
                && rest.next().is_none()
        });
    ensure!(
        !numbered
            && !matches!(
                device.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ),
        "Windows reserves the name {stem}"
    );
    Ok(stem.to_owned())
}
