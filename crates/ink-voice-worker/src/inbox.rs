use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use ink_voice::RATE;
use ink_voice::wire::{self, Command, Message};

/// Reads ahead, so the worker knows how far behind it is and notices when Ink has gone.
pub struct Inbox {
    messages: Receiver<Message>,
    ahead: Arc<Ahead>,
}

#[derive(Default)]
struct Ahead {
    samples: AtomicUsize,
    finished: AtomicBool,
}

impl Inbox {
    pub fn open() -> Self {
        let (sender, messages) = channel();
        let ahead = Arc::new(Ahead::default());
        let shared = Arc::clone(&ahead);
        thread::spawn(move || {
            let mut stdin = io::stdin().lock();
            while let Ok(Some(message)) = wire::receive(&mut stdin) {
                match &message {
                    Message::Audio(samples) => {
                        shared.samples.fetch_add(samples.len(), Relaxed);
                    }
                    Message::Command(Command::Finish) => shared.finished.store(true, Relaxed),
                    Message::Command(_) => {}
                }
                if sender.send(message).is_err() {
                    break;
                }
            }
            crate::quit();
        });
        Self { messages, ahead }
    }

    pub fn next(&self) -> Message {
        let Ok(message) = self.messages.recv() else {
            crate::quit();
        };
        match &message {
            Message::Audio(samples) => {
                self.ahead.samples.fetch_sub(samples.len(), Relaxed);
            }
            Message::Command(Command::Finish) => self.ahead.finished.store(false, Relaxed),
            Message::Command(_) => {}
        }
        message
    }

    /// Samples that have arrived but were not looked at yet.
    pub fn waiting(&self) -> usize {
        self.ahead.samples.load(Relaxed)
    }

    /// Whether following along is slower than going through the recording in passages, which takes
    /// about a fifth of the work.
    pub fn is_behind(&self, heard: usize) -> bool {
        let waiting = self.waiting();
        waiting > 10 * RATE || (self.ahead.finished.load(Relaxed) && waiting * 5 > heard + waiting)
    }
}
