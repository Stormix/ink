//! Cleans up dictated text on this computer: removes fillers and false starts, applies spoken
//! corrections, and writes numbers, units, addresses and code the way they are read.
//!
//! A port of the schema 3 cleanup tagger in Hex (MIT, https://github.com/anomalyco/hex at
//! dc93eb5d5ed7316f13b5bd486a74bc6b70589949), kept to what Parakeet's prose needs. It is more
//! careful with sizes, half-said numbers and lists of commands, which matter more here.

mod atoms;
mod bpe;
mod bundle;
mod cli;
mod clock;
mod compound;
mod config;
mod crf;
mod decode;
mod dev;
mod email;
mod itn;
mod model;
mod render;
mod safety;
mod tagger;
mod terms;
mod text;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use tagger::Tagger;

const BUDGET: Duration = Duration::from_secs(1);

pub struct Cleaner {
    jobs: Sender<Job>,
}

struct Job {
    text: String,
    terms: Vec<String>,
    deadline: Instant,
    reply: Sender<String>,
}

impl Cleaner {
    /// Returns at once. The model loads on its own thread.
    pub fn open(archive: PathBuf) -> Self {
        let (jobs, inbox) = mpsc::channel();
        // Without the thread the channel is closed, which reads as a model that isn't here.
        let _ = thread::Builder::new()
            .name("ink-cleanup".into())
            .spawn(move || serve(&archive, &inbox));
        Self { jobs }
    }

    /// None when the model isn't here, isn't loaded in time, is busy with an earlier text, or
    /// fails. Then the caller uses its word list.
    pub fn clean(&self, text: &str, terms: &[String]) -> Option<String> {
        let deadline = Instant::now() + BUDGET;
        if text.trim().is_empty() {
            return None;
        }
        let (reply, answer) = mpsc::channel();
        self.jobs
            .send(Job {
                text: text.to_owned(),
                terms: terms.to_vec(),
                deadline,
                reply,
            })
            .ok()?;
        answer
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    }
}

fn serve(archive: &Path, inbox: &Receiver<Job>) {
    let Some(tagger) = Tagger::load(archive) else {
        return;
    };
    for job in inbox {
        if let Some(text) = tagger.clean(&job.text, &job.terms, job.deadline) {
            let _ = job.reply.send(text);
        }
    }
}
