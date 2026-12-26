#![cfg(all(windows, debug_assertions, ink_hot_linked))]

use ink_backend as _;

include!("../desktop.rs");

pub const HOST: &str = env!("INK_HOT_BUILD");

pub fn main() {
    if std::env::args().any(|arg| arg == "--dev-session")
        && std::env::var_os("INK_HOT_SESSION").is_some()
    {
        run(live::view, live::setup);
    } else {
        run(chrome::view, setup);
    }
}

mod live {
    use std::{
        cell::RefCell,
        env, fs,
        os::windows::ffi::OsStrExt,
        path::{Path, PathBuf},
        sync::{Arc, Weak, mpsc},
        thread,
    };

    use rune::{
        Cx, El, Waker,
        hot::{
            self, HOT_DESCRIPTOR_SYMBOL, HOT_VIEW_SYMBOL, HotLibrary, HotViewSlot, HotViewTable,
            RUNE_DYLIB_ABI_HASH, ReloadOutcome,
        },
    };
    use windows_sys::Win32::{
        Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification,
            FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        System::Threading::{INFINITE, WaitForSingleObject},
    };

    use crate::{HOST, chrome, link::Link, state::Ink};

    thread_local! {
        static SLOT: RefCell<HotViewSlot<Ink>> = {
            let id = HOST.parse().expect("numeric host build");
            let initial = HotViewTable::new(id, id, chrome::view);
            // Rune's default hub tries to connect to a Dioxus dev server.
            RefCell::new(HotViewSlot::with_hub(RUNE_DYLIB_ABI_HASH, initial, Box::leak(Box::default())))
        };
    }

    pub fn setup(s: &mut Ink, waker: Waker) {
        crate::setup(s, waker);
        hot::ensure_dlopen_hooks();
        let link = Arc::downgrade(&s.link);
        let folder = PathBuf::from(env::var_os("INK_HOT_SESSION").unwrap());
        thread::spawn(move || watch(link, folder));
    }

    pub fn view(s: &Ink, cx: &mut Cx<Ink>) -> El {
        SLOT.with_borrow(|slot| slot.view(s, cx))
    }

    fn watch(link: Weak<Link>, folder: PathBuf) {
        let path: Vec<_> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the UTF-16 path is terminated and the worker owns the handle until close.
        let changes =
            unsafe { FindFirstChangeNotificationW(path.as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME) };
        if changes == INVALID_HANDLE_VALUE {
            eprintln!(
                "Ink could not watch the UI session: {}",
                std::io::Error::last_os_error()
            );
            return;
        }
        let mut seen = HOST.parse().expect("numeric host build");
        let manifest = folder.join("view.json");
        loop {
            if let Some(id) = requested(&manifest).filter(|id| *id > seen) {
                let Some(window) = link.upgrade() else { break };
                seen = id;
                apply(&folder, window, id);
            }
            // Arm the next notification before reading so a save during a load isn't lost.
            // SAFETY: only this thread waits on and rearms this open change notification.
            if unsafe {
                WaitForSingleObject(changes, INFINITE) != WAIT_OBJECT_0
                    || FindNextChangeNotification(changes) == 0
            } {
                eprintln!(
                    "Ink stopped watching the UI session: {}",
                    std::io::Error::last_os_error()
                );
                break;
            }
        }
        // SAFETY: the worker is done waiting and closes the notification exactly once.
        unsafe { FindCloseChangeNotification(changes) };
    }

    fn requested(path: &Path) -> Option<u64> {
        let id: String = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        id.parse().ok()
    }

    fn apply(folder: &Path, window: Arc<Link>, id: u64) {
        let library = load(id);
        let (send, receive) = mpsc::channel();
        window.post(Box::new(move |_, _| {
            SLOT.with_borrow_mut(|slot| {
                let error = library.and_then(|lib| replace(slot, lib)).err();
                let _ = send.send((slot.generation(), error));
            });
        }));
        drop(window);
        let Ok((applied, error)) = receive.recv() else {
            return;
        };
        if let Some(message) = &error {
            eprintln!("Ink could not load UI {id}: {message}");
        }
        let status = serde_json::json!({
            "View": id.to_string(),
            "Applied": applied.to_string(),
            "Error": error,
        });
        let path = folder.join("applied.json");
        let tmp = path.with_extension("tmp");
        if let Err(error) = fs::write(&tmp, status.to_string()).and_then(|_| fs::rename(tmp, path))
        {
            eprintln!("Ink could not report the UI version: {error}");
        }
    }

    fn load(id: u64) -> Result<HotLibrary, String> {
        let path = env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name(hot::shadow_filename(id));
        // SAFETY: the launcher publishes immutable numeric generations beside this private host.
        unsafe { HotLibrary::load_direct(&path, id) }.map_err(|e| e.to_string())
    }

    fn replace(slot: &mut HotViewSlot<Ink>, library: HotLibrary) -> Result<(), String> {
        // SAFETY: Rune checks the ABI and host build before calling the Rust entry point.
        // The slot pins each generation for the lifetime of any outstanding callbacks.
        let outcome =
            unsafe { slot.reload_library(library, HOT_DESCRIPTOR_SYMBOL, HOT_VIEW_SYMBOL) }
                .map_err(|e| e.to_string())?;
        match outcome {
            ReloadOutcome::InPlace { .. } => Ok(()),
            other => Err(format!("{other:?}")),
        }
    }
}
