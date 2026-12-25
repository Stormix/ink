//! Finds and reads the designs that libraries are linked from. Nothing here writes to them.

use std::hash::{DefaultHasher, Hasher};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use ink_model::Document;
use ink_model::design::starters::{self, SCHEME};

use crate::Place;

const LARGEST: u64 = 256 * 1024 * 1024;

/// A library as it was when it was read.
pub struct Found {
    pub document: Document,
    /// Changes whenever the file's content does.
    pub version: String,
}

/// When a file was saved and how large it is, to notice a change without reading it.
pub type Stamp = (SystemTime, u64);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

/// A path as people write it, without Windows’ long-path prefix.
pub fn display(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
    }
}

#[cfg(windows)]
pub fn local_root(path: &Path) -> Option<char> {
    use std::path::Prefix;
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) if path.is_absolute() => {
            Some(letter.into())
        }
        _ => None,
    }
}

#[cfg(target_os = "macos")]
pub fn local_root(path: &Path) -> Option<char> {
    // Library watches run without a file dialog. Avoid triggering a network automount.
    if !path.is_absolute() || path.as_os_str().as_encoded_bytes().starts_with(b"//") {
        return None;
    }
    let mut depth = 0usize;
    for part in path.components() {
        match part {
            Component::ParentDir => depth = depth.saturating_sub(1),
            Component::Normal(name) => {
                if depth == 0
                    && (name.eq_ignore_ascii_case("net") || name.eq_ignore_ascii_case("Network"))
                {
                    return None;
                }
                depth += 1;
            }
            _ => {}
        }
    }
    Some('/')
}

/// The file picker and the saved design may spell the same Windows drive differently.
pub fn relative_link(folder: &Path, file: &Path) -> Option<String> {
    if local_root(folder)? != local_root(file)? {
        return None;
    }
    let skip = if cfg!(windows) { 2 } else { 1 };
    let from = folder.components().skip(skip).collect::<Vec<_>>();
    let to = file.components().skip(skip).collect::<Vec<_>>();
    let shared = from
        .iter()
        .zip(&to)
        .take_while(|(a, b)| {
            a == b || (cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
        })
        .count();
    if shared == to.len() {
        return None;
    }
    let up = std::iter::repeat_n("..", from.len() - shared);
    let down = to[shared..]
        .iter()
        .map(|part| part.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?;
    Some(up.chain(down).collect::<Vec<_>>().join("/"))
}

/// How a link names a library: from the design's folder when both are on one drive, so the pair
/// can move together.
pub fn source(path: &Path, folder: Option<&Path>) -> String {
    folder
        .and_then(|folder| relative_link(folder, path))
        .unwrap_or_else(|| display(path).replace('\\', "/"))
}

/// Where a library is, given the folder of the design that links it.
pub fn locate(source: &str, folder: Option<&Path>) -> Result<PathBuf, String> {
    let path = Path::new(source.strip_prefix("//?/").unwrap_or(source));
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        folder
            .ok_or("Save this design first, so its libraries can be found")?
            .join(path)
    };
    // Links from opened designs are followed without asking. Never probe UNC or device paths.
    if local_root(&path).is_none()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ink"))
    {
        return Err("Choose an .ink library on a local drive".into());
    }
    Ok(path)
}

/// The file itself, with links resolved, so that two ways to name it compare equal.
pub fn resolve(path: &Path) -> Result<PathBuf, String> {
    let Place::File(path) = Place::file(path).map_err(|error| format!("{error:#}"))? else {
        return Err("Choose a saved design".into());
    };
    if local_root(&path).is_none() {
        return Err("Choose an .ink library on a local drive".into());
    }
    Ok(path)
}

/// Reads the library a link names, which can be a starter.
pub fn read(source: &str, folder: Option<&Path>) -> Result<Found, String> {
    match source.strip_prefix(SCHEME) {
        Some(key) => starter(key).ok_or_else(|| format!("There is no starter {key}")),
        None => read_file(&resolve(&locate(source, folder)?)?),
    }
}

pub fn starter(key: &str) -> Option<Found> {
    let document = starters::document(key)?;
    let version = format!("{key}-{}", document.revision);
    Some(Found { document, version })
}

/// Reads a path from [`resolve`].
pub fn read_file(path: &Path) -> Result<Found, String> {
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", display(path));
    let metadata = std::fs::metadata(path).map_err(|error| failed(&error))?;
    if !metadata.is_file() {
        return Err("Choose a regular .ink file".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(LARGEST + 1).read_to_end(&mut data))
        .map_err(|error| failed(&error))?;
    if data.len() as u64 > LARGEST {
        return Err("The library is larger than 256 MiB".into());
    }
    let mut hasher = DefaultHasher::new();
    hasher.write(&data);
    Ok(Found {
        document: serde_json::from_slice(&data).map_err(|error| failed(&error))?,
        version: format!("{:016x}", hasher.finish()),
    })
}
