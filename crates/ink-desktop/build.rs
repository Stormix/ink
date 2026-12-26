//! Gives the Windows executable its icon, name and version.

use std::path::Path;

use rune_update::win_install::resources::{Resources, embed};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(ink_hot_linked)");
    println!("cargo:rustc-check-cfg=cfg(ink_hot_view)");
    println!("cargo:rerun-if-changed=build.rs");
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
