//! Gives setup its icon, name and version, and keeps it from loading libraries out of Downloads.

use std::path::Path;

use rune_update::win_install::resources::{Resources, embed};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let resources = Resources::new(
        Path::new("../ink-desktop/assets/brand/ink.ico"),
        Path::new("assets/setup.manifest"),
        "ink-setup.exe",
        env!("CARGO_PKG_VERSION"),
    )
    .names("Ink Setup", "Ink", "");
    embed(&resources).expect("setup's Windows resources are valid");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // LOAD_LIBRARY_SEARCH_SYSTEM32
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}
