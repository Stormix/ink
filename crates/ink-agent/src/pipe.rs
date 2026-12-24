//! Connections that only the current user can make: named pipes on Windows, Unix domain sockets on
//! macOS. Neither is reachable from another computer.

use anyhow::{Context, Result, ensure};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

pub use platform::{Incoming, Listener, connect, list};

/// The part of a pipe name shared by every owner in one logical group.
pub fn prefix(logical: &str) -> Result<String> {
    ensure!(
        !logical.is_empty()
            && logical.len() <= 32
            && logical
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "pipe name must be 1 to 32 letters, digits, '-' or '_'"
    );
    let scope = platform::scope().context("could not read the current user")?;
    Ok(format!("{scope}{logical}."))
}

pub fn unique(logical: &str) -> Result<String> {
    platform::address(&prefix(logical)?).context("could not name the agent pipe")
}
