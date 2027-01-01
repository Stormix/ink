use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};

use crate::Connection;

pub(super) struct Process {
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    #[cfg(target_os = "macos")]
    group: i32,
    child: Child,
    output: BufReader<ChildStdout>,
    line: Vec<u8>,
    /// Values to take out of what the program prints.
    hidden: Vec<String>,
}

impl Process {
    pub fn start(
        executable: &str,
        args: &[String],
        cwd: &Path,
        grant: Option<String>,
    ) -> Result<Self> {
        Self::start_with(executable, args, cwd, grant, &Connection::default())
    }

    pub fn start_with(
        executable: &str,
        args: &[String],
        cwd: &Path,
        grant: Option<String>,
        connection: &Connection,
    ) -> Result<Self> {
        let mut hidden = connection.secrets();
        hidden.extend(grant);
        let mut command = Command::new(executable);
        command
            .args(args)
            .envs(connection.env.iter().map(|(name, value)| (name, value)))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(target_os = "macos")]
        command.process_group(0);
        let mut child = command.spawn()?;
        Ok(Self {
            #[cfg(windows)]
            _job: contain(&child)?,
            #[cfg(target_os = "macos")]
            group: child.id().context("Missing process id")? as i32,
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            line: Vec::new(),
            hidden,
        })
    }

    pub async fn write(&mut self, data: &[u8]) -> Result<()> {
        let input = self.child.stdin.as_mut().context("Provider input closed")?;
        input
            .write_all(data)
            .await
            .context("Couldn’t send the message. Check the provider and try again.")?;
        input.flush().await?;
        Ok(())
    }

    pub async fn write_json(&mut self, value: &Value) -> Result<()> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        self.write(&line).await
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn close_input(&mut self) {
        self.child.stdin.take();
    }

    pub async fn read_json(&mut self) -> Result<Option<Value>> {
        self.read_json_with_replay(0).await
    }

    pub async fn read_json_with_replay(&mut self, replay_bytes: usize) -> Result<Option<Value>> {
        let limit = 16 * 1024 * 1024 + replay_bytes;
        loop {
            // ACP can interrupt a read to send a prompt. Keep partial frames across that wait.
            let mut reader = (&mut self.output).take((limit - self.line.len()) as u64);
            let size = reader.read_until(b'\n', &mut self.line).await?;
            ensure!(
                self.line.len() < limit,
                "Provider response exceeded {limit} bytes."
            );
            if self.line.iter().all(u8::is_ascii_whitespace) {
                self.line.clear();
                if size == 0 {
                    return Ok(None);
                }
                continue;
            }
            // Providers can echo the adapter configuration, a bare grant or a login in tool results.
            let frame = std::str::from_utf8(&self.line).context("Invalid provider response.")?;
            let mut frame = std::borrow::Cow::Borrowed(frame);
            for value in &self.hidden {
                if frame.contains(value) {
                    frame = frame.replace(value, "[omitted]").into();
                }
            }
            let event = serde_json::from_str(&frame)
                .context("Unexpected provider output. Check the provider type and version.")?;
            self.line.clear();
            return Ok(Some(event));
        }
    }

    pub async fn finish(&mut self) -> Result<()> {
        let status = self.child.wait().await?;
        ensure!(
            status.success(),
            "Provider stopped ({status}). Check the model, CLI version and sign-in."
        );
        Ok(())
    }
}

// A provider can launch its own adapter. Stop that process with its parent.
#[cfg(target_os = "macos")]
impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: this is the private process group created by process_group(0).
        unsafe {
            libc::killpg(self.group, libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
fn contain(child: &Child) -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    // SAFETY: the owned job outlives assignment, the process is borrowed for this call,
    // and both the buffer size and structure match the information class.
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(handle);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(job.as_raw_handle(), child.raw_handle().unwrap()) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(job)
    }
}
