//! Runs ffmpeg, which Ink uses when it is installed and never downloads.

use super::{FilmError, Guard, scratch::too_large};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const LOOK: Duration = Duration::from_millis(40);
/// Of what ffmpeg says about an error.
const MOST_WORDS: usize = 16 * 1024;
/// How long an answer about where ffmpeg is stays good, so that installing it is noticed.
const KNOWN: Duration = Duration::from_secs(5);

/// Where ffmpeg is: `INK_FFMPEG`, next to Ink, or on the `PATH`.
pub fn ffmpeg() -> Option<PathBuf> {
    static FOUND: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, path)) = &*found
        && at.elapsed() < KNOWN
    {
        return path.clone();
    }
    let path = find();
    *found = Some((Instant::now(), path.clone()));
    path
}

fn find() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("INK_FFMPEG").filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path)).filter(|path| path.is_file());
    }
    let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    let own = std::env::current_exe().ok();
    let own = own.and_then(|path| Some(path.parent()?.to_owned()));
    let path = std::env::var_os("PATH").unwrap_or_default();
    // A relative entry would run whatever is in the current folder.
    let folders = own.into_iter().chain(std::env::split_paths(&path));
    let mut files = folders
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(&name));
    files.find(|path| path.is_file())
}

pub(super) fn command(tool: &Path) -> Command {
    let mut command = Command::new(tool);
    command
        .args(["-hide_banner", "-nostats", "-loglevel", "error"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// A running ffmpeg. It is stopped when the export is cancelled or takes too long, also while
/// something waits for it, and when this is dropped.
pub(super) struct Process {
    child: Arc<Mutex<Child>>,
    guard: Guard,
    done: Arc<AtomicBool>,
    outgrew: Arc<AtomicBool>,
    most: u64,
    watcher: Option<JoinHandle<()>>,
    words: Option<JoinHandle<String>>,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
}

impl Process {
    /// `output` is a file that must stay under a number of bytes.
    pub fn start(
        mut command: Command,
        guard: &Guard,
        output: Option<(PathBuf, u64)>,
    ) -> Result<Self, FilmError> {
        let mut child = command
            .spawn()
            .map_err(|error| format!("ffmpeg could not start: {error}"))?;
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let stderr = child.stderr.take();
        let words = thread::spawn(move || stderr.map(last_words).unwrap_or_default());
        let child = Arc::new(Mutex::new(child));
        let done = Arc::new(AtomicBool::new(false));
        let outgrew = Arc::new(AtomicBool::new(false));
        let most = output.as_ref().map_or(0, |(_, most)| *most);
        let watcher = {
            let (child, guard) = (child.clone(), guard.clone());
            let (done, outgrew) = (done.clone(), outgrew.clone());
            thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let is_large = output.as_ref().is_some_and(|(path, most)| {
                        std::fs::metadata(path).is_ok_and(|about| about.len() > *most)
                    });
                    outgrew.fetch_or(is_large, Ordering::Relaxed);
                    if is_large || guard.check().is_err() {
                        let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
                        child.kill().ok();
                        return;
                    }
                    thread::sleep(LOOK);
                }
            })
        };
        Ok(Self {
            child,
            guard: guard.clone(),
            done,
            outgrew,
            most,
            watcher: Some(watcher),
            words: Some(words),
            stdin,
            stdout,
        })
    }

    /// Waits for the end, and tells what went wrong if something did.
    pub fn finish(mut self) -> Result<(), FilmError> {
        self.stdin = None;
        self.stdout = None;
        let status = loop {
            let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
            let status = child
                .try_wait()
                .map_err(|error| format!("ffmpeg could not finish: {error}"))?;
            drop(child);
            match status {
                Some(status) => break status,
                None => thread::sleep(LOOK / 4),
            }
        };
        self.guard.check()?;
        if self.outgrew.load(Ordering::Relaxed) {
            return Err(too_large(self.most));
        }
        if status.success() {
            return Ok(());
        }
        let words = self.words.take().and_then(|words| words.join().ok());
        let words = words.unwrap_or_default();
        let lines: Vec<_> = words
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let last = lines[lines.len().saturating_sub(3)..].join("; ");
        Err(FilmError::Failed(if last.is_empty() {
            format!("ffmpeg stopped without a reason ({status})")
        } else {
            format!("ffmpeg could not make the file: {last}")
        }))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        // A program that is only a link to the real one leaves that one waiting for these.
        self.stdin = None;
        self.stdout = None;
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(child.try_wait(), Ok(Some(_))) {
            child.kill().ok();
            child.wait().ok();
        }
        drop(child);
        if let Some(watcher) = self.watcher.take() {
            watcher.join().ok();
        }
    }
}

/// Reads all of it, so that ffmpeg never waits, and keeps the end.
fn last_words(mut from: impl Read) -> String {
    let mut kept = Vec::new();
    let mut part = [0; 4096];
    while let Ok(count @ 1..) = from.read(&mut part) {
        kept.extend_from_slice(&part[..count]);
        if kept.len() > MOST_WORDS * 2 {
            kept.drain(..kept.len() - MOST_WORDS);
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}
