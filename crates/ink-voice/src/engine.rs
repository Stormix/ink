//! Runs `ink-voice-worker` and keeps the recording until its text has arrived, so a crash, a hang
//! or a failed graphics driver costs time and never words.

use std::io;
use std::path::PathBuf;
use std::process::{Child, Command as Process, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::RATE;
use crate::wire::{self, Command, Message, Reply, Style};

/// How long the worker may stay silent with work to do.
const STALL: Duration = Duration::from_secs(120);
/// How long an unused model stays in memory.
const IDLE: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug)]
pub struct Files {
    pub model: PathBuf,
    /// Tells speech from silence. Dictation still works without it.
    pub silence: PathBuf,
    /// Tells what to leave out of the text. Without it only a list of fillers goes.
    pub cleanup: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// This processor is too old for the engine.
    Processor,
    Failed(String),
}

type Outcome = Result<String, Problem>;

enum Event {
    Prepare,
    Begin { id: u64, style: Style },
    Audio { id: u64, samples: Vec<i16> },
    Finish { id: u64 },
    Retry,
    Cancel,
    Reply { worker: u64, reply: Option<Reply> },
    Stop,
}

/// Holds at most one recording. Dropping it ends the worker.
pub struct Engine {
    events: Sender<Event>,
    outcome: Arc<Mutex<Option<(u64, Outcome)>>>,
    /// The recording that results may belong to.
    id: u64,
}

/// Feeds one recording. Sound that arrives after the recording has ended is ignored.
#[derive(Clone)]
pub struct Microphone {
    events: Sender<Event>,
    id: u64,
}

impl Microphone {
    /// Takes 16 kHz mono sound. Never blocks, so an audio callback can call it.
    pub fn push(&self, samples: &[f32]) {
        let samples = samples
            .iter()
            .map(|s| (s.clamp(-1., 1.) * f32::from(i16::MAX)) as i16)
            .collect();
        let _ = self.events.send(Event::Audio {
            id: self.id,
            samples,
        });
    }

    /// Ends the recording once its last sound is in. The same as [`Engine::finish`].
    pub fn finish(&self) {
        let _ = self.events.send(Event::Finish { id: self.id });
    }
}

impl Engine {
    /// `wake` runs on another thread whenever [`Engine::take`] has something.
    pub fn new(files: Files, wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (events, inbox) = channel();
        let outcome = Arc::default();
        let supervisor = Supervisor {
            files,
            events: events.clone(),
            outcome: Arc::clone(&outcome),
            wake: Box::new(wake),
            gpu: cfg!(target_os = "macos"),
            worker: None,
            started: 0,
            recording: None,
            used: Instant::now(),
        };
        thread::Builder::new()
            .name("ink-voice".into())
            .spawn(move || supervisor.run(&inbox))?;
        Ok(Self {
            events,
            outcome,
            id: 0,
        })
    }

    /// Loads the model ahead of a recording that is likely to start.
    pub fn prepare(&self) {
        self.tell(Event::Prepare);
    }

    /// Starts a recording at once, also while the model loads. Replaces any earlier one.
    pub fn begin(&mut self, style: Style) -> Microphone {
        self.cancel();
        self.tell(Event::Begin { id: self.id, style });
        Microphone {
            events: self.events.clone(),
            id: self.id,
        }
    }

    /// Ends the recording. Its text or a problem follows from [`Engine::take`], unless a problem
    /// already ended it.
    pub fn finish(&self) {
        self.tell(Event::Finish { id: self.id });
    }

    /// Transcribes the same sound again after a problem.
    pub fn retry(&self) {
        *self.outcome.lock().unwrap() = None;
        self.tell(Event::Retry);
    }

    /// Discards the recording, whatever stage it is in.
    pub fn cancel(&mut self) {
        self.id += 1;
        self.tell(Event::Cancel);
    }

    /// The text of the recording, empty when nobody spoke, or what went wrong. After a problem the
    /// recording stays until [`Engine::retry`] or [`Engine::cancel`].
    pub fn take(&self) -> Option<Outcome> {
        let (id, outcome) = self.outcome.lock().unwrap().take()?;
        (id == self.id).then_some(outcome)
    }

    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.tell(Event::Stop);
    }
}

struct Recording {
    id: u64,
    style: Style,
    samples: Vec<i16>,
    finished: bool,
    failed: bool,
}

struct Supervisor {
    files: Files,
    events: Sender<Event>,
    outcome: Arc<Mutex<Option<(u64, Outcome)>>>,
    wake: Box<dyn Fn() + Send>,
    /// Off for good after the first failure that used it.
    gpu: bool,
    worker: Option<Worker>,
    started: u64,
    recording: Option<Recording>,
    used: Instant,
}

