//! Adds Ink's adapter to the configuration of the agent clients on this computer.
//!
//! Nothing here writes on its own. [`status`] only reads. [`plan`] works out one change and the
//! lines it touches, and [`apply`] makes exactly that change, after the caller showed it.

mod clients;
mod diff;
mod jsonc;
mod toml;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use clients::Client;
use clients::{Format, Shape, Spec};
pub use diff::{Kind, Line};

/// The folders and variables that say where clients keep their settings.
pub struct Env {
    pub home: PathBuf,
    /// Ink's own data folder, for what `apply` has to remember.
    pub data: PathBuf,
    vars: BTreeMap<&'static str, OsString>,
}

const VARS: &[&str] = &[
    "APPDATA",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GEMINI_CLI_HOME",
    "XDG_CONFIG_HOME",
    "PATH",
];

impl Env {
    /// This user's real folders. `INK_CONNECT_HOME` names a folder to use as the home folder
    /// instead, where copies of the files can be tried, and turns every other variable off.
    pub fn system() -> Result<Self> {
        let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        if let Some(home) = var("INK_CONNECT_HOME").map(PathBuf::from) {
            ensure!(home.is_absolute(), "INK_CONNECT_HOME has to be a full path");
            let data = var("INK_DATA_DIR").map_or_else(|| home.join(".ink"), PathBuf::from);
            return Ok(Self::at(&home, &data));
        }
        let home = std::env::home_dir()
            .filter(|path| path.is_absolute())
            .context("this user has no home folder")?;
        let data = match var("INK_DATA_DIR") {
            Some(path) => path.into(),
            None if cfg!(windows) => {
                PathBuf::from(var("LOCALAPPDATA").context("Windows has no local data folder")?)
                    .join("Ink")
            }
            None if cfg!(target_os = "macos") => {
                home.join("Library").join("Application Support").join("Ink")
            }
            None => home.join(".local").join("share").join("Ink"),
        };
        Ok(Self {
            vars: VARS
                .iter()
                .filter_map(|name| Some((*name, var(name)?)))
                .collect(),
            home,
            data,
        })
    }

    /// A home folder that stands alone, with no variables and no programs on the path.
    pub fn at(home: &Path, data: &Path) -> Self {
        Self {
            home: home.into(),
            data: data.into(),
            vars: BTreeMap::new(),
        }
    }

    fn var(&self, name: &str) -> Option<PathBuf> {
        self.vars.get(name).map(PathBuf::from)
    }

    /// Roaming settings on Windows.
    fn roaming(&self) -> PathBuf {
        self.var("APPDATA")
            .unwrap_or_else(|| self.home.join("AppData").join("Roaming"))
    }

    fn has_program(&self, name: &str) -> bool {
        let endings: &[&str] = if cfg!(windows) {
            &[".exe", ".cmd", ".bat"]
        } else {
            &[""]
        };
        self.vars.get("PATH").is_some_and(|path| {
            std::env::split_paths(path).any(|dir| {
                endings
                    .iter()
                    .any(|end| dir.join(format!("{name}{end}")).is_file())
            })
        })
    }
}

/// Where the entry goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Client(Client),
    /// A JSON file with an `mcpServers` object, for a client Ink does not know.
    File(PathBuf),
}

impl Target {
    fn spec(&self, env: &Env) -> Spec {
        match self {
            Self::Client(client) => client.spec(env),
            Self::File(file) => Spec {
                file: file.clone(),
                format: Format::Json,
                path: vec!["mcpServers", NAME],
                shape: Shape::Command,
                signs: vec![file.clone()],
                programs: &[],
            },
        }
    }
}

/// The name of Ink's entry in every client.
pub const NAME: &str = "ink";

/// What the adapter is started with. See `ink-mcp --help`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// One tool for each operation instead of the five that run programs.
    pub granular: bool,
    /// The browser for web tools, which are off without one.
    pub browser: Option<String>,
    /// What that browser may open.
    pub allow: Vec<String>,
    pub pipe: Option<String>,
    /// Other options the entry already had, such as `--workspace`, as they were written.
    pub kept: Vec<(String, String)>,
}

const KEPT: &[&str] = &[
    "--name",
    "--only-pipe",
    "--workspace",
    "--skills",
    "--reference",
    "--screenshots",
    "--repository",
];

