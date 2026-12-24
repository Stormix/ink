//! Local branch management in repositories the user authorized.
//!
//! Nothing here can lose work: there is no force, stash, reset, merge, commit or network access.
//! Agents create, rename and delete only branches under one prefix.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use super::parse;
use crate::access::unique_alias;
use crate::wire::Fault;

const PREFIX: &str = "agent/";
const PROTECTED: [&str; 8] = [
    "main",
    "master",
    "trunk",
    "develop",
    "development",
    "staging",
    "production",
    "gh-pages",
];
const READ_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
const MAX_LISTED: usize = 500;

pub struct Repositories {
    known: Vec<Repository>,
    /// One change at a time, so a check still holds when its change runs.
    changing: Mutex<()>,
}

struct Repository {
    alias: String,
    root: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    repository: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    repository: Option<String>,
    name: String,
    from: Option<String>,
    #[serde(default)]
    switch: bool,
    current: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    repository: Option<String>,
    name: String,
    current: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    repository: Option<String>,
    name: String,
    new_name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    repository: Option<String>,
    name: String,
    commit: String,
}

struct Branch {
    name: String,
    commit: String,
    upstream: Option<String>,
    track: String,
    date: String,
    /// Checked out here or in another worktree.
    worktree: bool,
}

struct State {
    /// `None` when no branch is checked out.
    current: Option<String>,
    commit: Option<String>,
    staged: usize,
    unstaged: usize,
    untracked: usize,
    conflicted: usize,
    unfinished: Option<&'static str>,
}

impl State {
    fn clean(&self) -> bool {
        self.staged + self.unstaged + self.untracked + self.conflicted == 0
    }
}