impl Supervisor {
    fn run(mut self, inbox: &Receiver<Event>) {
        loop {
            let busy = self.worker.as_ref().is_some_and(|w| w.waiting > 0);
            let due = match &self.worker {
                Some(worker) if busy => worker.heard + STALL,
                _ => self.used + IDLE,
            };
            match inbox.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) if busy => {
                    self.fail(Problem::Failed(
                        "The speech engine stopped responding".into(),
                    ));
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.used = Instant::now();
                    if self.recording.as_ref().is_none_or(|r| r.failed) {
                        self.worker = None;
                    }
                }
            }
        }
    }

    fn handle(&mut self, event: Event) {
        if !matches!(event, Event::Reply { .. }) {
            self.used = Instant::now();
        }
        match event {
            Event::Prepare => self.load(),
            Event::Begin { id, style } => {
                self.recording = Some(Recording {
                    id,
                    style,
                    samples: Vec::new(),
                    finished: false,
                    failed: false,
                });
                self.replay();
            }
            Event::Audio { id, samples } => {
                let Some(recording) = &mut self.recording else {
                    return;
                };
                if recording.id != id || recording.finished {
                    return;
                }
                recording.samples.extend_from_slice(&samples);
                if let Some(worker) = &mut self.worker
                    && !recording.failed
                {
                    worker.send(Message::Audio(samples));
                }
            }
            Event::Finish { id } => {
                let Some(recording) = self.recording.as_mut().filter(|r| r.id == id) else {
                    return;
                };
                let live = !recording.finished && !recording.failed;
                recording.finished = true;
                if let Some(worker) = &mut self.worker
                    && live
                {
                    worker.send(Message::Command(Command::Finish));
                }
            }
            Event::Retry => {
                if let Some(recording) = &mut self.recording
                    && recording.failed
                {
                    recording.failed = false;
                    self.replay();
                }
            }
            Event::Cancel => {
                // A native call cannot be interrupted, but its process can end.
                if self.recording.take().is_some_and(|r| !r.failed) {
                    self.worker = None;
                }
            }
            Event::Reply { worker, reply } => self.answer(worker, reply),
            Event::Stop => {}
        }
    }

    fn answer(&mut self, from: u64, reply: Option<Reply>) {
        let Some(worker) = self.worker.as_mut().filter(|worker| worker.id == from) else {
            return;
        };
        worker.heard = Instant::now();
        match reply {
            Some(Reply::Working) => {}
            Some(Reply::Done) => worker.waiting = worker.waiting.saturating_sub(1),
            Some(Reply::Text(text)) => {
                worker.waiting = 0;
                self.used = Instant::now();
                if let Some(recording) = self.recording.take() {
                    self.publish(recording.id, Ok(text));
                }
            }
            Some(Reply::Unsupported) => self.give_up(Problem::Processor),
            Some(Reply::Failed(message)) => self.fail(Problem::Failed(message)),
            None => self.fail(Problem::Failed("The speech engine stopped".into())),
        }
    }

    fn load(&mut self) {
        if self.worker.is_some() {
            return;
        }
        // The worker would report this too, and it would count against the graphics driver.
        if !self.files.model.is_file() {
            self.give_up(Problem::Failed("The speech model is missing".into()));
            return;
        }
        self.started += 1;
        match Worker::start(self.started, self.events.clone()) {
            Ok(mut worker) => {
                worker.send(Message::Command(Command::Load {
                    model: self.files.model.clone(),
                    silence: self.files.silence.clone(),
                    cleanup: self.files.cleanup.clone(),
                    gpu: self.gpu,
                }));
                self.worker = Some(worker);
            }
            Err(error) => self.give_up(Problem::Failed(error.to_string())),
        }
    }

    /// Tells the worker everything about the recording so far.
    fn replay(&mut self) {
        self.load();
        let (Some(recording), Some(worker)) = (&self.recording, &mut self.worker) else {
            return;
        };
        worker.send(Message::Command(Command::Begin(recording.style.clone())));
        for part in recording.samples.chunks(RATE) {
            worker.send(Message::Audio(part.to_vec()));
        }
        if recording.finished {
            worker.send(Message::Command(Command::Finish));
        }
    }

    fn fail(&mut self, problem: Problem) {
        if self.gpu {
            self.gpu = false;
            self.worker = None;
            if self.recording.is_some() {
                self.replay();
            }
        } else {
            self.give_up(problem);
        }
    }

    fn give_up(&mut self, problem: Problem) {
        self.worker = None;
        if let Some(recording) = &mut self.recording {
            recording.failed = true;
            let id = recording.id;
            self.publish(id, Err(problem));
        }
    }

    fn publish(&self, id: u64, outcome: Outcome) {
        *self.outcome.lock().unwrap() = Some((id, outcome));
        (self.wake)();
    }
}

struct Worker {
    id: u64,
    child: Option<Child>,
    input: Sender<Message>,
    /// Messages without their reply.
    waiting: usize,
    heard: Instant,
}

impl Worker {
    fn start(id: u64, events: Sender<Event>) -> io::Result<Self> {
        let name = format!("ink-voice-worker{}", std::env::consts::EXE_SUFFIX);
        let path = std::env::current_exe()?.with_file_name(&name);
        if !path.is_file() {
            return Err(io::Error::other(format!(
                "{name} is missing. It belongs next to the program that records"
            )));
        }
        let mut command = Process::new(path);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let (input, outbox) = channel();
        // Writing blocks while the worker is busy, and must not hold up a cancel.
        thread::spawn(move || {
            for message in outbox {
                if wire::send(&mut stdin, &message).is_err() {
                    return;
                }
            }
        });
        thread::spawn(move || {
            loop {
                let reply = wire::receive_reply(&mut stdout).unwrap_or_default();
                let ended = reply.is_none();
                if events.send(Event::Reply { worker: id, reply }).is_err() || ended {
                    return;
                }
            }
        });
        Ok(Self {
            id,
            child: Some(child),
            input,
            waiting: 0,
            heard: Instant::now(),
        })
    }

    fn send(&mut self, message: Message) {
        if self.waiting == 0 {
            self.heard = Instant::now();
        }
        self.waiting += 1;
        // A worker that has ended also reports that through its closed output.
        let _ = self.input.send(message);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            // A process stuck in a driver may take long to end.
            thread::spawn(move || child.wait());
        }
    }
}
