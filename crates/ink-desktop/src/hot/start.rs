fn main() {
    #[cfg(all(windows, debug_assertions, ink_hot_linked))]
    ink_runtime::main();
    #[cfg(not(all(windows, debug_assertions, ink_hot_linked)))]
    eprintln!(r"Start the Windows hot reload host with .\dev.ps1 -Scope Hot");
}
