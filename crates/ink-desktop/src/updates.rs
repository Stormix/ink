//! Finds new versions on GitHub Releases, and hands them to the installer.
//!
//! The latest release lists the newest installer in a file signed with Ink's own key, so one that
//! someone else puts there is refused. See `docs/releasing.md`.

use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
use macos::{Fetched, is_installed};
#[cfg(windows)]
use std::fs;

use crate::widgets::Button;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog, Progress};
use rune_update::{model::Checksum, transport::copy_verified, trust::verify_signature_strict};
use serde::Deserialize;

use crate::{
    appearance::fetch,
    settings::{self, Panel, prefs, t, tf},
    state::Ink,
    tabs,
    theme::kit,
};

/// Where releases are, and the public half of the key that signs them.
struct Source {
    /// Such as `https://github.com/OWNER/REPOSITORY/releases`.
    page: String,
    /// An Ed25519 key in hexadecimal.
    key: String,
}

/// An empty address switches updates off, such as in a fork.
const PAGE: &str = "https://github.com/stormixlabs/ink/releases";
const KEY: &str = "0bc412181e00fab674ea6e2b708a38f708bda7424a4f25a4d25f96f9326a3c87";

const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const INSTALLER: &str = "Ink-Setup-Windows-x64.exe";
#[cfg(target_os = "macos")]
const INSTALLER: &str = "Ink-macOS-arm64.zip";
/// Windows has its own list, because its installer can be out before the Mac app.
#[cfg(windows)]
const LIST: &str = "latest-windows.json";
#[cfg(target_os = "macos")]
const LIST: &str = "latest.json";
/// Setup puts this beside the programs it installs.
#[cfg(windows)]
const RECEIPT: &str = "ink-install.json";
#[cfg(windows)]
const FOLDER: &str = "ink-update-";

/// Starting comes first.
const DELAY: f64 = 10.;
const DAY: f64 = 24. * 60. * 60.;
const LIST_LIMIT: usize = 64 * 1024;
const LIST_TIME: Duration = Duration::from_secs(30);
const INSTALLER_TIME: Duration = Duration::from_secs(60 * 60);

fn source() -> Option<Source> {
    #[cfg(debug_assertions)]
    if let (Ok(page), Ok(key)) = (
        std::env::var("INK_UPDATE_PAGE"),
        std::env::var("INK_UPDATE_KEY"),
    ) {
        return Some(Source { page, key });
    }
    (!PAGE.is_empty()).then(|| Source {
        page: PAGE.into(),
        key: KEY.into(),
    })
}

/// Whether this build can look for updates, or why not.
pub fn ready() -> Result<(), &'static str> {
    match source() {
        Some(_) => Ok(()),
        None => Err("Updates aren’t available yet"),
    }
}

// Releases

/// The file named `LIST`. The signature covers the exact text of `signed`.
#[derive(Deserialize)]
struct Listing {
    signed: String,
    signature: String,
}

#[derive(Deserialize)]
struct Signed {
    version: String,
    #[cfg(windows)]
    #[serde(flatten)]
    windows: Asset,
    #[cfg(target_os = "macos")]
    macos_arm64: Option<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    size: u64,
    sha256: String,
}

#[derive(Clone)]
struct Release {
    version: String,
    installed: bool,
    size: u64,
    sha256: Checksum,
}

fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| {
        let plain = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        plain.then(|| part.parse().ok())?
    });
    let number = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(number)
}

const UNTRUSTED: &str = "The update isn’t signed by Ink, so it was refused.";

/// Blocking. `None` when this is the newest version.
fn look(source: &Source) -> Result<Option<Release>, String> {
    let mut bytes = vec![];
    let page = format!("{}/latest/download/{LIST}", source.page);
    fetch::file(&page, 0, LIST_TIME, |part| {
        bytes.extend_from_slice(part);
        if bytes.len() > LIST_LIMIT {
            return Err(UNTRUSTED.into());
        }
        Ok(())
    })?;
    let listing: Listing = serde_json::from_slice(&bytes).map_err(|_| UNTRUSTED)?;
    let key = Checksum::from_hex_sha256(&source.key).map_err(|_| UNTRUSTED)?;
    let key: [u8; 32] = key.as_bytes().try_into().map_err(|_| UNTRUSTED)?;
    verify_signature_strict(&[key], listing.signed.as_bytes(), &listing.signature)
        .map_err(|_| UNTRUSTED)?;
    let signed: Signed = serde_json::from_str(&listing.signed).map_err(|_| UNTRUSTED)?;
    let found = number(&signed.version).ok_or(UNTRUSTED)?;
    // An older release that is signed too must not undo a newer one.
    if Some(found) <= number(VERSION) {
        return Ok(None);
    }
    #[cfg(windows)]
    let asset = signed.windows;
    #[cfg(target_os = "macos")]
    let asset = signed.macos_arm64.ok_or(UNTRUSTED)?;
    Ok(Some(Release {
        version: signed.version,
        installed: is_installed(),
        size: asset.size,
        sha256: Checksum::from_hex_sha256(&asset.sha256).map_err(|_| UNTRUSTED)?,
    }))
}

