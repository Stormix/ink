//! Chooses which parts of a recording the model hears, and where a long one is cut.
//!
//! Adapted from T3 Code's `apps/server/src/speech/audio.ts`, with its limits.

use crate::RATE;

/// Samples in each frame that the silence model scores.
pub const FRAME: usize = 512;

const fn frames(ms: usize) -> usize {
    (ms * RATE / 1000).div_ceil(FRAME)
}

/// Kept from before speech is certain, so its first sound survives.
const LEAD: usize = frames(450);
const ONSET: usize = frames(60);
const LONGEST: usize = 40 * RATE;
const SHORTEST: usize = 5 * RATE;
const IDEAL: usize = 30 * RATE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The model follows along and wants sound as soon as it is known to be speech.
    Stream,
    /// The model takes whole passages of up to 40 seconds.
    Passages,
}

struct Pause {
    middle: usize,
    seconds: f32,
}

pub struct Speech {
    mode: Mode,
    samples: Vec<f32>,
    scores: Vec<f32>,
    keep: Vec<bool>,
    /// The first sample not taken yet.
    next: usize,
    speaking: bool,
    onset: usize,
    tail: usize,
}

impl Speech {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            samples: Vec::new(),
            scores: Vec::new(),
            keep: Vec::new(),
            next: 0,
            speaking: false,
            onset: 0,
            tail: 0,
        }
    }

    /// Goes through the recording again from its start, in passages.
    pub fn restart(&mut self) {
        let old = std::mem::replace(self, Self::new(Mode::Passages));
        self.samples = old.samples;
        self.score(&old.scores);
    }

    /// Takes the rest of the recording in passages.
    pub fn leave_stream(&mut self) {
        self.mode = Mode::Passages;
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking
    }

    /// How many samples there are so far.
    pub fn samples(&self) -> usize {
        self.samples.len()
    }

    pub fn scored(&self) -> usize {
        self.scores.len()
    }

    pub fn append(&mut self, samples: &[f32]) {
        self.samples.extend_from_slice(samples);
    }

    /// Takes how likely each next frame is to be speech, from 0 to 1. Every frame that scores 1 is
    /// kept, so that is also the score when nothing can tell.
    pub fn score(&mut self, scores: &[f32]) {
        let tail = match self.mode {
            Mode::Stream => frames(1650),
            Mode::Passages => frames(450),
        };
        for &score in scores {
            let at = self.scores.len();
            self.scores.push(score);
            self.keep.push(false);
            let voiced = score > 0.3;
            if !self.speaking && voiced {
                self.onset += 1;
                if self.onset >= ONSET {
                    self.speaking = true;
                    self.tail = tail;
                    self.onset = 0;
                    self.keep[at.saturating_sub(LEAD)..].fill(true);
                }
            } else if self.speaking && (voiced || self.tail > 0) {
                self.tail = if voiced { tail } else { self.tail - 1 };
                self.keep[at] = true;
            } else {
                self.speaking = false;
                self.onset = 0;
            }
        }
    }

    /// What the model should hear next. `last` once the recording has ended and is fully scored.
    pub fn take(&mut self, last: bool) -> Vec<Vec<f32>> {
        let end = self.samples.len().min(self.scores.len() * FRAME);
        // A single syllable can end before it counts as speech.
        if last && self.onset > 0 {
            let from = self.scores.len().saturating_sub(1 + LEAD);
            self.keep[from..].fill(true);
        }
        let mut parts = match self.mode {
            Mode::Stream => vec![self.take_stream(end)],
            Mode::Passages => self.take_passages(end, last),
        };
        parts.retain(|part| !part.is_empty());
        parts
    }

    fn take_stream(&mut self, end: usize) -> Vec<f32> {
        let part = self.read(self.next, end);
        let kept = (self.next / FRAME..self.scores.len())
            .rev()
            .find(|&frame| self.keep[frame])
            .map_or(self.next, |frame| end.min((frame + 1) * FRAME));
        // Later speech can still reach back into the last moments of silence.
        self.next = kept.max(end.saturating_sub(LEAD * FRAME));
        part
    }

    fn take_passages(&mut self, end: usize, last: bool) -> Vec<Vec<f32>> {
        let mut parts = Vec::new();
        let limit = LONGEST + if last { 0 } else { SHORTEST };
        if end - self.next > limit {
            let pauses = self.pauses(end, last);
            while end - self.next > limit {
                let cut = self.cut(&pauses, end);
                parts.push(self.read(self.next, cut));
                self.next = cut;
            }
        }
        if last && end > self.next {
            parts.push(self.read(self.next, end));
            self.next = end;
        }
        parts
    }

    /// The best pause near 30 seconds, or a hard cut when there is none.
    fn cut(&self, pauses: &[Pause], end: usize) -> usize {
        let mut best: Option<(bool, f32, usize)> = None;
        for pause in pauses {
            let Some(length) = pause.middle.checked_sub(self.next) else {
                continue;
            };
            if !(SHORTEST..=LONGEST).contains(&length) {
                continue;
            }
            let off = (length as f32 - IDEAL as f32) / RATE as f32;
            let score = pause.seconds.min(1.) - off.abs() * if off > 0. { 0.1 } else { 0.05 };
            // A cut that leaves too little for the next passage is only a fallback.
            let roomy = end - pause.middle >= SHORTEST;
            if best.is_none_or(|(r, s, _)| (roomy, score) > (r, s)) {
                best = Some((roomy, score, pause.middle));
            }
        }
        let left = end - self.next;
        best.map_or_else(
            || {
                self.next
                    + if left < LONGEST + SHORTEST {
                        left / 2
                    } else {
                        LONGEST
                    }
            },
            |(_, _, middle)| middle,
        )
    }

    /// The gaps between stretches of clear speech. Stricter than what `score` keeps.
    fn pauses(&self, end: usize, last: bool) -> Vec<Pause> {
        let mut spoken = Vec::new();
        let mut from = None;
        let mut quiet = None;
        for (frame, &score) in self.scores.iter().enumerate() {
            let at = frame * FRAME;
            if score >= 0.5 {
                quiet = None;
                from.get_or_insert(at);
            } else if score < 0.35
                && let Some(start) = from
            {
                let since = *quiet.get_or_insert(at);
                if at - since >= RATE / 10 {
                    if since - start > RATE / 4 {
                        spoken.push(start..since);
                    }
                    from = None;
                    quiet = None;
                }
            }
        }
        if let Some(start) = from
            && end.saturating_sub(start) > RATE / 4
        {
            spoken.push(start..end);
        }
        let mut pauses = Vec::new();
        let mut previous = 0;
        let mut gap = |from: usize, to: usize| {
            if to > from {
                pauses.push(Pause {
                    middle: from.midpoint(to),
                    seconds: (to - from) as f32 / RATE as f32,
                });
            }
        };
        for stretch in spoken {
            gap(previous, stretch.start);
            previous = stretch.end;
        }
        // The middle of a pause that is still open can move.
        if last {
            gap(previous, end);
        }
        pauses
    }

    fn read(&self, from: usize, to: usize) -> Vec<f32> {
        let mut part = Vec::new();
        let mut at = from;
        while at < to {
            let frame = at / FRAME;
            let end = to.min((frame + 1) * FRAME);
            if self.keep[frame] {
                part.extend_from_slice(&self.samples[at..end]);
            }
            at = end;
        }
        part
    }
}
