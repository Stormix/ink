//! Gives the Windows executable its icon, name and version, and release builds their commit.

use std::{path::Path, process::Command};

use rune_update::win_install::resources::{Resources, embed};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(ink_hot_linked)");
    println!("cargo:rustc-check-cfg=cfg(ink_hot_view)");
    println!("cargo:rerun-if-changed=build.rs");
    let (commit, day) = commit().unwrap_or_default();
    println!("cargo:rustc-env=INK_COMMIT={commit}");
    println!("cargo:rustc-env=INK_COMMIT_DAY={day}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let resources = Resources::new(
        Path::new("assets/brand/ink.ico"),
        Path::new("assets/ink.manifest"),
        "ink.exe",
        env!("CARGO_PKG_VERSION"),
    )
    .names("Ink", "Ink", "");
    embed(&resources).expect("Ink's Windows resources are valid");
}

/// The commit a release was built from and its day. Other builds leave it out, so that a new
/// commit doesn't rebuild the editor.
fn commit() -> Option<(String, String)> {
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        return None;
    }
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        (out.status.success() && !text.trim().is_empty()).then(|| text.trim().to_owned())
    };
    // `HEAD` names the branch, and its log gets a line for each new commit.
    for file in ["HEAD", "logs/HEAD"] {
        let path = git(&["rev-parse", "--git-path", file])?;
        println!("cargo:rerun-if-changed={path}");
    }
    let line = git(&["log", "-1", "--format=%h %cs", "--abbrev=7"])?;
    let (commit, day) = line.split_once(' ')?;
    Some((commit.to_owned(), day.to_owned()))
}
