#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

include!("desktop.rs");

fn main() {
    run(chrome::view, setup);
}
