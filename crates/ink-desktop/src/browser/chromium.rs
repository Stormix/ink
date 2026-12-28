//! The browser that shows websites. Chrome or Edge if installed, otherwise a small Chromium that Ink
//! downloads once, after asking.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use rune_update::{model::Checksum, transport::copy_verified};

use crate::{appearance::fetch, state::Ink};

const VERSION: &str = "159.0.8154.112";
const TIME: Duration = Duration::from_secs(2 * 60 * 60);

/// Google's own build for one kind of computer.
struct Build {
    platform: &'static str,
    size: u64,
    sha256: &'static str,
    program: &'static str,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const BUILD: Build = Build {
    platform: "mac-arm64",
    size: 105_866_992,
    sha256: "8f64b835cbc04ab0a6f6cf014fcf5b1acd97bc386045e96d5e3d8fddc9714a54",
    program: "chrome-headless-shell",
};
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
const BUILD: Build = Build {
    platform: "mac-x64",
    size: 112_225_692,
    sha256: "07deeee4d25bd2e561f7c5c215dd777e0d691f2088956f73d473323a8d3075a8",
    program: "chrome-headless-shell",
};
#[cfg(windows)]
const BUILD: Build = Build {
    platform: "win64",
    size: 130_120_919,
    sha256: "7ad3b156ffc0c19e6cb6ecb2767c00b4d97496425d1792688e1a98bed58e8ccd",
    program: "chrome-headless-shell.exe",
};

#[derive(Default)]
pub struct Transfer {
    pub done: AtomicU64,
    cancelled: AtomicBool,
}

#[derive(Default)]
pub struct State {
    pub transfer: Option<Arc<Transfer>>,
    pub error: Option<String>,
}

pub fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

pub fn size() -> u64 {
    BUILD.size
}

fn folder() -> Result<PathBuf, String> {
    // Development sessions start with an empty data folder each.
    #[cfg(debug_assertions)]
    if let Some(shared) = std::env::var_os("INK_BROWSER") {
        return Ok(shared.into());
    }
    ink_owner::Library::default_root()
        .map(|root| root.join("browser"))
        .map_err(|error| format!("{error:#}"))
}

fn own(folder: &Path) -> PathBuf {
    let name = format!("chrome-headless-shell-{}", BUILD.platform);
    folder.join(VERSION).join(name).join(BUILD.program)
}

/// The browser to run, if there is one.
pub fn program() -> Option<PathBuf> {
    let own = folder().map(|folder| own(&folder)).ok();
    own.filter(|path| path.is_file())
        .or_else(ink_agent::web::canvas::installed)
}

/// Downloads the browser and then opens the pages that wait for it.
pub fn install(s: &mut Ink) {
    let state = &mut s.ext.chromium;
    if state.transfer.is_some() {
        return;
    }
    let transfer = Arc::new(Transfer::default());
    state.transfer = Some(transfer.clone());
    state.error = None;
    let link = s.link.clone();
    let ours = transfer.clone();
    s.link.run(
        move || get(&transfer, &|| link.wake()),
        move |s, result, _| {
            let state = &mut s.ext.chromium;
            if !state
                .transfer
                .as_ref()
                .is_some_and(|other| Arc::ptr_eq(other, &ours))
            {
                return;
            }
            state.transfer = None;
            match result {
                Ok(()) => super::panel::start_waiting(s),
                Err(error) => state.error = Some(error),
            }
        },
    );
}

pub fn cancel(s: &mut Ink) {
    if let Some(transfer) = s.ext.chromium.transfer.take() {
        transfer.cancelled.store(true, Relaxed);
    }
}

fn get(transfer: &Transfer, wake: &dyn Fn()) -> Result<(), String> {
    let explain = |error: io::Error| match error.kind() {
        io::ErrorKind::StorageFull => "There isn’t enough space on this disk".to_owned(),
        _ => error.to_string(),
    };
    let folder = folder()?;
    sweep(&folder);
    // Each attempt works in a folder of its own, so two windows can't mix their files.
    let staging = folder.join(format!("new-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&staging).map_err(explain)?;
    let result = (|| {
        let archive = staging.join("browser.zip");
        let mut file = File::create(&archive).map_err(explain)?;
        let url = format!(
            "https://storage.googleapis.com/chrome-for-testing-public/{VERSION}/{0}/chrome-headless-shell-{0}.zip",
            BUILD.platform
        );
        let mut done = 0;
        let mut shown = 0;
        fetch::file(&url, 0, TIME, &mut |bytes: &[u8]| {
            if transfer.cancelled.load(Relaxed) {
                return Err(String::new());
            }
            file.write_all(bytes).map_err(explain)?;
            done += bytes.len() as u64;
            if done > BUILD.size {
                return Err("The download is damaged. Try again.".into());
            }
            transfer.done.store(done, Relaxed);
            if megabytes(done) != shown {
                shown = megabytes(done);
                wake();
            }
            Ok(())
        })?;
        file.sync_all().map_err(explain)?;
        drop(file);
        let sum = Checksum::from_hex_sha256(BUILD.sha256).map_err(|error| error.to_string())?;
        let file = File::open(&archive).map_err(explain)?;
        copy_verified(file, &mut io::sink(), BUILD.size, sum, |_, _| {})
            .map_err(|_| "The download is damaged. Try again.")?;
        let unpacked = staging.join("files");
        fs::create_dir(&unpacked).map_err(explain)?;
        unpack(&archive, &unpacked).map_err(explain)?;
        let place = folder.join(VERSION);
        if own(&folder).is_file() {
            return Ok(());
        }
        fs::rename(&unpacked, &place).map_err(explain)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

/// Removes what a download left behind when Ink was closed in the middle of it.
fn sweep(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with("new-");
        let archive = entry.path().join("browser.zip");
        let changed = archive.metadata().and_then(|file| file.modified());
        let age = changed.ok().and_then(|time| time.elapsed().ok());
        // A download in another window writes all the time.
        if ours && age.is_some_and(|age| age > Duration::from_secs(60 * 60)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Uses what comes with the system, which keeps the files' permissions.
fn unpack(archive: &Path, folder: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/ditto");
        command.arg("-xk").arg(archive).arg(folder);
        command
    };
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut command = Command::new(Path::new(&root).join(r"System32\tar.exe"));
        command.arg("-xf").arg(archive).arg("-C").arg(folder);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("The browser couldn’t be unpacked"))
}