impl Options {
    pub fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        let mut add = |flag: &str, value: &str| args.extend([flag.to_owned(), value.to_owned()]);
        if let Some(pipe) = &self.pipe {
            add("--pipe", pipe);
        }
        if self.granular {
            add("--tools", "granular");
        }
        if let Some(browser) = &self.browser {
            add("--browser", browser);
            self.allow.iter().for_each(|rule| add("--web-allow", rule));
        }
        self.kept.iter().for_each(|(flag, value)| add(flag, value));
        args
    }

    /// None when the adapter would not start with these, or Ink does not know one of them.
    pub fn parse(args: &[String]) -> Option<Self> {
        let mut options = Self::default();
        let mut tools = false;
        for pair in args.chunks(2) {
            let [flag, value] = pair else { return None };
            match flag.as_str() {
                "--tools" if !tools => {
                    tools = true;
                    options.granular = match value.as_str() {
                        "code" => false,
                        "granular" => true,
                        _ => return None,
                    }
                }
                "--browser" if options.browser.is_none() => options.browser = Some(value.clone()),
                "--web-allow" => options.allow.push(value.clone()),
                "--pipe" if options.pipe.is_none() => options.pipe = Some(value.clone()),
                flag if KEPT.contains(&flag) => options.kept.push((flag.into(), value.clone())),
                _ => return None,
            }
        }
        options.check().is_ok().then_some(options)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            self.browser.is_some() || self.allow.is_empty(),
            "Choose a browser for the addresses agents may open."
        );
        ensure!(
            self.browser.is_none() || !self.allow.is_empty(),
            "Add at least one address or folder the browser may open."
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No sign of the client, and no entry.
    NotInstalled,
    NotConnected,
    /// The entry starts this copy of the adapter.
    Connected,
    /// The entry starts an adapter somewhere else, such as where Ink used to be.
    Outdated,
    /// There is an entry, but not one Ink would write, so it was made or changed by hand.
    Edited,
    /// The file cannot be read as what it should be. Ink leaves such a file alone.
    Unreadable(String),
}

#[derive(Clone, Debug)]
pub struct Status {
    pub file: PathBuf,
    pub state: State,
    /// What an entry Ink understands starts the adapter with.
    pub options: Option<Options>,
    /// The program an entry starts.
    pub command: Option<String>,
}

fn load(file: &Path) -> Result<Option<String>> {
    match fs::read(file) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .ok()
            .with_context(|| format!("{} is not UTF-8 text", file.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("{} can’t be read", file.display())),
    }
}

fn read(spec: &Spec, text: &str, path: &[&str]) -> Result<Option<Value>> {
    match spec.format {
        Format::Json if jsonc::blank(text) => Ok(None),
        Format::Json => Ok(jsonc::find(&jsonc::parse(text)?, path).map(|node| node.value(text))),
        Format::Toml => toml::read(text, path),
    }
}

fn same_program(a: &str, b: &Path) -> bool {
    let b = b.to_string_lossy();
    if cfg!(windows) {
        a.replace('/', "\\")
            .eq_ignore_ascii_case(&b.replace('/', "\\"))
    } else {
        a == b
    }
}

/// Looks at one client without changing anything. `adapter` is this copy of `ink-mcp`.
pub fn status(env: &Env, target: &Target, adapter: &Path) -> Status {
    let spec = target.spec(env);
    let mut status = Status {
        file: spec.file.clone(),
        state: State::NotConnected,
        options: None,
        command: None,
    };
    let entry = load(&spec.file).and_then(|text| {
        let text = text.unwrap_or_default();
        read(&spec, &text, &spec.path(&text))
    });
    status.state = match entry {
        Err(error) => State::Unreadable(format!("{error:#}")),
        Ok(None) if spec.installed(env) => State::NotConnected,
        Ok(None) => State::NotInstalled,
        Ok(Some(entry)) => match spec.shape.launch(&entry) {
            Some((command, args)) => {
                status.options = Options::parse(&args);
                let same = same_program(&command, adapter);
                status.command = Some(command);
                match (&status.options, same) {
                    (None, _) => State::Edited,
                    (Some(_), true) => State::Connected,
                    (Some(_), false) => State::Outdated,
                }
            }
            None => State::Edited,
        },
    };
    status
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Add the entry, or bring the one that is there up to date.
    Write(Options),
    Remove,
}

/// What `apply` wrote to a file, so that Remove can put back exactly what was there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Receipt {
    /// The file as Ink left it.
    len: usize,
    hash: String,
    /// The backup beside the file is the file as it was before Ink's entry.
    exact: bool,
    #[serde(default)]
    backup_hash: Option<String>,
    #[serde(default)]
    backup_index: u32,
    created_file: bool,
    #[serde(default)]
    created_folders: Vec<PathBuf>,
    /// Objects that were made to hold the entry, and go again with it.
    #[serde(default)]
    created: Vec<String>,
}