impl Repositories {
    pub fn new(folders: Vec<PathBuf>) -> Result<Self> {
        let mut known: Vec<Repository> = Vec::new();
        for folder in folders {
            let root = folder
                .canonicalize()
                .with_context(|| format!("repository {} is not available", folder.display()))?;
            let root = plain(root);
            let top = run(&root, &["rev-parse", "--show-toplevel"], false)
                .map_err(|fault| anyhow::anyhow!("{}: {}", folder.display(), fault.message))?;
            let top = Path::new(top.trim_end_matches(['\r', '\n']))
                .canonicalize()
                .map(plain)
                .with_context(|| format!("{} is not a Git repository", folder.display()))?;
            // Authorizing a subfolder must not quietly authorize everything around it.
            ensure!(
                top == root,
                "{} is inside a repository; give its top folder {}",
                folder.display(),
                top.display()
            );
            if known.iter().any(|known| known.root == root) {
                continue;
            }
            let alias = unique_alias(&root, known.iter().map(|known| known.alias.as_str()));
            known.push(Repository { alias, root });
        }
        Ok(Self {
            known,
            changing: Mutex::default(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    pub fn call(&self, tool: &str, arguments: Value) -> Result<Value, Fault> {
        if tool == "list_branches" {
            let List { repository } = parse(arguments)?;
            return self.find(repository.as_deref())?.describe();
        }
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        match tool {
            "create_branch" => {
                let params: Create = parse(arguments)?;
                self.find(params.repository.as_deref())?.create(&params)
            }
            "switch_branch" => {
                let params: Switch = parse(arguments)?;
                self.find(params.repository.as_deref())?
                    .switch(&params.name, &params.current)
            }
            "rename_branch" => {
                let params: Rename = parse(arguments)?;
                self.find(params.repository.as_deref())?
                    .rename(&params.name, &params.new_name)
            }
            "delete_branch" => {
                let params: Delete = parse(arguments)?;
                self.find(params.repository.as_deref())?
                    .delete(&params.name, &params.commit)
            }
            _ => Err(Fault::invalid(format!("unknown tool '{tool}'"))),
        }
    }

    fn find(&self, alias: Option<&str>) -> Result<&Repository, Fault> {
        let names = || {
            let names: Vec<_> = self.known.iter().map(|known| &known.alias).collect();
            format!("the authorized repositories are {names:?}")
        };
        match alias {
            Some(alias) => self
                .known
                .iter()
                .find(|known| known.alias == alias)
                .ok_or_else(|| {
                    Fault::new("not_allowed", format!("'{alias}' is not one; {}", names()))
                }),
            None => match self.known.as_slice() {
                [only] => Ok(only),
                _ => Err(Fault::invalid(format!("give a repository; {}", names()))),
            },
        }
    }
}

impl Repository {
    fn read(&self, arguments: &[&str]) -> Result<String, Fault> {
        run(&self.root, arguments, false).map_err(|fault| self.hide(fault))
    }

    fn write(&self, arguments: &[&str]) -> Result<String, Fault> {
        run(&self.root, arguments, true).map_err(|fault| self.hide(fault))
    }

    /// Agents know a repository by its name only.
    fn hide(&self, mut fault: Fault) -> Fault {
        let path = self.root.to_string_lossy();
        for path in [path.replace('\\', "/"), path.into_owned()] {
            fault.message = fault.message.replace(&path, &self.alias);
        }
        fault
    }

    fn describe(&self) -> Result<Value, Fault> {
        let state = self.state()?;
        let default = self.default_branch();
        let branches = self.branches()?;
        let truncated = branches.len() > MAX_LISTED;
        let branches: Vec<_> = branches
            .iter()
            .take(MAX_LISTED)
            .map(|branch| {
                let current = state.current.as_ref() == Some(&branch.name);
                json!({
                    "name": branch.name,
                    "commit": branch.commit,
                    "date": branch.date,
                    "upstream": branch.upstream,
                    "upstream_state": branch.track,
                    "current": current,
                    "in_other_worktree": branch.worktree && !current,
                    "protected": protected(&branch.name, default.as_deref()),
                })
            })
            .collect();
        Ok(json!({
            "repository": self.alias,
            "current": state.current,
            "commit": state.commit,
            "default": default,
            "clean": state.clean(),
            "uncommitted": {
                "staged": state.staged,
                "unstaged": state.unstaged,
                "untracked": state.untracked,
                "conflicted": state.conflicted,
            },
            "unfinished": state.unfinished,
            "agent_prefix": PREFIX,
            "branches": branches,
            "truncated": truncated,
        }))
    }

    fn state(&self) -> Result<State, Fault> {
        let text = self.read(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ])?;
        let mut state = State {
            current: None,
            commit: None,
            staged: 0,
            unstaged: 0,
            untracked: 0,
            conflicted: 0,
            unfinished: self.unfinished()?,
        };
        let mut fields = text.split('\0');
        while let Some(field) = fields.next() {
            if let Some(name) = field.strip_prefix("# branch.head ") {
                state.current = (name != "(detached)").then(|| name.into());
            } else if let Some(commit) = field.strip_prefix("# branch.oid ") {
                state.commit = (commit != "(initial)").then(|| commit.into());
            } else if field.starts_with("? ") {
                state.untracked += 1;
            } else if field.starts_with("u ") {
                state.conflicted += 1;
            } else if field.starts_with("1 ") || field.starts_with("2 ") {
                let mut marks = field[2..].chars();
                state.staged += usize::from(marks.next() != Some('.'));
                state.unstaged += usize::from(marks.next() != Some('.'));
                if field.starts_with("2 ") {
                    // A rename is followed by its old path.
                    fields.next();
                }
            }
        }
        Ok(state)
    }

    fn unfinished(&self) -> Result<Option<&'static str>, Fault> {
        let folder = self.read(&["rev-parse", "--absolute-git-dir"])?;
        let folder = Path::new(folder.trim_end_matches(['\r', '\n']));
        let marks = [
            ("MERGE_HEAD", "merge"),
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase or patch"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
            ("BISECT_LOG", "bisect"),
            ("sequencer", "cherry-pick or revert"),
        ];
        Ok(marks
            .into_iter()
            .find(|(file, _)| folder.join(file).exists())
            .map(|(_, what)| what))
    }

    fn branches(&self) -> Result<Vec<Branch>, Fault> {
        let format = "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:track,nobracket)%00%(committerdate:iso-strict)%00%(if)%(worktreepath)%(then)1%(end)";
        let text = self.read(&[
            "for-each-ref",
            "--sort=-committerdate",
            format,
            "refs/heads",
        ])?;
        Ok(text
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\0');
                let mut next = || fields.next().map(str::to_owned);
                Some(Branch {
                    name: next()?.strip_prefix("refs/heads/")?.to_owned(),
                    commit: next()?,
                    upstream: next()?.strip_prefix("refs/remotes/").map(str::to_owned),
                    track: next()?,
                    date: next()?,
                    worktree: next()? == "1",
                })
            })
            .collect())
    }

    fn default_branch(&self) -> Option<String> {
        let head = self.read(&[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ]);
        let name = head.ok()?;
        name.trim().strip_prefix("origin/").map(str::to_owned)
    }

