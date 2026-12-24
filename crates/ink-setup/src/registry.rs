//! Ink's entries in Windows: installed apps, shortcuts, the .ink file type and PATH.
//!
//! `Before` holds what was there, so that a change that fails halfway can be put back.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use rune_core::{
    com::HResult,
    win_reg::{CURRENT_USER, RegKey, RegValue},
};
use rune_update::win_install::{
    CLASSES_KEY, UNINSTALL_KEY, assoc::prog_id_command_under, command_points_inside, folders,
    shortcut,
};
use windows_sys::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};

use crate::{
    product::{APP_ID, DOCUMENT_ICON, EDITOR, PROG_ID, Places, UNINSTALLER, VERSION, same},
    receipt::{Receipt, registered_folder},
    swap::explain,
    words::t,
};

const ENVIRONMENT: &str = "Environment";
const LINK: &str = "Ink.lnk";

fn uninstall_key() -> String {
    format!(r"{UNINSTALL_KEY}\{APP_ID}")
}

fn type_key() -> String {
    format!(r"{CLASSES_KEY}\{PROG_ID}")
}

fn extension_key() -> String {
    format!(r"{CLASSES_KEY}\.ink")
}

fn openers_key() -> String {
    format!(r"{CLASSES_KEY}\.ink\OpenWithProgids")
}

fn failed(error: impl std::fmt::Display) -> String {
    format!("{}\n{error}", t("Windows didn’t accept Ink’s settings."))
}

/// `None` when it isn't there. Anything else that keeps it from being read is an error.
fn found<T>(result: Result<T, HResult>) -> Result<Option<T>, String> {
    const FILE_NOT_FOUND: HResult = HResult::from_win32(2);
    const PATH_NOT_FOUND: HResult = HResult::from_win32(3);
    match result {
        Ok(value) => Ok(Some(value)),
        Err(FILE_NOT_FOUND | PATH_NOT_FOUND) => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

struct Tree {
    values: Vec<(String, RegValue)>,
    keys: Vec<(String, Tree)>,
}

impl Tree {
    fn read(path: &str) -> Result<Option<Self>, String> {
        let Some(key) = found(CURRENT_USER.open(path))? else {
            return Ok(None);
        };
        let mut tree = Self {
            values: vec![],
            keys: vec![],
        };
        for name in key.value_names().map_err(failed)? {
            let value = key.get_value(&name).map_err(failed)?;
            tree.values.push((name, value));
        }
        for name in key.subkey_names().map_err(failed)? {
            if let Some(inner) = Self::read(&format!(r"{path}\{name}"))? {
                tree.keys.push((name, inner));
            }
        }
        Ok(Some(tree))
    }

    fn write(&self, path: &str) -> Result<(), String> {
        let key = CURRENT_USER.create(path).map_err(failed)?;
        for (name, value) in &self.values {
            key.set_bytes(name, value.ty, &value.bytes)
                .map_err(failed)?;
        }
        self.keys
            .iter()
            .try_for_each(|(name, tree)| tree.write(&format!(r"{path}\{name}")))
    }
}

fn value(path: &str, name: &str) -> Result<Option<RegValue>, String> {
    match found(CURRENT_USER.open(path))? {
        Some(key) => found(key.get_value(name)),
        None => Ok(None),
    }
}

fn put(path: &str, name: &str, value: Option<&RegValue>) -> Result<(), String> {
    if let Some(value) = value {
        let key = CURRENT_USER.create(path).map_err(failed)?;
        return key.set_bytes(name, value.ty, &value.bytes).map_err(failed);
    }
    if let Some(key) = found(CURRENT_USER.open_rw(path))? {
        found(key.remove_value(name))?;
    }
    Ok(())
}

fn remove_tree(path: &str) -> Result<(), String> {
    found(CURRENT_USER.remove_tree(path)).map(drop)
}

/// Removes the keys for .ink files that have nothing left in them.
fn tidy() -> Result<(), String> {
    for path in [openers_key(), extension_key()] {
        if let Some(key) = found(CURRENT_USER.open(&path))?
            && key.is_empty().map_err(failed)?
        {
            found(CURRENT_USER.remove_key(&path))?;
        }
    }
    Ok(())
}

pub struct Before {
    entry: Option<Tree>,
    kind: Option<Tree>,
    opens: Option<RegValue>,
    offered: Option<RegValue>,
    /// The folder was on PATH.
    pub on_path: bool,
    links: Vec<(PathBuf, Option<Vec<u8>>)>,
    root: PathBuf,
    sandbox: bool,
}

impl Before {
    pub fn read(places: &Places, root: &Path) -> Result<Self, String> {
        let link = |folder: &Path| {
            let link = folder.join(LINK);
            match fs::read(&link) {
                Ok(bytes) => Ok((link, Some(bytes))),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok((link, None)),
                Err(error) => Err(explain(&error, &link)),
            }
        };
        Ok(Self {
            entry: Tree::read(&uninstall_key())?,
            kind: Tree::read(&type_key())?,
            opens: value(&extension_key(), "")?,
            offered: value(&openers_key(), PROG_ID)?,
            on_path: is_on_path(root),
            links: vec![link(&places.start_menu)?, link(&places.desktop)?],
            root: root.to_owned(),
            sandbox: places.sandbox,
        })
    }

    /// Puts back all it can, and returns the first problem.
    pub fn restore(&self) -> Result<(), String> {
        let tree = |path: String, tree: &Option<Tree>| {
            remove_tree(&path)?;
            tree.as_ref().map_or(Ok(()), |tree| tree.write(&path))
        };
        let link = |(link, bytes): &(PathBuf, Option<Vec<u8>>)| {
            let done = match bytes {
                Some(bytes) if fs::read(link).ok().as_ref() == Some(bytes) => Ok(()),
                Some(bytes) => fs::write(link, bytes),
                None => fs::remove_file(link),
            };
            match done {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(explain(&error, link)),
                _ => Ok(()),
            }
        };
        // Only the folder itself, since other programs change PATH too.
        let path = match (self.on_path, is_on_path(&self.root)) {
            (false, true) => leave_path(&self.root),
            (true, false) => join_path(&self.root),
            _ => Ok(()),
        };
        let results = [
            tree(uninstall_key(), &self.entry),
            tree(type_key(), &self.kind),
            put(&extension_key(), "", self.opens.as_ref()),
            put(&openers_key(), PROG_ID, self.offered.as_ref()),
            tidy(),
            path,
        ];
        let links = self.links.iter().map(link).collect::<Vec<_>>();
        announce(self.sandbox);
        results.into_iter().chain(links).collect()
    }
}

/// What opens .ink files now, when it isn't Ink.
pub fn opened_with() -> Option<String> {
    let key = CURRENT_USER.open(&extension_key()).ok()?;
    let now = key.get_string("").ok()?;
    (!now.is_empty() && now != PROG_ID).then_some(now)
}

/// Tells other programs that file types and PATH may have changed.
fn announce(sandbox: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    if sandbox {
        return;
    }
    folders::associations_changed();
    let name: Vec<u16> = "Environment\0".encode_utf16().collect();
    // SAFETY: `name` ends with a zero and outlives this call, which waits for the windows.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            name.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            std::ptr::null_mut(),
        );
    }
}

