use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use rune_update::{model::Checksum, transport::copy_verified};

const MODEL: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx";
const SIZE: u64 = 4_574_861;
const SHA256: &str = "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8";
const DAMAGED: &str = "The model is damaged. Remove it and download it again.";
const STOPPED: &str = "Background removal stopped. Try again with a different image.";
const TIMEOUT: &str = "Background removal took too long. Try again.";
const PIXELS: usize = 320 * 320;

pub fn model() -> Result<PathBuf, String> {
    ink_owner::Library::default_root()
        .map(|root| root.join("models").join("u2netp.onnx"))
        .map_err(|error| error.to_string())
}

#[derive(Default)]
pub struct Cancel(pub Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

pub fn install(cancel: &AtomicBool) -> Result<(), String> {
    let path = model()?;
    let mut bytes = Vec::with_capacity(SIZE as usize);
    crate::appearance::fetch::file(MODEL, 0, Duration::from_secs(90), |chunk| {
        if cancel.load(Relaxed) {
            return Err(String::new());
        }
        if chunk.len() > SIZE as usize - bytes.len() {
            return Err("The download was larger than expected. Try again.".into());
        }
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    let sum = Checksum::from_hex_sha256(SHA256).map_err(|e| e.to_string())?;
    copy_verified(bytes.as_slice(), &mut std::io::sink(), SIZE, sum, |_, _| {})
        .map_err(|_| "The download is damaged. Try again.")?;
    if cancel.load(Relaxed) {
        return Err(String::new());
    }
    let temp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&temp, bytes)?;
        if !cancel.load(Relaxed) {
            fs::rename(&temp, &path)?;
        }
        Ok(())
    };
    let result = write();
    let _ = fs::remove_file(temp);
    result.map_err(|error| error.to_string())
}

pub fn infer(path: &Path, rgb: Vec<u8>, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    if rgb.len() != 3 * PIXELS || cancel.load(Relaxed) {
        return Err(STOPPED.into());
    }
    let name = format!("ink-image-worker{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(name);
    let mut command = Command::new(exe);
    command
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|_| "Ink couldn’t start the image worker. Reinstall Ink and try again.")?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    // Keep both blocking pipes off the thread that enforces cancellation and the deadline.
    thread::spawn(move || {
        let mut bytes = Vec::with_capacity(PIXELS);
        if input.write_all(&rgb).is_ok() {
            drop(input);
            if output
                .take(PIXELS as u64 + 1)
                .read_to_end(&mut bytes)
                .is_ok()
            {
                let _ = send.send(bytes);
            }
        }
    });
    let start = Instant::now();
    let result = loop {
        if cancel.load(Relaxed) {
            break Err(String::new());
        }
        if start.elapsed() >= Duration::from_secs(30) {
            break Err(TIMEOUT.into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                break receive
                    .recv_timeout(Duration::from_secs(1))
                    .ok()
                    .filter(|alpha| alpha.len() == PIXELS)
                    .ok_or_else(|| STOPPED.into());
            }
            Ok(Some(status)) => {
                break Err(match status.code() {
                    Some(2) => TIMEOUT,
                    Some(3) => DAMAGED,
                    _ => STOPPED,
                }
                .into());
            }
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(_) => break Err(STOPPED.into()),
        }
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
