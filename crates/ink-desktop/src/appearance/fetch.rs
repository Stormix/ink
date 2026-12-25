//! Downloads images the user asked for, and Ink's own updates.

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use crate::settings::tf;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

use platform::{Address, download};

pub const LIMIT: usize = 32 * 1024 * 1024;

const IMAGES: &[&str] = &["image/png", "image/jpeg", "image/webp"];
/// Enough bytes to recognize every supported format.
const SIGNATURE: usize = 12;

const STEP: Duration = Duration::from_secs(10);
const TOTAL: Duration = Duration::from_secs(30);
const REDIRECTS: u32 = 5;

const SLOW: &str = "The server took too long to answer";
const ADDRESS: &str = "Enter a full web address that starts with https:// or http://";
const UNKNOWN: &str = "That website couldn’t be found";
const UNREACHABLE: &str = "The server couldn’t be reached";
const REDIRECTED: &str = "That address redirects too many times or to an unsafe address";
const INSECURE: &str = "A secure connection to that website couldn’t be made";
const NOT_IMAGE: &str = "That address is not a PNG, JPEG or WebP image";

/// Blocking. Runs on a background thread, only after the user asked for this address.
pub fn image(url: &str) -> Result<Vec<u8>, String> {
    let address = Address::parse(url)?;
    let deadline = Instant::now() + TOTAL;
    let (send, receive) = mpsc::channel();
    // A synchronous WinHTTP request cannot be closed from another thread, so a stalled download is
    // left to reach its own limits.
    thread::Builder::new()
        .name("image download".into())
        .spawn(move || {
            let mut body = Vec::new();
            let result = download(&address, IMAGES, deadline, &mut |bytes| {
                body.extend_from_slice(bytes);
                if body.len() > LIMIT {
                    return Err(too_large());
                }
                if body.len() >= SIGNATURE && !is_image(&body) {
                    return Err(NOT_IMAGE.into());
                }
                Ok(())
            });
            let result = result.and_then(|()| match is_image(&body) {
                true => Ok(body),
                false => Err(NOT_IMAGE.into()),
            });
            send.send(result).ok()
        })
        .map_err(|error| error.to_string())?;
    match receive.recv_timeout(TOTAL) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(SLOW.into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("The download stopped early".into()),
    }
}

/// Update callers enforce the signed size or the manifest limit as bytes arrive.
pub fn file(
    url: &str,
    time: Duration,
    mut take: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let address = Address::parse(url)?;
    #[cfg(target_os = "macos")]
    return macos::file(&address, time, &mut take);
    #[cfg(windows)]
    download(&address, &["*/*"], Instant::now() + time, &mut take)
}

fn too_large() -> String {
    tf(
        "That image is larger than {0} MB",
        &[&(LIMIT / 1024 / 1024).to_string()],
    )
}

fn is_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()))
}