struct Search {
    kind: u32,
    text: String,
}

impl Search {
    fn read() -> Result<Self, String> {
        let Some(value) = value(ENVIRONMENT, "Path")? else {
            return Ok(Self {
                kind: REG_EXPAND_SZ,
                text: String::new(),
            });
        };
        let odd = || t("Your PATH has an unusual format, so setup won’t change it.").to_owned();
        let (units, rest) = value.bytes.as_chunks();
        if !matches!(value.ty, REG_SZ | REG_EXPAND_SZ) || !rest.is_empty() {
            return Err(odd());
        }
        let units: Vec<u16> = units.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        let text = String::from_utf16(&units).map_err(|_| odd())?;
        let text = text.trim_end_matches('\0').to_owned();
        if text.contains('\0') {
            return Err(odd());
        }
        Ok(Self {
            kind: value.ty,
            text,
        })
    }

    fn write(&self, text: &str) -> Result<(), String> {
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        let key = CURRENT_USER.create(ENVIRONMENT).map_err(failed)?;
        key.set_bytes("Path", self.kind, &bytes).map_err(failed)
    }

    fn is(part: &str, folder: &Path) -> bool {
        let part = part.trim().trim_matches('"').trim_end_matches('\\');
        !part.is_empty() && same(Path::new(part), folder)
    }

    fn has(&self, folder: &Path) -> bool {
        self.text.split(';').any(|part| Self::is(part, folder))
    }
}

fn is_on_path(folder: &Path) -> bool {
    Search::read().is_ok_and(|search| search.has(folder))
}

fn join_path(folder: &Path) -> Result<(), String> {
    let search = Search::read()?;
    if search.has(folder) {
        return Ok(());
    }
    let gap = if search.text.is_empty() || search.text.ends_with(';') {
        ""
    } else {
        ";"
    };
    search.write(&format!("{}{gap}{}", search.text, folder.display()))
}

fn leave_path(folder: &Path) -> Result<(), String> {
    let search = Search::read()?;
    if !search.has(folder) {
        return Ok(());
    }
    let rest: Vec<_> = search
        .text
        .split(';')
        .filter(|part| !Search::is(part, folder))
        .collect();
    search.write(&rest.join(";"))
}

fn set(key: &RegKey, name: &str, text: &str) -> Result<(), String> {
    key.set_string(name, text).map_err(failed)
}

