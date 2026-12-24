//! Reads the command line and decides what setup is for this time.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use uuid::Uuid;

use crate::{
    install, payload,
    product::{EDITOR, Places, UNINSTALLER, same},
    receipt::{Choices, Receipt, registered_folder},
    remove,
    running::{self, Agents},
    swap,
    task::{Stop, Task},
    ui::{self, Purpose},
    words::{self, t, tf},
};

const USAGE: &str = "Usage: ink-setup [--quiet] [--dir FOLDER]
       ink-setup --uninstall [--quiet]
       ink-setup --pack FOLDER FILE

  --quiet      Install or remove without a window. Removing keeps drafts and settings
  --dir        Install in this folder
  --uninstall  Remove Ink
  --pack       Write a complete setup to FILE, with every file in FOLDER";

/// The folder this uninstaller's copy is in, so that a later run can clear it away.
const COPY: &str = "ink-uninstall-";

#[derive(Default)]
struct Options {
    quiet: bool,
    uninstall: bool,
    /// Started by Ink as it closed: install at once, then open Ink again.
    update: bool,
    dir: Option<PathBuf>,
    /// Set by Ink and by the uninstaller: the folder Ink is in, and the process to wait for.
    from: Option<PathBuf>,
    after: Option<u32>,
    pack: Option<(PathBuf, PathBuf)>,
    /// Flags for Rune's own tooling, such as `--snap`.
    rune: Vec<String>,
}

fn options() -> Option<Options> {
    let mut out = Options::default();
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--quiet" => out.quiet = true,
            "--uninstall" => out.uninstall = true,
            "--update" => out.update = true,
            "--dir" => out.dir = Some(args.next()?.into()),
            "--from" => out.from = Some(args.next()?.into()),
            "--after" => out.after = Some(args.next()?.to_str()?.parse().ok()?),
            "--pack" => out.pack = Some((args.next()?.into(), args.next()?.into())),
            "--" => {
                out.rune = args
                    .by_ref()
                    .filter_map(|arg| arg.into_string().ok())
                    .collect()
            }
            _ => return None,
        }
    }
    Some(out)
}

pub fn main() -> ExitCode {
    let Some(options) = options() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if let Some((folder, out)) = &options.pack {
        return finish(payload::pack(folder, out));
    }
    let places = match places() {
        Ok(places) => places,
        Err(message) => return finish(Err(message)),
    };
    words::choose();
    if let Some(id) = options.after {
        running::wait_for(id);
    }
    // Rune's tooling only looks at screens.
    if options.rune.is_empty() {
        if !is_only() {
            show_other();
            // Ink closed for this update, so give it back unless its files are moving right now.
            if options.update
                && let Some(root) = options.from.filter(|root| !swap::is_unfinished(root))
            {
                Command::new(root.join(EDITOR)).spawn().ok();
            }
            return finish(Err(t("Setup is already running.").into()));
        }
        // The record of an installation can be among the files that were moving.
        for root in [
            &options.from,
            &options.dir,
            &registered_folder(),
            &Some(places.root.clone()),
        ]
        .into_iter()
        .flatten()
        {
            if swap::is_unfinished(root) && running::check(root, &places, Agents::MoveAside).is_ok()
            {
                install::repair(root, &places).ok();
            }
        }
        clear_copies();
    }
    if options.uninstall {
        let me = env::current_exe().unwrap_or_default();
        let beside = me.parent().and_then(Receipt::read);
        if let Some(receipt) = beside {
            return finish(step_aside(&me, &receipt.root, options.quiet));
        }
    }
    let installed = match &options.from {
        Some(root) => Receipt::read(root),
        None => Receipt::registered(),
    };
    if options.quiet {
        return finish(quietly(&options, &places, installed));
    }
    let purpose = match (options.uninstall, options.update && installed.is_some()) {
        (true, _) => Purpose::Remove,
        (_, true) => Purpose::Update,
        _ => Purpose::Install,
    };
    ui::run(places, installed, purpose, options.dir, options.rune);
    ExitCode::SUCCESS
}

