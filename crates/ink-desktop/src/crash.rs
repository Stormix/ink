//! Keeps a report of a panic on this computer, and says so the next time Ink starts.

use std::{
    backtrace::Backtrace,
    fs, panic,
    path::{Path, PathBuf},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use ink_owner::Library;
use rune::Tx;

use crate::{
    brand,
    settings::{change, prefs, t},
    state::{Ink, Offer},
};

/// Older reports make room for new ones.
const KEPT: usize = 10;

fn folder() -> Option<PathBuf> {
    Some(Library::default_root().ok()?.join("crashes"))
}

/// Every report, oldest first. Their names carry the second they were written.
fn reports(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut reports: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with("crash-") && name.ends_with(".txt"))
        })
        .collect();
    reports.sort();
    reports
}

fn write(report: &str) {
    let Some(folder) = folder() else { return };
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let seconds = now.map_or(0, |since| since.as_secs());
    fs::write(folder.join(format!("crash-{seconds}.txt")), report).ok();
    let reports = reports(&folder);
    for old in &reports[..reports.len().saturating_sub(KEPT)] {
        fs::remove_file(old).ok();
    }
}

/// Writes a report when Ink panics. Call before anything can.
pub fn install() {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let thread = thread::current();
        write(&format!(
            "Ink {}\n{} {}\nThread: {}\n\n{info}\n\n{}",
            brand::version(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            thread.name().unwrap_or("unnamed"),
            Backtrace::force_capture(),
        ));
        before(info);
    }));
}

fn latest() -> Option<PathBuf> {
    reports(&folder()?).pop()
}

/// Says once that the last run ended in a crash. True when it did.
pub fn greet(s: &mut Ink) -> bool {
    let name = latest().and_then(|file| Some(file.file_name()?.to_str()?.to_owned()));
    let Some(name) = name.filter(|name| *name != prefs().seen_crash) else {
        return false;
    };
    change(|p| p.seen_crash = name);
    s.fail(
        t("Ink stopped unexpectedly last time"),
        t("A report was saved on this computer."),
    );
    s.offer(Offer::CrashReport);
    true
}

/// Shows the newest report in its folder.
pub fn reveal(s: &mut Ink, tx: &mut Tx) {
    let shown = latest().is_some_and(|file| tx.reveal_path(&file).is_ok());
    if !shown {
        s.fail(t("The report couldn’t be shown"), "");
    }
}