#[derive(Default)]
struct Transfer {
    done: AtomicU64,
    cancelled: AtomicBool,
}

impl Transfer {
    fn percent(&self, release: &Release) -> u64 {
        self.done.load(Relaxed) * 100 / release.size.max(1)
    }
}

/// An installer that was checked, and can't be changed while this is open.
#[cfg(windows)]
struct Fetched {
    path: PathBuf,
    _hold: File,
}

/// Blocking. Leaves nothing behind unless it succeeds.
fn load(source: &Source, release: &Release, transfer: &Transfer) -> Result<Fetched, String> {
    #[cfg(target_os = "macos")]
    {
        let stage = macos::Stage::new()?;
        let (zip, _hold) = load_into(&stage.0, source, release, transfer)?;
        stage.prepare(&zip, release)
    }
    #[cfg(windows)]
    {
        let folder = std::env::temp_dir().join(format!("{FOLDER}{}", uuid::Uuid::new_v4()));
        fs::create_dir(&folder).map_err(|error| error.to_string())?;
        let result = load_into(&folder, source, release, transfer)
            .map(|(path, hold)| Fetched { path, _hold: hold });
        if result.is_err() {
            fs::remove_dir_all(&folder).ok();
        }
        result
    }
}

fn load_into(
    folder: &Path,
    source: &Source,
    release: &Release,
    transfer: &Transfer,
) -> Result<(PathBuf, File), String> {
    let failed = |error: std::io::Error| error.to_string();
    let damaged = || t("The download is damaged. Try again.").to_owned();
    let path = folder.join(INSTALLER);
    let url = format!("{}/download/v{}/{INSTALLER}", source.page, release.version);
    // Another Ink window clears old downloads as it starts, and this one must stay.
    let mut file = share(File::options().write(true).create_new(true))
        .open(&path)
        .map_err(failed)?;
    let mut done = 0;
    fetch::file(&url, 0, INSTALLER_TIME, |part| {
        if transfer.cancelled.load(Relaxed) {
            return Err(String::new());
        }
        done += part.len() as u64;
        if done > release.size {
            return Err(damaged());
        }
        file.write_all(part).map_err(failed)?;
        transfer.done.store(done, Relaxed);
        Ok(())
    })?;
    file.sync_all().map_err(failed)?;
    drop(file);

    // On Windows this handle keeps other programs from changing the installer.
    let hold = share(File::options().read(true))
        .open(&path)
        .map_err(failed)?;
    copy_verified(
        &hold,
        &mut std::io::sink(),
        release.size,
        release.sha256,
        |_, _| {},
    )
    .map_err(|_| damaged())?;
    Ok((path, hold))
}

/// Lets other programs only read the file while it is open.
fn share(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ: u32 = 1;
        options.share_mode(SHARE_READ);
    }
    options
}

/// Removes installers from earlier updates. One that is running stays.
#[cfg(windows)]
fn clear() {
    for entry in fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name();
        let id = name.to_str().and_then(|name| name.strip_prefix(FOLDER));
        if id.is_some_and(|id| uuid::Uuid::parse_str(id).is_ok()) {
            fs::remove_file(entry.path().join(INSTALLER)).ok();
            fs::remove_dir(entry.path()).ok();
        }
    }
}

/// Whether setup installed this copy, and so can replace it.
#[cfg(windows)]
fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|path| path.with_file_name(RECEIPT).exists())
}

// State

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Looking,
    Current,
    Found(Release),
    Loading(Release, Arc<Transfer>),
    /// The installer starts once Ink has closed.
    Ready(Release, Fetched),
    /// Looking or downloading went wrong. `found` when there is something to install.
    Failed {
        found: bool,
        error: String,
    },
}

/// Where every release is listed, in a build that has updates.
pub fn page() -> Option<String> {
    source().map(|source| source.page)
}

pub fn checking(s: &Ink) -> bool {
    matches!(s.ext.updates.phase, Phase::Looking)
}

/// What the last look for updates found, in a sentence. Empty before the first look.
pub fn status(s: &Ink) -> String {
    match &s.ext.updates.phase {
        Phase::Idle => String::new(),
        Phase::Looking => t("Looking for updates…").into(),
        Phase::Current => t("Ink is up to date").into(),
        Phase::Found(release) => tf("Ink {0} is available", &[&release.version]),
        Phase::Loading(release, _) => tf("Downloading Ink {0}", &[&release.version]),
        Phase::Ready(release, _) => tf("Ink {0} installs when Ink closes", &[&release.version]),
        Phase::Failed { error, .. } => t(error).into(),
    }
}

