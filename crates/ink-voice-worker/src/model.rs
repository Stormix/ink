use std::path::Path;
use std::thread;

use ink_voice::RATE;
use ink_voice::speech::{FRAME, Mode, Speech};
use ink_voice::wire::{Message, Reply};
use transcribe_cpp::{
    Backend, BackendMask, Error, ModelOptions, RunOptions, Session, SessionOptions, StreamOptions,
    VadSession, VadSessionOptions,
};

use crate::{inbox::Inbox, say};

pub struct Model {
    speech: transcribe_cpp::Model,
    /// Without it silence is heard too, and long recordings are cut without regard for words.
    silence: Option<transcribe_cpp::Model>,
}

impl Model {
    pub fn load(speech: &Path, silence: &Path, gpu: bool) -> Result<Self, Error> {
        transcribe_cpp::disable_logging();
        if !gpu {
            // Only registering a graphics driver can already crash.
            transcribe_cpp::init_backends_with(None::<&Path>, BackendMask::CPU)?;
        }
        let open = |path: &Path, backend| {
            let options = ModelOptions {
                backend,
                ..ModelOptions::default()
            };
            transcribe_cpp::Model::load_with(path, &options)
        };
        let speech = open(speech, if gpu { Backend::Auto } else { Backend::Cpu })?;
        let silence = open(silence, Backend::Cpu).ok().filter(|model| {
            model.vad_info().is_ok_and(|info| {
                (info.sample_rate, info.frame_samples) == (RATE as i32, FRAME as i32)
            })
        });
        Ok(Self { speech, silence })
    }

    /// Transcribes one recording. The model ignores `words` while it follows along, so names to
    /// prefer are only heard in passages.
    pub fn listen(&self, inbox: &Inbox, words: Vec<String>) -> Result<String, Error> {
        let mut session = self.speech.session_with(&SessionOptions {
            n_threads: threads(),
            ..SessionOptions::default()
        })?;
        let mut ear = Ear::new(self, words.is_empty());
        let mut texts = Vec::new();
        if words.is_empty() {
            texts.push(follow(&mut session, inbox, &mut ear)?);
        }
        let options = RunOptions {
            vocabulary: words,
            ..RunOptions::default()
        };
        loop {
            for part in ear.speech.take(ear.ended) {
                texts.push(session.run(&part, &options)?.text);
                say(&Reply::Working);
            }
            if ear.ended {
                break;
            }
            ear.hear(inbox);
        }
        let texts: Vec<_> = texts
            .iter()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
            .collect();
        Ok(texts.join(" "))
    }
}

/// Transcribes while the recording runs, so little is left to do when it ends. Leaves what it
/// can't keep up with to be heard in passages.
fn follow(session: &mut Session, inbox: &Inbox, ear: &mut Ear) -> Result<String, Error> {
    let mut stream = session.stream(&RunOptions::default(), &StreamOptions::default())?;
    let mut spoken = false;
    while !ear.ended {
        ear.hear(inbox);
        let heard = ear.speech.samples();
        if inbox.is_behind(heard) {
            // Starting over gives the best text while there is little to repeat.
            if heard < 60 * RATE {
                ear.speech.restart();
                return Ok(String::new());
            }
            // Later, a cut between words matters more than a few seconds.
            if !ear.speech.is_speaking() || inbox.waiting() > 30 * RATE {
                ear.speech.leave_stream();
                break;
            }
        }
        for part in ear.speech.take(ear.ended) {
            stream.feed(&part)?;
            spoken = true;
        }
    }
    if spoken {
        stream.finalize()?;
    }
    Ok(stream.text().full)
}

struct Ear {
    speech: Speech,
    /// `None` when nothing can tell speech from silence, so everything counts as speech.
    silence: Option<VadSession>,
    ended: bool,
}

impl Ear {
    fn new(model: &Model, follow: bool) -> Self {
        Self {
            speech: Speech::new(if follow { Mode::Stream } else { Mode::Passages }),
            silence: model.silence.as_ref().and_then(|model| {
                model
                    .vad_session_with(&VadSessionOptions { n_threads: 1 })
                    .ok()
            }),
            ended: false,
        }
    }

    fn hear(&mut self, inbox: &Inbox) {
        let samples: Vec<f32> = match inbox.next() {
            Message::Audio(samples) => {
                say(&Reply::Done);
                samples.iter().map(|&s| f32::from(s) / 32768.).collect()
            }
            Message::Command(_) => {
                self.ended = true;
                Vec::new()
            }
        };
        self.speech.append(&samples);
        let frames = if self.ended {
            self.speech.samples().div_ceil(FRAME)
        } else {
            self.speech.samples() / FRAME
        };
        let missing = frames - self.speech.scored();
        let scores = self.silence.as_mut().and_then(|silence| {
            let result = if self.ended {
                silence.stream_flush()
            } else {
                silence.stream_feed(&samples)
            };
            result
                .ok()
                .map(|result| result.probs)
                .filter(|scores| scores.len() == missing)
        });
        if scores.is_none() {
            self.silence = None;
        }
        self.speech
            .score(&scores.unwrap_or_else(|| vec![1.; missing]));
    }
}

/// Threads that wait on each other spin, so taking every core slows down on a busy computer.
fn threads() -> i32 {
    let cores = thread::available_parallelism().map_or(2, |cores| cores.get());
    (cores / 2).clamp(2, 8).min(cores) as i32
}