impl Receipt {
    fn matches(&self, text: Option<&str>) -> bool {
        text.is_some_and(|text| text.len() == self.len && hash(text) == self.hash)
    }
}

/// FNV-1a. It only has to notice that a file changed.
fn hash(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

type Receipts = BTreeMap<String, Receipt>;

fn receipts_file(env: &Env) -> PathBuf {
    env.data.join("agent-clients.json")
}

fn receipts(env: &Env) -> Receipts {
    fs::read(receipts_file(env))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Backup {
    /// Do not touch any sibling file.
    Keep,
    /// Save the file as it is now.
    Write,
    /// Remove a verified backup after restoring its contents or removing a file Ink made.
    Delete,
}

/// One change to one file, worked out but not made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub file: PathBuf,
    /// Where the file as it is now is kept, beside it.
    pub backup: PathBuf,
    /// The lines that change, with two around them whose values are hidden.
    pub lines: Vec<Line>,
    before: Option<String>,
    backup_before: Option<String>,
    /// None takes away a file that Ink made.
    after: Option<String>,
    step: Backup,
    receipt: Option<Receipt>,
}

impl Plan {
    /// False when the file already is what was asked for.
    pub fn changes(&self) -> bool {
        self.before != self.after
    }

    pub fn creates_file(&self) -> bool {
        self.before.is_none()
    }

    pub fn deletes_file(&self) -> bool {
        self.after.is_none()
    }

    /// Whether the file as it is now gets saved beside it.
    pub fn backs_up(&self) -> bool {
        self.step == Backup::Write && self.before.is_some()
    }

    pub fn restores_backup(&self) -> bool {
        self.step == Backup::Delete && self.receipt.is_none() && self.after.is_some()
    }
}

fn backup_file(file: &Path, index: u32) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".ink-backup");
    if index > 0 {
        name.push(format!("-{index}"));
    }
    file.with_file_name(name)
}

fn owned_backup(file: &Path, receipt: Option<&Receipt>) -> Option<String> {
    let receipt = receipt?;
    let expected = receipt.backup_hash.as_ref()?;
    let backup = backup_file(file, receipt.backup_index);
    if !backup.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let text = fs::read_to_string(backup).ok()?;
    (hash(&text) == *expected).then_some(text)
}

fn missing(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error).with_context(|| format!("{} can’t be checked", path.display())),
    }
}

/// Works out what `action` does to the client's file. Reads only.
pub fn plan(env: &Env, target: &Target, adapter: &Path, action: &Action) -> Result<Plan> {
    let spec = target.spec(env);
    let before = load(&spec.file)?;
    let text = before.as_deref().unwrap_or_default();
    let path = spec.path(text);
    let entry = read(&spec, text, &path)
        .with_context(|| format!("Ink can’t read {} safely", spec.file.display()))?;
    let old = receipts(env).remove(&*spec.file.to_string_lossy());
    let mut backup_index = old.as_ref().map_or(0, |r| r.backup_index);
    let backup_before = owned_backup(&spec.file, old.as_ref());
    let untouched = old
        .as_ref()
        .is_some_and(|r| r.exact && r.matches(before.as_deref()));
    let (after, mut step, mut receipt) = match action {
        Action::Write(options) => {
            options.check()?;
            let command = adapter.to_str().context("the adapter’s path is not text")?;
            let wanted = spec.shape.entry(command, &options.args());
            let understood = entry
                .as_ref()
                .is_some_and(|e| spec.shape.launch(e).is_some());
            let set = spec.put(text, &path, &wanted, understood)?;
            let (step, mut receipt) = match old {
                Some(receipt) if untouched => (Backup::Keep, receipt),
                old => {
                    let old = old.unwrap_or_default();
                    let step = match before {
                        Some(_) => Backup::Write,
                        None => Backup::Keep,
                    };
                    let receipt = Receipt {
                        exact: entry.is_none(),
                        backup_hash: before.as_deref().map(hash),
                        created_file: before.is_none() || (entry.is_some() && old.created_file),
                        created: if entry.is_none() {
                            set.created
                        } else {
                            old.created
                        },
                        created_folders: old.created_folders,
                        ..Receipt::default()
                    };
                    (step, receipt)
                }
            };
            (receipt.len, receipt.hash) = (set.text.len(), hash(&set.text));
            (Some(set.text), step, Some(receipt))
        }
        Action::Remove => {
            ensure!(entry.is_some(), "Ink is not in {}", spec.file.display());
            let old = old.unwrap_or_default();
            let saved = match untouched {
                true if old.created_file => Some(None),
                true => backup_before.clone().map(Some),
                false => None,
            };
            match saved {
                Some(after) => (after, Backup::Delete, None),
                None => {
                    let after = spec.remove(text, &path, &old.created)?;
                    // A file Ink made that holds nothing else goes, and leaves no backup behind.
                    match old.created_file && spec.empty(&after) {
                        true => (None, Backup::Delete, None),
                        false => (Some(after), Backup::Write, None),
                    }
                }
            }
        }
    };
    let mut backup = backup_file(&spec.file, backup_index);
    if step == Backup::Delete && backup_before.is_none() {
        step = Backup::Keep;
    }
    if step == Backup::Write {
        if backup_before.is_none() {
            while !missing(&backup)? {
                backup_index = backup_index
                    .checked_add(1)
                    .context("No backup name is available")?;
                backup = backup_file(&spec.file, backup_index);
            }
        }
        if let Some(receipt) = &mut receipt {
            receipt.backup_index = backup_index;
        }
    }
    Ok(Plan {
        lines: diff::lines(
            &spec.format,
            &path,
            text,
            after.as_deref().unwrap_or_default(),
        )?,
        file: spec.file,
        backup,
        before,
        backup_before,
        after,
        step,
        receipt,
    })
}

