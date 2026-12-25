//! The verified replacement runs Rune's supervisor while the old editor exits.

use std::{
    env, fs,
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
};

use rune_update::{
    MacTeamPolicy,
    apply::MacosApplyArgs,
    macos::{SupervisorOptions, bundle, run_supervisor},
    tx::macos::running_bundle_pids,
};

use super::{Release, UNTRUSTED, VERSION, number, t};

const ID: &str = "dev.ink.editor";
const APP: &str = "Ink.app";
const EXE: &str = "Contents/MacOS/ink";
const PREFIX: &str = ".ink-update-";
const APPLY: &str = "--apply-ink-update";

fn applications(dir: &Path) -> bool {
    dir == Path::new("/Applications")
        || env::home_dir().is_some_and(|home| dir == home.join("Applications"))
}

fn installed() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?.canonicalize().ok()?;
    let app = bundle::bundle_root_from_exe(&exe)?;
    if !cfg!(target_arch = "aarch64") || !applications(app.parent()?) || !app.ends_with(APP) {
        return None;
    }
    let (id, version) = bundle::read_plist_identity(&app).ok()?;
    (id == ID && version == VERSION && bundle::check_replaceable(&app, "Ink").is_ok())
        .then_some(app)
}

pub(super) fn is_installed() -> bool {
    installed().is_some()
}

fn another_copy(app: &Path, editor: u32) -> bool {
    running_bundle_pids(app)
        .iter()
        .any(|&pid| pid as u32 != editor)
}

pub(super) struct Stage(pub(super) PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

impl Stage {
    pub(super) fn new() -> Result<Self, String> {
        let app = installed().ok_or_else(|| t("Move Ink to Applications and try again."))?;
        if another_copy(&app, process::id()) {
            return Err(t("Close other copies of Ink and try again.").into());
        }
        let dir = app.with_file_name(format!("{PREFIX}{}", uuid::Uuid::new_v4()));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }

    pub(super) fn prepare(self, zip: &Path, release: &Release) -> Result<Fetched, String> {
        bundle::unpack_zip(zip, &self.0)?;
        fs::remove_file(zip).map_err(|e| e.to_string())?;
        let app = bundle::find_app_bundle(&self.0)?;
        if app != self.0.join(APP)
            || !app.join(EXE).is_file()
            || bundle::read_plist_identity(&app)?.1 != release.version
        {
            return Err(UNTRUSTED.into());
        }
        // Ink's ad hoc signature has no Apple team. The signed ZIP digest authenticates it.
        bundle::verify_bundle(&app, ID, &MacTeamPolicy::Disabled, false)?;
        Ok(Fetched {
            stage: self,
            sha256: release.sha256.to_hex(),
        })
    }
}

pub(super) struct Fetched {
    stage: Stage,
    sha256: String,
}

impl Fetched {
    pub(super) fn install(self) -> std::io::Result<()> {
        Command::new(self.stage.0.join(APP).join(EXE))
            .arg(APPLY)
            .arg(process::id().to_string())
            .arg(self.sha256)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        // The helper now owns the staged bundle, including cleanup after the swap.
        std::mem::forget(self.stage);
        Ok(())
    }
}

// Derive both paths from the running helper. Never accept arbitrary swap or cleanup paths.
fn handoff(wait: u32, sha256: String) -> Option<MacosApplyArgs> {
    let staged = bundle::bundle_root_from_exe(&env::current_exe().ok()?.canonicalize().ok()?)?;
    let dir = staged.parent()?;
    let suffix = dir.file_name()?.to_str()?.strip_prefix(PREFIX)?;
    uuid::Uuid::parse_str(suffix).ok()?;
    if !staged.ends_with(APP) || !applications(dir.parent()?) {
        return None;
    }
    let dest = dir.with_file_name(APP);
    let (id, version) = bundle::read_plist_identity(&dest).ok()?;
    if id != ID
        || number(&version)? >= number(VERSION)?
        || dest.is_symlink()
        || another_copy(&dest, wait)
    {
        return None;
    }
    let updates = rune::dirs::AppDirs::new(ID)?.cache().join("updates");
    Some(MacosApplyArgs {
        wait,
        dest,
        staged,
        updates,
        sha256,
        exe_rel: EXE.into(),
        version: VERSION.into(),
        relaunch: true,
        ..Default::default()
    })
}

pub fn apply_if_asked() {
    let mut args = env::args().skip(1);
    if args.next().as_deref() != Some(APPLY) {
        return;
    }
    let pid = args.next().and_then(|arg| arg.parse().ok());
    let Some(update) = pid
        .zip(args.next())
        .and_then(|(pid, digest)| handoff(pid, digest))
    else {
        process::exit(2);
    };
    // Other Ink windows can have unsaved designs. Never terminate them to finish an update.
    let options = SupervisorOptions {
        excluded_sibling_binaries: vec!["ink".into()],
        ..Default::default()
    };
    let status = run_supervisor(&update, &options, None);
    if let Some(dir) = update.staged.parent() {
        fs::remove_dir(dir).ok();
    }
    process::exit(status);
}
