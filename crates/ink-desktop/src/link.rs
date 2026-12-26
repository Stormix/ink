//! How other threads reach the window: queue a job, then wake it.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, OnceLock},
};

use rune::{Tx, Waker};

use crate::{settings::t, state::Ink};

const STOPPED: &str = "Ink stopped this after an internal error";

/// Turns a panic into an ordinary error, for work whose end the window waits for.
pub fn guard<T>(work: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| anyhow::bail!(STOPPED))
}

pub type Job = Box<dyn FnOnce(&mut Ink, &mut Tx) + Send>;

#[derive(Default)]
pub struct Link {
    waker: OnceLock<Waker>,
    jobs: Mutex<Vec<Job>>,
}

impl Link {
    pub fn connect(&self, waker: Waker) {
        self.waker.set(waker).ok();
    }

    pub fn wake(&self) {
        if let Some(wake) = self.waker.get() {
            wake();
        }
    }

    pub fn take(&self) -> Vec<Job> {
        std::mem::take(&mut self.jobs.lock().unwrap())
    }

    pub fn post(&self, job: Job) {
        self.jobs.lock().unwrap().push(job);
        self.wake();
    }

    /// Runs `work` on a background thread and `done` on the UI thread with its result.
    pub fn run<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Ink, T, &mut Tx) + Send + 'static,
    ) {
        let link = self.clone();
        std::thread::spawn(move || {
            let job: Job = match catch_unwind(AssertUnwindSafe(work)) {
                Ok(result) => Box::new(move |s, tx| done(s, result, tx)),
                Err(_) => Box::new(|s, _| s.fail(t("Something went wrong"), t(STOPPED))),
            };
            link.post(job);
        });
    }
}
