//! Installs or updates Ink. Whatever stops it, the computer is left as it was.

use std::path::{Path, PathBuf};

use crate::{
    location,
    payload::Payload,
    product::{ADAPTER, APP_ID, Places, RECEIPT, VERSION},
    receipt::{Choices, Receipt},
    registry::{self, Before},
    running::{self, Agents},
    swap::{self, Swap, explain},
    task::{Stop, Task},
    words::{t, tf},
};

/// Returns the folder Ink is in.
pub fn install(
    folder: &Path,
    choices: Choices,
    places: &Places,
    task: &Task,
) -> Result<PathBuf, Stop> {
    let allowed = || location::check(folder, places).map_err(Stop::Folder);
    let root = allowed()?;
    running::check(&root, places, Agents::MoveAside)?;
    repair(&root, places)?;
    allowed()?;
    let payload = Payload::open()?;
    task.check()?;
    let size = payload.size();

    let earlier = Receipt::read(&root);
    let old = earlier.as_ref().map_or(Ok(vec![]), Receipt::untouched)?;
    // A file the user put there, or changed, under a name that setup needs.
    if let Some(name) = payload
        .names()
        .find(|name| root.join(name).exists() && !old.iter().any(|old| old == name))
    {
        return Err(tf(
            "{0} isn’t the file setup installed. Move it elsewhere, then try again.",
            &[&root.join(name).display()],
        )
        .into());
    }

    let before = Before::read(places, &root)?;
    let earlier = earlier.as_ref();
    let swap = Swap::begin(&root)?;
    let result = (|| {
        let files = payload.unpack(&swap, task)?;
        let receipt = Receipt {
            app: APP_ID.into(),
            version: VERSION.into(),
            added_path: choices.path
                && (earlier.is_some_and(|earlier| earlier.added_path) || !before.on_path),
            opened_with: registry::opened_with()
                .or_else(|| earlier.and_then(|earlier| earlier.opened_with.clone())),
            root: root.clone(),
            files,
            choices,
        };
        let path = swap.staged(RECEIPT);
        let bytes = serde_json::to_vec_pretty(&receipt).map_err(|error| error.to_string())?;
        std::fs::write(&path, bytes).map_err(|error| explain(&error, &path))?;

        running::check(&root, places, Agents::MoveAside)?;
        // Windows lets a running program's file be moved, only not written or deleted.
        let others: Vec<_> = old
            .iter()
            .filter(|name| *name != ADAPTER)
            .cloned()
            .collect();
        check_free(&root, &others)?;
        task.check()?;
        let mut new: Vec<_> = receipt.files.iter().map(|file| file.name.clone()).collect();
        new.push(RECEIPT.into());
        swap.exchange(&old, &new)?;
        Ok(receipt)
    })();
    let receipt = match result {
        Ok(receipt) => receipt,
        Err(stop) => return Err(undo(swap, None, stop)),
    };
    let registered = registry::apply(&receipt, earlier, places, size);
    if let Err(stop) = registered.map_err(Stop::from).and_then(|()| task.check()) {
        return Err(undo(swap, Some(&before), stop));
    }
    swap.keep()
        .map_err(|(swap, message)| undo(swap, Some(&before), message.into()))?;
    Ok(root)
}

/// Finishes undoing an earlier run that was cut off, and clears what it left behind.
pub fn repair(root: &Path, places: &Places) -> Result<(), String> {
    // A first install has nothing to go back to, so its entries in Windows go too.
    if swap::is_unfinished_first(root)
        && let Some(receipt) = Receipt::read(root)
    {
        registry::remove(&receipt, places)?;
        registry::unlist(&receipt)?;
    }
    swap::recover(root)
}

/// Fails when anything has one of these files open.
pub fn check_free(root: &Path, names: &[String]) -> Result<(), Stop> {
    for name in names {
        let path = root.join(name);
        if !running::is_free(&path).map_err(|error| explain(&error, &path))? {
            let message = tf(
                "Another program is using {0}. Close it, then try again.",
                &[&path.display()],
            );
            return Err(message.into());
        }
    }
    Ok(())
}

/// Puts the files back, and Windows' settings when they were changed too.
pub fn undo(swap: Swap, before: Option<&Before>, stop: Stop) -> Stop {
    let settings = before.map_or(Ok(()), Before::restore);
    match swap.undo().and(settings) {
        Ok(()) => stop,
        Err(problem) => {
            let message = t("Setup couldn’t put everything back. Start setup again to finish.");
            Stop::Failed(format!("{message}\n{problem}"))
        }
    }
}
