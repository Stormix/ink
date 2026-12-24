//! Which folder setup may install in.

use std::path::{Component, Path, PathBuf, Prefix};

use rune_update::win_install::checked_path_for;

use crate::{
    product::{Places, spec},
    receipt::Receipt,
    swap,
    words::t,
};

pub const UNSUITABLE: &str = "Ink can’t be installed in this folder. Choose another one.";

/// Fills in variables such as `%LOCALAPPDATA%`.
pub fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text.trim().trim_matches('"');
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let found = after
            .split_once('%')
            .and_then(|(name, after)| Some((std::env::var(name).ok()?, after)));
        match found {
            Some((value, after)) => {
                out.push_str(&value);
                rest = after;
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

/// `folder`, or an Ink folder in it when it already has something else in it.
pub fn suggest(folder: &Path) -> PathBuf {
    let free = !is_local(folder)
        || Receipt::read(folder).is_some()
        || swap::is_empty(folder).unwrap_or(true);
    if free {
        folder.into()
    } else {
        folder.join("Ink")
    }
}

/// Whether the folder is on a drive in this computer. Asking a disconnected one takes a while.
fn is_local(folder: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const RAM_DISK: u32 = 6;
    let Some(Component::Prefix(prefix)) = folder.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let root = [letter.into(), b':'.into(), b'\\'.into(), 0];
    // SAFETY: `root` ends with a zero and outlives the call.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    matches!(kind, REMOVABLE | FIXED | RAM_DISK)
}

/// Checks that Ink can have the folder to itself, or has it already.
pub fn check(folder: &Path, places: &Places) -> Result<PathBuf, &'static str> {
    if !is_local(folder) {
        return Err(t(UNSUITABLE));
    }
    if folder.to_string_lossy().contains([';', '%']) {
        return Err(t("Choose a folder without ; or % in its path."));
    }
    let root = checked_path_for(&spec(places), folder).map_err(|_| t(UNSUITABLE))?;
    if !root.exists() || Receipt::read(&root).is_some() || swap::is_unfinished(&root) {
        return Ok(root);
    }
    match swap::is_empty(&root) {
        Ok(true) => Ok(root),
        Ok(false) => Err(t("This folder has other files in it. Choose an empty one.")),
        Err(_) => Err(t(UNSUITABLE)),
    }
}
