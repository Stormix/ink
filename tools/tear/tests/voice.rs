use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use ink_voice::RATE;
use ink_voice::draft::{Before, tidy};
use ink_voice::models::{Host, Model, Store, Transfer};
use ink_voice::speech::{FRAME, Mode, Speech};
use ink_voice::words::{Dictionary, Word};
use tear_pbt::{prop_assert, prop_assert_eq};

/// Stretches of speech and silence, with the length of each in tenths of a second.
type Script = Vec<(bool, u8)>;

/// Every sample has its own value, so parts can be traced back to their place.
fn recording(script: &Script) -> (Vec<f32>, Vec<f32>) {
    let mut scores = Vec::new();
    for &(spoken, tenths) in script {
        let frames = usize::from(tenths) * RATE / 10 / FRAME;
        scores.extend(vec![if spoken { 0.9 } else { 0.05 }; frames]);
    }
    let samples = (0..scores.len() * FRAME).map(|at| at as f32).collect();
    (samples, scores)
}

/// Feeds a recording in steps of `step` frames and returns everything the model would hear.
fn hear(mut speech: Speech, samples: &[f32], scores: &[f32], step: usize) -> Vec<Vec<f32>> {
    let mut parts = Vec::new();
    for (samples, scores) in samples.chunks(step * FRAME).zip(scores.chunks(step)) {
        speech.append(samples);
        speech.score(scores);
        parts.extend(speech.take(false));
    }
    parts.extend(speech.take(true));
    parts
}

fn places(parts: &[Vec<f32>]) -> Vec<usize> {
    parts.iter().flatten().map(|&at| at as usize).collect()
}

#[tear_pbt::test]
fn speech_is_heard_once_and_in_order(script: Script, step: u8, stream: bool) {
    let (samples, scores) = recording(&script);
    let mode = if stream { Mode::Stream } else { Mode::Passages };
    let step = usize::from(step % 40) + 1;
    let heard = places(&hear(Speech::new(mode), &samples, &scores, step));
    prop_assert!(heard.windows(2).all(|pair| pair[0] < pair[1]));
    // Two frames in a row count as speech. A single one can be a click.
    for frame in 1..scores.len() {
        if scores[frame] > 0.5 && scores[frame - 1] > 0.5 {
            prop_assert!(
                heard.binary_search(&(frame * FRAME)).is_ok(),
                "frame {frame} is missing"
            );
            prop_assert!(heard.binary_search(&((frame - 1) * FRAME)).is_ok());
        }
    }
}

#[tear_pbt::test]
fn passages_stay_within_the_limit(script: Script, step: u8, certain: bool) {
    let (samples, mut scores) = recording(&script);
    if !certain {
        scores.fill(1.);
    }
    let step = usize::from(step % 40) + 1;
    let parts = hear(Speech::new(Mode::Passages), &samples, &scores, step);
    prop_assert!(parts.iter().all(|part| part.len() <= 40 * RATE));
    if !certain {
        prop_assert_eq!(places(&parts), (0..samples.len()).collect::<Vec<_>>());
    }
}

#[tear_pbt::test]
fn giving_up_the_stream_loses_nothing(script: Script, at: u8, step: u8, restart: bool) {
    let (samples, scores) = recording(&script);
    let step = usize::from(step % 40) + 1;
    let split = scores.len() * usize::from(at) / 255;
    let mut speech = Speech::new(Mode::Stream);
    speech.append(&samples[..split * FRAME]);
    speech.score(&scores[..split]);
    let streamed = places(&speech.take(false));
    let rest = (&samples[split * FRAME..], &scores[split..]);
    if restart {
        speech.restart();
        let resumed = places(&hear(speech, rest.0, rest.1, step));
        let whole = places(&hear(Speech::new(Mode::Passages), &samples, &scores, step));
        prop_assert_eq!(resumed, whole);
    } else {
        speech.leave_stream();
        let mut heard = streamed;
        heard.extend(places(&hear(speech, rest.0, rest.1, step)));
        prop_assert!(heard.windows(2).all(|pair| pair[0] < pair[1]));
        for frame in 1..scores.len() {
            if scores[frame] > 0.5 && scores[frame - 1] > 0.5 {
                prop_assert!(
                    heard.binary_search(&(frame * FRAME)).is_ok(),
                    "frame {frame} is missing"
                );
            }
        }
    }
}