#[derive(Default)]
pub struct State {
    phase: Phase,
    /// Looks by itself, at `due`.
    auto: bool,
    due: Option<f64>,
    /// The percentage on screen.
    shown: u64,
}

/// Looks for updates from time to time in this window.
pub fn start(s: &mut Ink) {
    let trial = std::env::var_os("INK_DATA_DIR").is_some();
    // A development build has no version of its own to compare.
    let tested = std::env::var_os("INK_UPDATE_PAGE").is_some();
    s.ext.updates.auto = ready().is_ok() && !trial && (!cfg!(debug_assertions) || tested);
    #[cfg(windows)]
    if s.ext.updates.auto {
        std::thread::spawn(clear);
    }
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let state = &mut s.ext.updates;
    if state.auto {
        let due = *state.due.get_or_insert(now + DELAY);
        if now >= due {
            state.due = Some(now + DAY);
            if prefs().check_updates {
                check(s);
            }
        } else {
            tx.wake_at(due);
        }
    }
    let state = &mut s.ext.updates;
    let Phase::Loading(release, transfer) = &state.phase else {
        return false;
    };
    let percent = transfer.percent(release);
    std::mem::replace(&mut state.shown, percent) != percent
}

/// Opens the update window, and looks unless something was found already.
pub fn show(s: &mut Ink, tx: &mut Tx) {
    settings::open(s, Panel::Update, tx);
    if matches!(
        s.ext.updates.phase,
        Phase::Idle | Phase::Current | Phase::Failed { .. }
    ) {
        s.ext.updates.phase = Phase::Looking;
        check(s);
    }
}

fn check(s: &mut Ink) {
    let Some(source) = source() else { return };
    s.link.run(
        move || look(&source),
        move |s, found, _| {
            let phase = &mut s.ext.updates.phase;
            if matches!(phase, Phase::Loading(..) | Phase::Ready(..)) {
                return;
            }
            *phase = match found {
                Ok(Some(release)) => Phase::Found(release),
                Ok(None) => Phase::Current,
                // Being offline isn't worth a message that nobody asked for.
                Err(_) if !matches!(phase, Phase::Looking) => return,
                Err(error) => Phase::Failed {
                    found: false,
                    error,
                },
            };
        },
    );
}

fn download(s: &mut Ink) {
    let Some(source) = source() else { return };
    let state = &mut s.ext.updates;
    let Phase::Found(release) = &state.phase else {
        return;
    };
    let release = release.clone();
    let transfer = Arc::new(Transfer::default());
    state.phase = Phase::Loading(release.clone(), transfer.clone());
    state.shown = 0;
    let seen = transfer.clone();
    s.link.run(
        move || {
            let result = load(&source, &release, &transfer);
            (release, result)
        },
        move |s, (release, result), tx| {
            if seen.cancelled.load(Relaxed) {
                return;
            }
            match result {
                Ok(fetched) => {
                    s.ext.updates.phase = Phase::Ready(release, fetched);
                    // Closing under someone who went on working would be a surprise.
                    if settings::showing(s) == Some(Panel::Update) {
                        leave(s, tx);
                    }
                }
                Err(error) => s.ext.updates.phase = Phase::Failed { found: true, error },
            }
        },
    );
}

/// Closes Ink the usual way, which asks about unsaved designs.
fn leave(s: &mut Ink, tx: &mut Tx) {
    settings::dismiss(s);
    if tabs::is_empty(s) {
        tx.close_window();
    } else {
        tabs::quit(s);
    }
}

fn cancel(s: &mut Ink) {
    if let Phase::Loading(release, transfer) = &s.ext.updates.phase {
        transfer.cancelled.store(true, Relaxed);
        s.ext.updates.phase = Phase::Found(release.clone());
    }
}

/// An installer that starts when Ink closes.
pub struct Waiting(Release, Fetched);

/// Takes back an installer that waits for Ink to close, because Ink stays open for now.
pub fn hold_back(s: &mut Ink) -> Option<Waiting> {
    let phase = &mut s.ext.updates.phase;
    match std::mem::take(phase) {
        Phase::Ready(release, fetched) => {
            *phase = Phase::Found(release.clone());
            Some(Waiting(release, fetched))
        }
        other => {
            *phase = other;
            None
        }
    }
}

/// Lets it wait again.
pub fn resume(s: &mut Ink, waiting: Option<Waiting>) {
    if let Some(Waiting(release, fetched)) = waiting {
        s.ext.updates.phase = Phase::Ready(release, fetched);
    }
}