fn create(path: &str) -> Result<RegKey, String> {
    CURRENT_USER.create(path).map_err(failed)
}

fn is_ours(link: &Path, root: &Path) -> bool {
    shortcut::target_of(link).is_some_and(|target| same(&target, &root.join(EDITOR)))
}

fn add_link(folder: &Path, root: &Path) -> Result<(), String> {
    let link = folder.join(LINK);
    // Someone else's shortcut of the same name stays.
    if link.exists() && !is_ours(&link, root) {
        return Ok(());
    }
    let home = folders::profile().unwrap_or_else(|| root.to_owned());
    shortcut::create(&link, &root.join(EDITOR), APP_ID, None, "Ink", &home).map_err(failed)
}

fn remove_link(folder: &Path, root: &Path) -> Result<(), String> {
    let link = folder.join(LINK);
    if !is_ours(&link, root) {
        return Ok(());
    }
    fs::remove_file(&link).map_err(|error| explain(&error, &link))
}

/// Makes Windows match the receipt. `earlier` says what the last setup added, which is what goes
/// when a choice is turned off.
pub fn apply(
    receipt: &Receipt,
    earlier: Option<&Receipt>,
    places: &Places,
    size: u64,
) -> Result<(), String> {
    let (root, choices) = (&receipt.root, receipt.choices);
    let program = |name: &str| root.join(name).display().to_string();
    let entry = create(&uninstall_key())?;
    let remove = format!("\"{}\" --uninstall", program(UNINSTALLER));
    for (name, text) in [
        ("DisplayName", "Ink"),
        ("DisplayVersion", VERSION),
        ("DisplayIcon", &format!("{},0", program(EDITOR))),
        ("Publisher", "Ink"),
        ("InstallLocation", &root.display().to_string()),
        ("UninstallString", &remove),
        ("QuietUninstallString", &format!("{remove} --quiet")),
    ] {
        set(&entry, name, text)?;
    }
    let kilobytes = u32::try_from(size / 1024).unwrap_or(u32::MAX);
    for (name, number) in [
        ("NoModify", 1),
        ("NoRepair", 1),
        ("EstimatedSize", kilobytes),
    ] {
        entry.set_u32(name, number).map_err(failed)?;
    }

    add_link(&places.start_menu, root)?;
    if choices.desktop {
        add_link(&places.desktop, root)?;
    } else if earlier.is_some_and(|earlier| earlier.choices.desktop) {
        remove_link(&places.desktop, root)?;
    }

    if choices.files {
        let kind = create(&type_key())?;
        set(&kind, "", t("Ink design"))?;
        set(&kind, "AppUserModelID", APP_ID)?;
        let icon = kind.create("DefaultIcon").map_err(failed)?;
        set(&icon, "", &format!("\"{}\"", program(DOCUMENT_ICON)))?;
        let open = kind.create(r"shell\open\command").map_err(failed)?;
        set(&open, "", &format!("\"{}\" \"%1\"", program(EDITOR)))?;
        set(&create(&openers_key())?, PROG_ID, "")?;
        set(&create(&extension_key())?, "", PROG_ID)?;
    } else {
        release_files(receipt)?;
    }

    if choices.path {
        join_path(root)?;
    } else if earlier.is_some_and(|earlier| earlier.added_path) {
        leave_path(root)?;
    }
    announce(places.sandbox);
    Ok(())
}

/// Gives .ink files back to whatever opened them before.
fn release_files(receipt: &Receipt) -> Result<(), String> {
    let command = prog_id_command_under(CLASSES_KEY, PROG_ID);
    if !command.is_some_and(|command| command_points_inside(&command, &receipt.root)) {
        return Ok(());
    }
    if let Some(key) = found(CURRENT_USER.open_rw(&extension_key()))?
        && key.get_string("").is_ok_and(|now| now == PROG_ID)
    {
        match &receipt.opened_with {
            Some(before) => set(&key, "", before)?,
            None => key.remove_value("").map_err(failed)?,
        }
    }
    put(&openers_key(), PROG_ID, None)?;
    tidy()?;
    remove_tree(&type_key())
}

/// Takes out what `apply` put in, where it still belongs to this installation. The entry in
/// Installed apps stays until `unlist`.
pub fn remove(receipt: &Receipt, places: &Places) -> Result<(), String> {
    remove_link(&places.start_menu, &receipt.root)?;
    if receipt.choices.desktop {
        remove_link(&places.desktop, &receipt.root)?;
    }
    release_files(receipt)?;
    if receipt.added_path {
        leave_path(&receipt.root)?;
    }
    announce(places.sandbox);
    Ok(())
}

/// Takes Ink off the list of installed apps.
pub fn unlist(receipt: &Receipt) -> Result<(), String> {
    if registered_folder().is_some_and(|folder| same(&folder, &receipt.root)) {
        remove_tree(&uninstall_key())?;
    }
    Ok(())
}
