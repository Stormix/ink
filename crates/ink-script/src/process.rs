use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use crate::{Output, Request, ScriptError, TIME_LIMIT};

const MAX_OUTPUT: u64 = 64 * 1024 * 1024;
/// Time to start, read the document and check the result, on top of the script's own limit.
const GRACE: Duration = Duration::from_secs(10);

struct Worker(Child);

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn program() -> Result<PathBuf, ScriptError> {
    let name = format!("ink-script-worker{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .map(|path| path.with_file_name(&name))
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            ScriptError::new(format!(
                "{name} is missing. It belongs next to the program that runs scripts"
            ))
        })
}

pub fn run(mut request: Request) -> Result<Output, ScriptError> {
    // Scripts can use images but not read them. Validation still needs the file signature.
    for asset in request.document.assets.values_mut() {
        asset.data = asset.data.iter().copied().take(16).collect();
    }
    let input = serde_json::to_vec(&request).map_err(|e| ScriptError::new(e.to_string()))?;

    let failed = |error: std::io::Error| {
        ScriptError::new(format!("The script process could not run: {error}"))
    };
    let mut command = Command::new(program()?);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut worker = Worker(command.spawn().map_err(failed)?);
    let pipes = (worker.0.stdin.take(), worker.0.stdout.take());
    let (Some(mut stdin), Some(stdout)) = pipes else {
        return Err(ScriptError::new("The script process has no pipes"));
    };
    thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let (sender, receiver) = channel();
    thread::spawn(move || {
        let mut output = Vec::new();
        let read = stdout.take(MAX_OUTPUT).read_to_end(&mut output);
        let _ = sender.send(read.map(|_| output));
    });

    let output = receiver
        .recv_timeout(TIME_LIMIT + GRACE)
        .map_err(|_| ScriptError::new("The script did not stop in time, so Ink ended it"))?
        .map_err(failed)?;
    if output.is_empty() {
        return Err(ScriptError::new(
            "The script process stopped without a result. It may have run out of memory",
        ));
    }
    serde_json::from_slice::<Result<Output, ScriptError>>(&output)
        .map_err(|_| ScriptError::new("The script made more output than Ink accepts"))?
}