fn write(file: &Path, text: &str) -> Result<()> {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".ink-tmp");
    let draft = file.with_file_name(name);
    let mut output = fs::File::create_new(&draft)
        .with_context(|| format!("{} can’t be created", draft.display()))?;
    let written = output.write_all(text.as_bytes());
    drop(output);
    let done = written
        .and_then(|()| match fs::metadata(file) {
            Ok(meta) => fs::set_permissions(&draft, meta.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| fs::rename(&draft, file));
    if done.is_err() {
        _ = fs::remove_file(&draft);
    }
    done.with_context(|| format!("{} can’t be written", file.display()))
}

/// Makes the change in `plan`, unless the file is no longer what the plan was made from.
pub fn apply(env: &Env, plan: &Plan) -> Result<()> {
    ensure!(
        load(&plan.file)? == plan.before,
        "{} changed in the meantime. Look at the change again.",
        plan.file.display()
    );
    let key = plan.file.to_string_lossy().into_owned();
    let mut all = receipts(env);
    let still_owned = || {
        all.get(&key).is_some_and(|receipt| {
            backup_file(&plan.file, receipt.backup_index) == plan.backup
                && owned_backup(&plan.file, Some(receipt)) == plan.backup_before
        })
    };
    if plan.step != Backup::Keep {
        ensure!(
            if plan.backup_before.is_some() {
                still_owned()
            } else {
                missing(&plan.backup)?
            },
            "The backup changed in the meantime. Look at the change again."
        );
    }
    let mut receipt = plan.receipt.clone();
    if let (Some(receipt), Some(folder)) = (&mut receipt, plan.file.parent()) {
        let missing: Vec<_> = folder
            .ancestors()
            .take_while(|folder| !folder.exists())
            .map(Path::to_owned)
            .collect();
        fs::create_dir_all(folder)
            .with_context(|| format!("{} can’t be created", folder.display()))?;
        receipt.created_folders.extend(missing);
    }
    if let (Backup::Write, Some(before)) = (&plan.step, &plan.before) {
        if plan.backup_before.is_some() {
            write(&plan.backup, before)?;
        } else {
            fs::File::create_new(&plan.backup)
                .and_then(|mut file| file.write_all(before.as_bytes()))
                .with_context(|| format!("{} can’t be created", plan.backup.display()))?;
        }
    }
    match &plan.after {
        Some(text) => write(&plan.file, text)?,
        None => fs::remove_file(&plan.file)
            .with_context(|| format!("{} can’t be removed", plan.file.display()))?,
    }
    if plan.step == Backup::Delete && still_owned() {
        _ = fs::remove_file(&plan.backup);
    }
    match receipt {
        Some(receipt) => _ = all.insert(key, receipt),
        None => {
            // Folders Ink made go again if nothing else moved in.
            for folder in all
                .remove(&key)
                .map(|r| r.created_folders)
                .unwrap_or_default()
            {
                _ = fs::remove_dir(folder);
            }
        }
    }
    // The client's file is written. If this note about it cannot be kept, a later Remove takes
    // the entry out of the file as it is then, instead of putting the backup back.
    let file = receipts_file(env);
    _ = match all.is_empty() {
        true => fs::remove_file(&file),
        false => fs::create_dir_all(&env.data)
            .and_then(|()| fs::write(&file, serde_json::to_vec_pretty(&all).unwrap_or_default())),
    };
    Ok(())
}
