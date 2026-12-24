//! Finds what is using Ink's files. Setup never closes any of it.

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, ErrorKind, Read},
    mem,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
};

use windows_sys::Win32::{
    Foundation::{FILETIME, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
};

use crate::{
    product::{ADAPTER, EDITOR, HOST, Places, TOOLS, same},
    task::Stop,
    words::t,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    /// The program that started it, such as an agent's harness.
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Busy {
    pub programs: Vec<Program>,
    /// Open designs with changes that are not in their files yet.
    pub unsaved: Vec<String>,
}

impl Program {
    fn is_adapter(&self) -> bool {
        self.name.eq_ignore_ascii_case(ADAPTER)
    }
}

impl Busy {
    /// Only agents' connections are left, and closing Ink's windows won't end those.
    pub fn only_agents(&self) -> bool {
        !self.programs.is_empty() && self.programs.iter().all(Program::is_adapter)
    }
}

struct Entry {
    id: u32,
    parent: u32,
    name: String,
    path: Option<PathBuf>,
    started: Option<u64>,
}

fn wide(text: &[u16]) -> OsString {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    OsString::from_wide(&text[..end])
}

fn look(id: u32) -> (Option<PathBuf>, Option<u64>) {
    // SAFETY: every pointer is to a live local, and the handle is closed on return.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return (None, None);
        }
        let process = OwnedHandle::from_raw_handle(process);
        let mut name = vec![0u16; 32768];
        let mut length = name.len() as u32;
        let named = QueryFullProcessImageNameW(
            process.as_raw_handle(),
            PROCESS_NAME_WIN32,
            name.as_mut_ptr(),
            &mut length,
        ) != 0;
        let mut times: [FILETIME; 4] = mem::zeroed();
        let [created, exited, kernel, user] = &mut times;
        let timed = GetProcessTimes(process.as_raw_handle(), created, exited, kernel, user) != 0;
        let started = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
        (
            named.then(|| wide(&name[..length as usize]).into()),
            timed.then_some(started),
        )
    }
}

fn processes() -> Result<Vec<Entry>, String> {
    let failed = || {
        t("Windows didn’t say which programs are running, so setup can’t tell if Ink is open.")
            .to_owned()
    };
    let mut found = vec![];
    // SAFETY: `entry` is initialised with its size, and the snapshot is closed on return.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(failed());
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry: PROCESSENTRY32W = mem::zeroed();
        entry.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry) != 0;
        if !more {
            return Err(failed());
        }
        while more {
            let (path, started) = look(entry.th32ProcessID);
            found.push(Entry {
                id: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: wide(&entry.szExeFile).to_string_lossy().into_owned(),
                path,
                started,
            });
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry) != 0;
        }
    }
    Ok(found)
}

fn matching(wanted: impl Fn(&Entry) -> bool) -> Result<Vec<Program>, String> {
    let all = processes()?;
    let me = std::process::id();
    Ok(all
        .iter()
        .filter(|entry| entry.id != me && wanted(entry))
        .map(|entry| Program {
            name: entry.name.clone(),
            // Windows reuses ids, so an older parent is the only kind to believe.
            parent: all
                .iter()
                .find(|p| p.id == entry.parent && p.started.is_some() && p.started <= entry.started)
                .map(|p| p.name.clone()),
        })
        .collect())
}

fn is_tool(name: &str) -> bool {
    TOOLS.iter().any(|tool| tool.eq_ignore_ascii_case(name))
}

/// What to do about the connections that agents keep open after Ink has closed.
#[derive(Clone, Copy, PartialEq)]
pub enum Agents {
    /// Their program can be moved aside while it runs, and goes on working from there.
    MoveAside,
    Refuse,
}

/// Fails with what is running from `root`. A program Windows won't describe counts if it has the
/// name of one of Ink's.
pub fn check(root: &Path, places: &Places, agents: Agents) -> Result<(), Stop> {
    let mut programs = matching(|entry| match &entry.path {
        Some(path) => path.ancestors().skip(1).any(|folder| same(folder, root)),
        None => is_tool(&entry.name),
    })?;
    if agents == Agents::MoveAside {
        programs.retain(|program| !program.is_adapter());
    }
    if programs.is_empty() {
        return Ok(());
    }
    Err(Stop::Busy(Busy {
        programs,
        unsaved: unsaved(places),
    }))
}

/// Fails when any copy of Ink, from any folder, may be using the drafts and settings.
pub fn check_data(places: &Places) -> Result<(), Stop> {
    let programs = matching(|entry| {
        !places.sandbox
            && (entry.name.eq_ignore_ascii_case(EDITOR) || entry.name.eq_ignore_ascii_case(HOST))
    })?;
    if programs.is_empty() && !has_sessions(places) {
        return Ok(());
    }
    Err(Stop::Busy(Busy {
        programs,
        unsaved: unsaved(places),
    }))
}

fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path())
}

/// Whether a session holds this lock. One that can't be examined counts as held.
fn is_held(lock: &Path) -> bool {
    match File::open(lock) {
        Ok(file) => file.try_lock_shared().is_err(),
        Err(error) => error.kind() != ErrorKind::NotFound,
    }
}

fn has_sessions(places: &Places) -> bool {
    ["drafts", "recovery"].iter().any(|folder| {
        files(&places.library.join(folder))
            .any(|path| path.extension().is_some_and(|ext| ext == "lock") && is_held(&path))
    })
}

/// Names from the recovery copies that open sessions hold.
fn unsaved(places: &Places) -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct Header {
        name: String,
        path: Option<PathBuf>,
    }
    files(&places.library.join("recovery"))
        .filter(|path| path.extension().is_some_and(|ext| ext == "recovery"))
        .filter(|path| is_held(&path.with_extension("lock")))
        .filter_map(|path| {
            let mut line = String::new();
            BufReader::new(File::open(path).ok()?.take(64 * 1024))
                .read_line(&mut line)
                .ok()?;
            let header: Header = serde_json::from_str(&line).ok()?;
            let file = header.path.as_deref().and_then(Path::file_name);
            Some(file.map_or(header.name, |file| file.to_string_lossy().into_owned()))
        })
        .collect()
}

/// Whether nothing has the file open, which Windows also refuses for a program that is running.
pub fn is_free(path: &Path) -> std::io::Result<bool> {
    const SHARING_VIOLATION: i32 = 32;
    const USER_MAPPED: i32 = 1224;
    match OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(path)
    {
        Ok(_) => Ok(true),
        Err(error) if matches!(error.raw_os_error(), Some(SHARING_VIOLATION | USER_MAPPED)) => {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// Waits for the uninstaller that started this one, which runs from the folder being removed.
pub fn wait_for(id: u32) {
    // SAFETY: the handle is checked, and closed on return.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        if !process.is_null() {
            let process = OwnedHandle::from_raw_handle(process);
            WaitForSingleObject(process.as_raw_handle(), 10_000);
        }
    }
}