    fn branch(&self, name: &str) -> Result<Branch, Fault> {
        self.branches()?
            .into_iter()
            .find(|branch| branch.name == name)
            .ok_or_else(|| {
                Fault::new(
                    "not_found",
                    format!("there is no local branch '{name}' in {}", self.alias),
                )
            })
    }

    /// A branch agents may rename or delete: their own, and not in use anywhere.
    fn free(&self, name: &str) -> Result<Branch, Fault> {
        if !name.starts_with(PREFIX) || protected(name, self.default_branch().as_deref()) {
            return Err(refused(format!(
                "'{name}' is protected; only {PREFIX}... branches can be renamed or deleted"
            )));
        }
        let branch = self.branch(name)?;
        if branch.worktree {
            return Err(refused(format!("'{name}' is checked out")));
        }
        Ok(branch)
    }

    fn unused(&self, name: &str) -> Result<(), Fault> {
        let rest = name.strip_prefix(PREFIX).unwrap_or_default();
        if rest.is_empty() || name.len() > 200 {
            return Err(Fault::invalid(format!(
                "branch names start with {PREFIX} and have at most 200 characters"
            )));
        }
        self.read(&["check-ref-format", "--branch", name])
            .map_err(|_| Fault::invalid(format!("'{name}' is not a valid branch name")))?;
        // Windows keeps branches in files, so names that differ only by case collide.
        let wanted = name.to_lowercase();
        let taken = self.branches()?.into_iter().find(|branch| {
            let known = branch.name.to_lowercase();
            known == wanted
                || known.starts_with(&format!("{wanted}/"))
                || wanted.starts_with(&format!("{known}/"))
        });
        match taken {
            Some(branch) => Err(Fault::new(
                "exists",
                format!("'{name}' collides with the branch '{}'", branch.name),
            )),
            None => Ok(()),
        }
    }

    fn create(&self, params: &Create) -> Result<Value, Fault> {
        let name = params.name.as_str();
        self.unused(name)?;
        let from = params.from.as_deref().unwrap_or("HEAD");
        let commit = self.commit(from)?;
        if params.switch {
            let current = params.current.as_deref().ok_or_else(|| {
                Fault::invalid("switch needs current, the branch list_branches reported")
            })?;
            self.ready(current)?;
        }
        self.write(&["branch", "--no-track", name, &commit])?;
        let mut result = json!({
            "repository": self.alias,
            "created": name,
            "commit": commit,
            "switched": false,
        });
        if params.switch {
            match self.checkout(name) {
                Ok(()) => result["switched"] = json!(true),
                Err(fault) => {
                    result["switch_error"] = json!(fault.message);
                }
            }
        }
        Ok(result)
    }

    /// Resolves `HEAD`, a branch or a commit id. Other revision syntax is refused.
    fn commit(&self, from: &str) -> Result<String, Fault> {
        let hex = from.len() >= 7 && from.bytes().all(|b| b.is_ascii_hexdigit());
        let candidates = if from == "HEAD" {
            vec!["HEAD".to_owned()]
        } else {
            let mut names = vec![format!("refs/heads/{from}"), format!("refs/remotes/{from}")];
            if hex {
                names.push(from.to_owned());
            }
            names
        };
        candidates
            .iter()
            .filter(|_| !from.contains(['^', '~', ':', '@', '{', ' ']) && !from.starts_with('-'))
            .find_map(|name| {
                let name = format!("{name}^{{commit}}");
                self.read(&[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    &name,
                ])
                .ok()
            })
            .map(|commit| commit.trim().to_owned())
            .ok_or_else(|| {
                Fault::new(
                    "not_found",
                    format!("'{from}' is not a branch or commit in {}", self.alias),
                )
            })
    }

    fn switch(&self, name: &str, current: &str) -> Result<Value, Fault> {
        let branch = self.branch(name)?;
        let state = self.ready(current)?;
        if state.current.as_deref() != Some(name) {
            if branch.worktree {
                return Err(refused(format!(
                    "'{name}' is checked out in another worktree"
                )));
            }
            self.checkout(name)?;
        }
        Ok(json!({
            "repository": self.alias,
            "previous": state.current,
            "current": name,
            "commit": branch.commit,
        }))
    }

