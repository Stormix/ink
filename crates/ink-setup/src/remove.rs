//! Removes Ink. Only files that setup installed go, and drafts and settings only when asked.

use std::{fs, io, os::windows::fs::MetadataExt, path::Path};

use uuid::Uuid;

use crate::{
    install::{check_free, repair, undo},
    product::Places,
    receipt::Receipt,
    registry::{self, Before},
    running::{self, Agents},
    swap::{REPARSE_POINT, Swap},
    task::Stop,
    words::t,
};

pub fn remove(root: &Path, keep_data: bool, places: &Places) -> Result<(), Stop> {
    running::check(root, places, Agents::Refuse)?;
    if !keep_data {
        running::check_data(places)?;
    }
    repair(root, places)?;
    let receipt = Receipt::read(root).ok_or_else(|| {
        t("Setup’s record of this installation is missing or damaged, so nothing was removed.")
            .to_owned()
    })?;
    let old = receipt.untouched()?;
    check_free(root, &old)?;
    let before = Before::read(places, root)?;
    let swap = Swap::begin(root)?;
    if let Err(message) = swap.exchange(&old, &[]) {
        return Err(undo(swap, None, message.into()));
    }
    if let Err(message) = registry::remove(&receipt, places) {
        return Err(undo(swap, Some(&before), message.into()));
    }
    swap.keep()
        .map_err(|(swap, message)| undo(swap, Some(&before), message.into()))?;
    // Fails when the user keeps something else in the folder, which is the point.
    fs::remove_dir(root).ok();
    // Last, so that a removal cut off before this can be started again from Windows.
    registry::unlist(&receipt).map_err(Stop::Leftover)?;
    if !keep_data {
        erase(places).map_err(|error| {
            let message = t("Some drafts or settings are still there.");
            Stop::Leftover(format!("{message}\n{error}"))
        })?;
    }
    Ok(())
}

/// Deletes what Ink itself wrote, by name. Designs, translations or anything else the user put in
/// these folders stays, and so do the folders then.
fn erase(places: &Places) -> io::Result<()> {
    let library = &places.library;
    let has_id = |name: &str, ends: &[&str]| {
        ends.iter().any(|end| {
            name.strip_suffix(end)
                .is_some_and(|id| Uuid::parse_str(id).is_ok())
        })
    };
    let staged = |name: &str| name.starts_with(".ink-") && name.ends_with(".tmp");
    clear(&library.join("drafts"), |name| {
        has_id(name, &[".ink", ".ink.lock"]) || staged(name)
    })?;
    clear(&library.join("recovery"), |name| {
        has_id(name, &[".recovery", ".lock"]) || staged(name)
    })?;
    clear(&library.join("thumbnails"), |name| {
        has_id(name, &[".png"]) || staged(name)
    })?;
    clear(&library.join("speech").join("models"), |name| {
        let model = |file: &str| {
            name.strip_prefix(file)
                .is_some_and(|end| ["", ".verified", ".part", ".copy"].contains(&end))
        };
        name == "download.lock"
            || model("parakeet-unified-en-0.6b-Q8_0.gguf")
            || model("silero-vad-v6.2-F32.gguf")
            || model("HexCleanupTagger-3-onnx.zip")
    })?;
    clear(&library.join("speech"), |_| false)?;
    clear(library, |name| {
        matches!(
            name,
            "library.json" | "library.lock" | "library.damaged.json"
        ) || staged(name)
    })?;
    clear(&places.settings.join("languages"), |name| {
        name == "template.json"
    })?;
    clear(&places.settings, |name| {
        matches!(name, "prefs.json" | "prefs.json.lock" | "prefs.json.bad")
    })
}

fn clear(folder: &Path, ours: impl Fn(&str) -> bool) -> io::Result<()> {
    match fs::symlink_metadata(folder) {
        // A link leads to a folder that is the user's.
        Ok(meta) if !meta.is_dir() || meta.file_attributes() & REPARSE_POINT != 0 => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.file_name().to_str().is_some_and(&ours) {
            fs::remove_file(entry.path())?;
        }
    }
    fs::remove_dir(folder).ok();
    Ok(())
}