/// A development build works in `INK_SETUP_SANDBOX` only, with a registry of its own there.
#[cfg(debug_assertions)]
fn places() -> Result<Places, String> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_ALL_ACCESS, RegLoadAppKeyW, RegOverridePredefKey,
    };

    let sandbox = env::var_os("INK_SETUP_SANDBOX")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .ok_or("Set INK_SETUP_SANDBOX to a folder. Development builds of setup leave your own account alone.")?;
    let places = Places::within(&sandbox);
    for folder in [&places.start_menu, &places.desktop] {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let hive: Vec<u16> = sandbox
        .join("registry.dat")
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut key = null_mut();
    // SAFETY: `hive` ends with a zero. The key stays open for as long as the process runs.
    let status = unsafe {
        match RegLoadAppKeyW(hive.as_ptr(), &mut key, KEY_ALL_ACCESS, 0, 0) {
            0 => RegOverridePredefKey(HKEY_CURRENT_USER, key),
            status => status,
        }
    };
    if status != 0 {
        return Err(format!(
            "The sandbox has no registry: {}",
            std::io::Error::from_raw_os_error(status as i32)
        ));
    }
    Ok(places)
}

#[cfg(not(debug_assertions))]
fn places() -> Result<Places, String> {
    Places::system()
}

/// Windows can't delete a running program, so removal runs from a copy outside the folder.
fn step_aside(me: &Path, root: &Path, quiet: bool) -> Result<(), String> {
    let folder = env::temp_dir().join(format!("{COPY}{}", Uuid::new_v4()));
    let copy = folder.join(UNINSTALLER);
    fs::create_dir(&folder)
        .and_then(|()| fs::copy(me, &copy))
        .map_err(|error| swap::explain(&error, &copy))?;
    let mut command = Command::new(&copy);
    command
        .arg("--uninstall")
        .arg("--from")
        .arg(root)
        .arg("--after")
        .arg(std::process::id().to_string());
    if quiet {
        command.arg("--quiet");
    }
    command
        .current_dir(&folder)
        .spawn()
        .map(drop)
        .map_err(|error| swap::explain(&error, &copy))
}

/// Removes the copies earlier removals ran from. One that is running stays.
fn clear_copies() {
    for entry in fs::read_dir(env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name();
        let id = name.to_str().and_then(|name| name.strip_prefix(COPY));
        if id.is_some_and(|id| Uuid::parse_str(id).is_ok()) {
            fs::remove_file(entry.path().join(UNINSTALLER)).ok();
            fs::remove_dir(entry.path()).ok();
        }
    }
}

/// Brings the setup that is already open to the front.
fn show_other() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
    let title: Vec<u16> = ui::TITLE.encode_utf16().chain([0]).collect();
    // SAFETY: `title` ends with a zero, and Windows checks the window.
    unsafe {
        SetForegroundWindow(FindWindowW(std::ptr::null(), title.as_ptr()));
    }
}

/// Whether no other setup is running for this user. Holds the claim until the process ends.
fn is_only() -> bool {
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
    };
    let name: Vec<u16> = "Local\\dev.ink.setup\0".encode_utf16().collect();
    // SAFETY: `name` ends with a zero. The handle is left open on purpose.
    unsafe {
        let claim = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        claim.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn quietly(options: &Options, places: &Places, installed: Option<Receipt>) -> Result<(), String> {
    let result = if options.uninstall {
        let root = installed
            .map(|receipt| receipt.root)
            .ok_or_else(|| t("Ink isn’t installed for this account."))?;
        remove::remove(&root, true, places)
    } else {
        let choices = installed
            .as_ref()
            .map_or_else(Choices::default, |receipt| receipt.choices);
        let root = installed.map(|receipt| receipt.root);
        if let (Some(root), Some(dir)) = (&root, &options.dir)
            && !same(root, dir)
        {
            return Err(tf(
                "Ink is already installed in {0}. Remove it first to move it.",
                &[&root.display()],
            ));
        }
        let folder = root
            .or_else(|| options.dir.clone())
            .unwrap_or_else(|| places.root.clone());
        install::install(&folder, choices, places, &Task::default()).map(drop)
    };
    result.map_err(|stop| match stop {
        Stop::Cancelled => t("Setup was cancelled.").into(),
        Stop::Busy(busy) => {
            let names: Vec<_> = busy
                .programs
                .iter()
                .map(|program| program.name.as_str())
                .collect();
            format!("{}. {}", t("Ink is still open"), names.join(", "))
        }
        Stop::Folder(why) => why.into(),
        Stop::Leftover(message) | Stop::Failed(message) => message,
    })
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
