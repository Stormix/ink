use std::fs::{DirBuilder, File};
use std::io::{self, PipeReader, PipeWriter};
use std::os::fd::AsRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Chromium reads commands from this descriptor and answers on the next one.
const COMMANDS: i32 = 3;
const ANSWERS: i32 = 4;

/// Hands the browser its ends of the pipes and starts its own process group.
pub fn prepare(
    command: &mut Command,
    commands: &PipeReader,
    answers: &PipeWriter,
    _: &Path,
) -> io::Result<()> {
    let (commands, answers) = (commands.as_raw_fd(), answers.as_raw_fd());
    command
        // Keeps the browser out of the user's keychain, and from asking to use it.
        .arg("--use-mock-keychain")
        .process_group(0);
    // SAFETY: the closure makes only async-signal-safe calls and does not allocate.
    unsafe {
        command.pre_exec(move || {
            // Copied first, because either pipe may already have one of the two numbers.
            let commands = check(libc::fcntl(commands, libc::F_DUPFD_CLOEXEC, ANSWERS + 1))?;
            let answers = check(libc::fcntl(answers, libc::F_DUPFD_CLOEXEC, ANSWERS + 1))?;
            check(libc::dup2(commands, COMMANDS))?;
            check(libc::dup2(answers, ANSWERS))?;
            Ok(())
        });
    }
    Ok(())
}

fn check(result: i32) -> io::Result<i32> {
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(result)
}

/// A shell in the browser's process group. It waits for its input to close, which also happens when
/// this process dies, and then ends the group.
pub struct Job(Child);

impl Job {
    /// Ties the browser to this process, so it cannot outlive a bridge that is killed.
    pub fn contain(child: &Child) -> io::Result<Self> {
        Command::new("/bin/sh")
            .args(["-c", "read -r _; kill -KILL 0"])
            .process_group(child.id() as i32)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Self)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // Waiting closes the shell's input first.
        let _ = self.0.wait();
    }
}

/// The lock ends when the file is closed.
pub fn create_lock(path: &Path) -> io::Result<File> {
    let file = File::create_new(path)?;
    file.try_lock()?;
    Ok(file)
}

pub fn take_lock(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    file.try_lock()?;
    Ok(file)
}

/// Without this, others could look inside when TMPDIR is a shared folder.
pub fn create_private(folder: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(folder)
}
