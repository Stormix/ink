use std::fs::{File, OpenOptions};
use std::io::{self, PipeReader, PipeWriter};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Child, Command};

use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// Hands the browser its ends of the pipes and a place for temporary files.
pub fn prepare(
    command: &mut Command,
    commands: &PipeReader,
    answers: &PipeWriter,
    profile: &Path,
) -> io::Result<()> {
    inherit(commands)?;
    inherit(answers)?;
    let temporary = profile.join("Temp");
    std::fs::create_dir(&temporary)?;
    command
        .arg(format!(
            "--remote-debugging-io-pipes={},{}",
            commands.as_raw_handle() as usize,
            answers.as_raw_handle() as usize
        ))
        // Whatever the browser leaves behind is deleted with the profile.
        .env("TEMP", &temporary)
        .env("TMP", &temporary);
    Ok(())
}

fn inherit(pipe: &impl AsRawHandle) -> io::Result<()> {
    // SAFETY: the handle is open for as long as `pipe` is borrowed.
    let set = unsafe {
        SetHandleInformation(
            pipe.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Closing it ends every process in it. Windows also does that when this process dies.
pub struct Job {
    _handle: OwnedHandle,
}

impl Job {
    /// Ties the browser to this process, so it cannot outlive a bridge that is killed.
    pub fn contain(child: &Child) -> io::Result<Self> {
        // SAFETY: the job handle is checked and then owned, the limits match the class and size
        // passed with them, and the child's handle is open while it is borrowed.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { _handle: job })
        }
    }
}

/// Nobody else can open the file until it is closed.
pub fn create_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(path)
}

pub fn take_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).share_mode(0).open(path)
}

/// The temporary folder is already private to the user.
pub fn create_private(folder: &Path) -> io::Result<()> {
    std::fs::create_dir(folder)
}
