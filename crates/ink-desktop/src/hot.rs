#![cfg(all(windows, debug_assertions, ink_hot_linked))]

use ink_runtime::*;
use rune::hot::{HotAbiDescriptor, HotViewTable, RUNE_DYLIB_ABI_HASH};

// Only view code is rebuilt here. The runtime owns the document, input state and Rune.
pub mod chrome;
pub mod icons;
pub mod inspector;
pub mod layers;
pub mod overlay;
pub mod tabs_pages;
pub mod widgets;

pub mod settings {
    pub use ink_runtime::settings::*;

    // rustfmt resolves these under hot/, where they do not exist. The editor's module tree formats them.
    #[rustfmt::skip]
    pub mod glyphs;
    #[rustfmt::skip]
    pub mod toolbar;
    pub use glyphs::{COMPACT, DOWN, EXPAND, SEARCH, UP};
}

fn build() -> u64 {
    HOST.parse().expect("numeric host build")
}

fn generation() -> u64 {
    env!("INK_HOT_VIEW")
        .parse()
        .expect("numeric view generation")
}

#[unsafe(no_mangle)]
pub extern "C" fn rune_hot_abi_descriptor() -> HotAbiDescriptor {
    HotAbiDescriptor::export(|| HotAbiDescriptor::new(RUNE_DYLIB_ABI_HASH, build(), generation()))
}

#[unsafe(no_mangle)]
pub fn rune_hot_view_table() -> HotViewTable<state::Ink> {
    HotViewTable::new(build(), generation(), chrome::view)
}