/// Starts the installer if one is waiting. Call as the window closes.
pub fn hand_over(s: &mut Ink) {
    let Phase::Ready(_, fetched) = std::mem::take(&mut s.ext.updates.phase) else {
        return;
    };
    let Ok(ink) = std::env::current_exe() else {
        return;
    };
    // On Mac, choosing Quit can also finish a download the user already approved.
    if rune::session_ending() || (cfg!(windows) && rune::quitting()) {
        return;
    }
    #[cfg(target_os = "macos")]
    let started = fetched.install();
    #[cfg(windows)]
    let started = Command::new(&fetched.path)
        .args(["--update", "--after", &std::process::id().to_string()])
        .arg("--from")
        .arg(ink.parent().unwrap_or(&ink))
        .spawn();
    if let Err(error) = started {
        eprintln!("ink: the update couldn’t start: {error}");
        Command::new(ink).spawn().ok();
    }
}

// Views

pub fn badge_label(s: &Ink) -> Option<&'static str> {
    Some(match &s.ext.updates.phase {
        Phase::Found(_) | Phase::Ready(..) | Phase::Failed { found: true, .. } => "Update",
        Phase::Loading(..) => "Updating…",
        _ => return None,
    })
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let words = |words: String| text(words).font(k.ty.ui).color(k.c.text_muted).wrap();
    let button = |key: &'static str, label: &str, main: bool, press: fn(&mut Ink, &mut Tx)| {
        let look = if main {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Neutral
        };
        Button::new(t(label))
            .variant(look)
            .on_press(press)
            .build(k)
            .key(key)
    };
    let close = |label| button("update/close", label, false, |s, _| settings::close(s));
    let current = tf("You have version {0}.", &[VERSION]);

    let (title, body, buttons) = match &s.ext.updates.phase {
        Phase::Idle | Phase::Looking => (
            t("Looking for updates…").to_owned(),
            vec![words(current)],
            vec![close("Close")],
        ),
        Phase::Current => (
            t("Ink is up to date").to_owned(),
            vec![words(current)],
            vec![close("Close")],
        ),
        Phase::Found(release) => {
            let (about, buttons) = if release.installed {
                (
                    "Ink closes to install it and then opens again. It asks about unsaved designs first.",
                    vec![
                        button("update/notes", "What’s new", false, notes),
                        close("Later"),
                        button("update/go", "Update", true, |s, _| download(s)),
                    ],
                )
            } else {
                (
                    #[cfg(windows)]
                    "This copy wasn’t installed by Ink’s setup, so download the new version yourself.",
                    #[cfg(target_os = "macos")]
                    "Download the new version and drag Ink into Applications to update it.",
                    vec![
                        close("Later"),
                        button("update/go", "Open download page", true, notes),
                    ],
                )
            };
            (
                tf("Ink {0} is available", &[&release.version]),
                vec![words(current), words(t(about).to_owned())],
                buttons,
            )
        }
        Phase::Loading(release, transfer) => {
            let done = transfer.percent(release);
            let percent = format!("{done}%");
            let bar = Progress::new(Some(done as f32 / 100.))
                .value_text(percent.clone())
                .build(k)
                .key("update/progress")
                .label(t("Downloading the update"));
            (
                tf("Downloading Ink {0}", &[&release.version]),
                vec![bar, words(percent)],
                vec![button("update/cancel", "Cancel", false, |s, _| cancel(s))],
            )
        }
        Phase::Ready(release, _) => (
            tf("Ink {0} is ready", &[&release.version]),
            vec![words(t("It installs when Ink closes.").to_owned())],
            vec![
                button("update/stay", "Cancel", false, |s, _| {
                    hold_back(s);
                }),
                button("update/go", "Update", true, leave),
            ],
        ),
        Phase::Failed { found, error } => (
            t(if *found {
                "The update couldn’t be downloaded"
            } else {
                "Ink couldn’t look for updates"
            })
            .to_owned(),
            vec![words(t(error).to_owned())],
            vec![close("Close"), button("update/go", "Try again", true, show)],
        ),
    };
    Dialog::new("updates", title)
        .open(true)
        .width(crate::theme::space::DIALOG_SMALL)
        .fit()
        .child(col().w_full().px(16.).pb(16.).gap(8.).children(body))
        .footer(
            row()
                .w_full()
                .gap(8.)
                .child(el().grow(1.))
                .children(buttons),
        )
        .on_close(settings::close)
        .build(k, layer);
}

/// The release's page, with its notes and downloads.
fn notes(s: &mut Ink, tx: &mut Tx) {
    let (Some(source), Phase::Found(release)) = (source(), &s.ext.updates.phase) else {
        return;
    };
    let page = format!("{}/tag/v{}", source.page, release.version);
    if let Err(error) = tx.open_url(&page) {
        s.fail(t("The page couldn’t be opened"), error.to_string());
    }
}