/// What the server does with one request: how much it sends, and how it goes wrong.
type Answer = (u8, bool);

struct Server {
    files: [(&'static str, Vec<u8>); 3],
    ranges: bool,
    answers: RefCell<Vec<Answer>>,
    /// Answers every request like this once `answers` has run out.
    last: Option<Answer>,
    requests: Cell<usize>,
    sent: Cell<usize>,
}

impl Server {
    fn file(&self, url: &str) -> &[u8] {
        let (_, bytes) = self
            .files
            .iter()
            .find(|(name, _)| url.ends_with(name))
            .unwrap();
        bytes
    }
}

impl Host for Server {
    fn fetch(
        &self,
        url: &str,
        from: u64,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<bool, String> {
        if from > 0 && !self.ranges {
            return Ok(false);
        }
        let mut rest = self.file(url)[from as usize..].to_vec();
        self.requests.set(self.requests.get() + 1);
        assert!(self.requests.get() < 5000, "never gives up");
        let answer = self.answers.borrow_mut().pop().or(self.last);
        if let Some((share, damage)) = answer {
            rest.truncate(rest.len() * usize::from(share) / 255);
            if damage && let Some(byte) = rest.first_mut() {
                *byte ^= 1;
            }
        }
        for part in rest.chunks(7) {
            self.sent.set(self.sent.get() + part.len());
            take(part)?;
        }
        match answer {
            Some(_) => Err("cut off".into()),
            None => Ok(true),
        }
    }

    fn matches(&self, mut file: File, model: &Model) -> Result<bool, String> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        Ok(bytes == self.file(&model.name))
    }
}

fn store(folder: &Path, sizes: [u8; 3]) -> (Store, Server) {
    let names = ["tear-speech.gguf", "tear-silence.gguf", "tear-cleanup.zip"];
    let magic: [&[u8]; 3] = [b"GGUF", b"GGUF", b"PK\x03\x04"];
    let files = [0, 1, 2].map(|i| {
        let rest = (0..=sizes[i]).map(|at| at.wrapping_mul(7));
        (
            names[i],
            magic[i].iter().copied().chain(rest).collect::<Vec<_>>(),
        )
    });
    let model = |i: usize| Model {
        url: format!("https://tear.invalid/{}", names[i]),
        name: names[i].into(),
        size: files[i].1.len() as u64,
        sha256: format!("{i}"),
    };
    let store = Store {
        folder: folder.join("models"),
        speech: model(0),
        silence: model(1),
        cleanup: model(2),
    };
    let server = Server {
        files,
        ranges: true,
        answers: RefCell::default(),
        last: None,
        requests: Cell::default(),
        sent: Cell::default(),
    };
    (store, server)
}

#[tear_pbt::test]
fn a_server_that_keeps_failing_is_given_up(sizes: [u8; 3], share: u8, damage: bool, ranges: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut server) = store(folder.path(), sizes);
    server.ranges = ranges;
    server.last = Some((share, damage));
    // Sending everything before each error is still a download that works.
    let done = store.install(&server, &Transfer::default()).is_ok();
    prop_assert_eq!(done, store.is_ready());
    prop_assert_eq!(done, share == 255 && !damage);
    prop_assert_eq!(done, store.can_clean());
}

#[tear_pbt::test]
fn models_arrive_whole_or_not_at_all(answers: Vec<Answer>, sizes: [u8; 3], ranges: bool) {
    let folder = tempfile::tempdir().unwrap();
    let (store, mut server) = store(folder.path(), sizes);
    let honest = answers.iter().all(|(_, damage)| !damage);
    let total = store.size() as usize;
    server.ranges = ranges;
    server.answers = RefCell::new(answers);
    let mut tries = 0;
    while let Err(error) = store.install(&server, &Transfer::default()) {
        prop_assert!(!error.is_empty());
        prop_assert!(!store.is_ready());
        tries += 1;
        prop_assert!(tries < 1000, "never recovers");
    }
    prop_assert!(store.is_ready());
    if !store.can_clean() {
        // Failing to get this one does not hold up dictation. The next visit gets it.
        while !store.can_clean() {
            store.install(&server, &Transfer::default()).unwrap();
            tries += 1;
            prop_assert!(tries < 1000, "never recovers");
        }
    }
    prop_assert_eq!(store.kept(), store.size());
    for (name, bytes) in &server.files {
        prop_assert_eq!(&fs::read(store.folder.join(name)).unwrap(), bytes);
    }
    // Nothing is sent twice unless it was damaged or the server can't continue.
    if honest && ranges {
        prop_assert_eq!(server.sent.get(), total);
    }
    let sent = server.sent.get();
    store.install(&server, &Transfer::default()).unwrap();
    prop_assert_eq!(server.sent.get(), sent);
    fs::write(store.files().model, "changed").unwrap();
    prop_assert!(!store.is_ready());
    store.delete().unwrap();
    prop_assert_eq!(fs::read_dir(&store.folder).unwrap().count(), 1);
}

/// Applies one insertion the way the editor does.
fn dictate(before: &Before, now: &str, spoken: &str) -> (String, std::ops::Range<usize>) {
    let change = before.place(now, now.len()..now.len(), spoken);
    let mut text = now.to_owned();
    text.replace_range(change.at, &change.text);
    (text, change.selection)
}

fn before(text: &str, start: usize, end: usize) -> Before {
    Before {
        text: text.into(),
        selection: start..end,
    }
}

/// Cuts `text` at a character near `share` of its length.
fn cut(text: &str, share: u8) -> usize {
    let at = text.len() * usize::from(share) / 255;
    (0..=at)
        .rev()
        .find(|&at| text.is_char_boundary(at))
        .unwrap()
}

#[tear_pbt::test]
fn dictation_never_costs_typed_text(
    head: String,
    tail: String,
    typed: String,
    caret: u8,
    typed_at: u8,
) {
    let old = format!("{head}{tail}");
    let caret = cut(&old, caret);
    let typed_at = cut(&old, typed_at);
    let mut now = old.clone();
    now.insert_str(typed_at, &typed);
    let spoken = "\u{1f399}spoken\u{1f399}";
    let (text, selection) = dictate(&before(&old, caret, caret), &now, spoken);
    let at = text.find(spoken).unwrap();
    prop_assert!(text.is_char_boundary(selection.start) && text.is_char_boundary(selection.end));
    // Taking the words out again, with at most a space on each side, leaves the draft.
    let (left, right) = (&text[..at], &text[at + spoken.len()..]);
    let lefts = [Some(left), left.strip_suffix(' ')];
    let rights = [Some(right), right.strip_prefix(' ')];
    let whole = lefts.iter().flatten().any(|left| {
        rights
            .iter()
            .flatten()
            .any(|right| format!("{left}{right}") == now)
    });
    prop_assert!(whole, "{now:?} became {text:?}");
    if typed.is_empty() {
        prop_assert!(left.trim_end_matches(' ').len() <= caret && caret <= left.len());
    }
}

/// Cases from T3 Code's own tests, and what its rules mean for fillers.
#[test]
fn dictation_reads_well() {
    let at = |text: &str, caret, spoken: &str| dictate(&before(text, caret, caret), text, spoken).0;
    assert_eq!(at("Hello", 5, "world"), "Hello world");
    assert_eq!(at("world", 0, "Hello"), "Hello world");
    assert_eq!(at("", 0, "Hello"), "Hello");
    assert_eq!(at("unhappy", 2, "very"), "unveryhappy");
    assert_eq!(at("He said “hi”", 16, "then"), "He said “hi” then");
    let edited =
        |old: &str, start, end, now: &str| dictate(&before(old, start, end), now, "new text").0;
    assert_eq!(
        edited("hello world", 6, 11, "hello world"),
        "hello new text"
    );
    assert_eq!(
        edited("hello world", 6, 11, "hello [cite]world"),
        "hello [cite]world new text"
    );
    assert_eq!(
        edited("hello world", 6, 6, "hello [cite] world"),
        "hello [cite] new text world"
    );
    assert_eq!(edited("all of it", 0, 9, "all of it"), "all of it new text");
    assert_eq!(edited("gone", 4, 4, ""), "new text");
    for (heard, wanted) in [
        ("Um, make it bigger.", "Make it bigger."),
        ("Make it, uh, bigger.", "Make it, bigger."),
        (
            "Make it bigger, um. Then stop.",
            "Make it bigger. Then stop.",
        ),
        ("Done. Um. Then stop.", "Done. Then stop."),
        ("Open hmm.ai now", "Open hmm.ai now"),
        ("Uh. Um.", ""),
        ("A humble drum", "A humble drum"),
    ] {
        assert_eq!(tidy(heard), wanted);
    }
}

fn word(word: &str, heard: &[&str]) -> Word {
    Word {
        word: word.into(),
        heard: heard.iter().map(|&text| text.into()).collect(),
    }
}

/// Whatever is in the dictionary, its words are spelled the way they are written there.
#[tear_pbt::test]
fn the_dictionary_keeps_its_own_words(entries: Vec<(u8, u8, u8)>, spoken: String) {
    const NAMES: [&str; 8] = [
        "Forma", "rune kit", "Rune", "kit", "C++", "Ink’s", "it", "T3 Code",
    ];
    let name = |i: u8| NAMES[usize::from(i) % NAMES.len()];
    let entries: Vec<_> = entries
        .iter()
        .map(|&(a, b, c)| word(name(a), &[name(b), name(c)]))
        .collect();
    let dictionary = Dictionary::new(&entries);
    for word in dictionary.words() {
        prop_assert_eq!(&dictionary.correct(word), word);
        let text = format!("({word}), {word}\n{word}");
        prop_assert_eq!(dictionary.correct(&text), text);
    }
    prop_assert_eq!(Dictionary::new(&[]).correct(&spoken), spoken);
}

/// Cases from T3 Code's rules for its dictionary.
#[test]
fn the_dictionary_replaces_whole_words() {
    let dictionary = Dictionary::new(&[
        word("Forma", &["former", "four ma"]),
        word("GitHub Actions", &["git hub actions"]),
        word("GitHub", &["git hub"]),
        word("pixel", &["pick cell"]),
        word("Ink's", &[]),
        word("C++", &["see plus plus"]),
        word("", &["nothing"]),
        word("former", &["farmer"]),
    ]);
    for (heard, wanted) in [
        ("The former page.", "The Forma page."),
        ("Performers and formerly", "Performers and formerly"),
        ("FOUR  MA, please", "Forma, please"),
        ("four\nma", "four\nma"),
        (
            "Open git hub actions in git hub.",
            "Open GitHub Actions in GitHub.",
        ),
        ("Pick cell by pick cell", "Pixel by pixel"),
        ("ink’s logo", "Ink's logo"),
        ("see plus plus code", "C++ code"),
        ("nothing", "nothing"),
        ("the farmer", "the Forma"),
        ("", ""),
    ] {
        assert_eq!(dictionary.correct(heard), wanted);
    }
}