    /// Checks that changing the working tree cannot disturb anything.
    fn ready(&self, current: &str) -> Result<State, Fault> {
        let state = self.state()?;
        let actual = state.current.as_deref().unwrap_or("HEAD");
        if actual != current {
            return Err(refused(format!(
                "'{actual}' is checked out now, not '{current}'; call list_branches again"
            )));
        }
        if let Some(what) = state.unfinished {
            return Err(refused(format!("a {what} is unfinished")));
        }
        if !state.clean() {
            return Err(Fault::new(
                "uncommitted_work",
                format!(
                    "{} has uncommitted work: {} staged, {} unstaged, {} untracked, {} conflicted. Ask the user what to do with it.",
                    self.alias, state.staged, state.unstaged, state.untracked, state.conflicted
                ),
            ));
        }
        Ok(state)
    }

    fn checkout(&self, name: &str) -> Result<(), Fault> {
        self.write(&[
            "switch",
            "--no-guess",
            "--no-overwrite-ignore",
            "--no-recurse-submodules",
            name,
        ])
        .map(|_| ())
    }

    fn rename(&self, name: &str, new_name: &str) -> Result<Value, Fault> {
        let branch = self.free(name)?;
        if let Some(upstream) = &branch.upstream {
            return Err(refused(format!(
                "'{name}' tracks '{upstream}', so renaming it would confuse others"
            )));
        }
        self.unused(new_name)?;
        self.write(&["branch", "-m", name, new_name])?;
        Ok(json!({
            "repository": self.alias,
            "renamed": name,
            "to": new_name,
            "commit": branch.commit,
        }))
    }

    fn delete(&self, name: &str, commit: &str) -> Result<Value, Fault> {
        let branch = self.free(name)?;
        if branch.commit != commit {
            return Err(refused(format!(
                "'{name}' has moved to {}; call list_branches again",
                branch.commit
            )));
        }
        if self
            .read(&["merge-base", "--is-ancestor", &branch.commit, "HEAD"])
            .is_err()
        {
            return Err(refused(format!(
                "'{name}' has commits that are not in the current branch"
            )));
        }
        // Unlike -D, -d checks again that nothing would be lost.
        self.write(&["branch", "-d", name])?;
        Ok(json!({
            "repository": self.alias,
            "deleted": name,
            "commit": branch.commit,
        }))
    }
}

fn protected(name: &str, default: Option<&str>) -> bool {
    let lower = name.to_lowercase();
    default == Some(name)
        || PROTECTED.contains(&lower.as_str())
        || lower.starts_with("release/")
        || lower.starts_with("hotfix/")
}

fn refused(message: String) -> Fault {
    Fault::new("refused", message)
}

/// Git does not accept the `\\?\` form that `canonicalize` returns.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}").into(),
        None => match text.strip_prefix(r"\\?\") {
            Some(local) => local.into(),
            None => path,
        },
    }
}

fn run(root: &Path, arguments: &[&str], write: bool) -> Result<String, Fault> {
    let failed = |what: &str| Fault::new("git_failed", what.to_owned());
    let mut command = Command::new("git");
    // Variables such as GIT_DIR would point Git at another repository.
    let inherited: BTreeSet<_> = std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| name.to_string_lossy().to_uppercase().starts_with("GIT_"))
        .collect();
    for name in inherited {
        command.env_remove(name);
    }
    command
        .arg("-C")
        .arg(root)
        // Hooks and monitors are programs, and an agent changing branches should not start them.
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(["-c", "core.quotePath=false", "-c", "color.ui=false"])
        .args(arguments)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|_| failed("Git could not be started; check that it is installed"))?;
    let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.by_ref().take(MAX_OUTPUT).read_to_end(&mut bytes);
                // Keeps Git from blocking on a full pipe.
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            }
            bytes
        })
    };
    let output = read(child.stdout.take().map(|pipe| Box::new(pipe) as _));
    let errors = read(child.stderr.take().map(|pipe| Box::new(pipe) as _));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            // Stopping a change halfway could leave a mixed working tree, so only reads time out.
            Ok(None) if !write && started.elapsed() > READ_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("Git took too long"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return Err(failed("Git stopped unexpectedly")),
        }
    };
    let output = output.join().unwrap_or_default();
    let errors = errors.join().unwrap_or_default();
    if output.len() as u64 >= MAX_OUTPUT {
        return Err(failed("the repository has too much to list"));
    }
    if !status.success() {
        let errors = String::from_utf8_lossy(&errors);
        let message: Vec<_> = errors.lines().take(12).collect();
        let message = message.join("\n");
        return Err(failed(match message.trim() {
            "" => "Git refused",
            message => message,
        }));
    }
    String::from_utf8(output).map_err(|_| failed("Git returned names that are not UTF-8"))
}
