//! What a running install or removal shares with the window.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use rune::Waker;

use crate::{running::Busy, words::t};

/// Why setup stopped. Unless it says otherwise, everything it had done is undone by then.
#[derive(Clone, Debug)]
pub enum Stop {
    Cancelled,
    Busy(Busy),
    /// Ink can’t go in the chosen folder.
    Folder(&'static str),
    /// Ink is gone, but not everything that was to go with it.
    Leftover(String),
    Failed(String),
}

impl From<String> for Stop {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub file: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Default)]
struct Shared {
    progress: Mutex<Progress>,
    result: Mutex<Option<Result<Option<PathBuf>, Stop>>>,
    cancelled: AtomicBool,
    waker: OnceLock<Waker>,
}

#[derive(Clone, Default)]
pub struct Task(Arc<Shared>);

impl Task {
    /// Runs `work`, which returns the folder Ink is in, on its own thread and wakes the window as it goes.
    pub fn start(
        waker: Waker,
        work: impl FnOnce(&Task) -> Result<Option<PathBuf>, Stop> + Send + 'static,
    ) -> Self {
        let task = Self::default();
        task.0.waker.set(waker).ok();
        let shared = task.clone();
        std::thread::spawn(move || {
            let run = std::panic::AssertUnwindSafe(|| work(&shared));
            let result = std::panic::catch_unwind(run).unwrap_or_else(|_| {
                Err(Stop::Failed(
                    t("Setup stopped after an internal error.").into(),
                ))
            });
            *shared.0.result.lock().unwrap() = Some(result);
            shared.wake();
        });
        task
    }

    fn wake(&self) {
        if let Some(wake) = self.0.waker.get() {
            wake();
        }
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Relaxed)
    }

    pub fn check(&self) -> Result<(), Stop> {
        if self.is_cancelled() {
            Err(Stop::Cancelled)
        } else {
            Ok(())
        }
    }

    pub fn report(&self, edit: impl FnOnce(&mut Progress)) {
        edit(&mut self.0.progress.lock().unwrap());
        self.wake();
    }

    pub fn progress(&self) -> Progress {
        self.0.progress.lock().unwrap().clone()
    }

    pub fn take_result(&self) -> Option<Result<Option<PathBuf>, Stop>> {
        self.0.result.lock().unwrap().take()
    }
}
