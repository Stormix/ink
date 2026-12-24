//! Ink's Windows installer. See `docs/installer.md`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod art;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod location;
#[cfg(windows)]
mod payload;
#[cfg(windows)]
mod product;
#[cfg(windows)]
mod receipt;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod remove;
#[cfg(windows)]
mod running;
#[cfg(windows)]
mod start;
#[cfg(windows)]
mod swap;
#[cfg(windows)]
mod task;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod words;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    start::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Ink's installer is for Windows. On macOS, use the disk image.");
    std::process::exit(1);
}
