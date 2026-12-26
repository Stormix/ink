//! The user's dictionary, which corrects what the speech model mishears.
//!
//! The rules are adapted from T3 Code's `speech/customWords.ts`.

use std::collections::{HashMap, hash_map::Entry};
use std::iter;

use serde::{Deserialize, Serialize};

/// Entries, and ways to hear each, that count. The engine takes no more either.
pub const MOST: usize = 100;
pub const MOST_HEARD: usize = 8;
/// In characters.
pub const LONGEST: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub word: String,
    /// What the speech model writes instead.
    #[serde(default)]
    pub heard: Vec<String>,
}

pub struct Dictionary {
    words: Vec<String>,
    /// Everything to look for and its replacement, longest first.
    spellings: Vec<(String, String)>,
}

impl Dictionary {
    pub fn new(entries: &[Word]) -> Self {
        let mut words: Vec<String> = Vec::new();
        let mut spellings = Vec::new();
        let mut known: HashMap<String, String> = HashMap::new();
        for entry in entries.iter().take(MOST) {
            let Some(word) = plain(&entry.word) else {
                continue;
            };
            // Correcting twice changes nothing, so an entry never replaces another one's word.
            let word = known.get(&fold(&word)).cloned().unwrap_or(word);
            let heard = entry.heard.iter().filter_map(|text| plain(text));
            for spelling in iter::once(word.clone()).chain(heard.take(MOST_HEARD)) {
                if let Entry::Vacant(slot) = known.entry(fold(&spelling)) {
                    slot.insert(word.clone());
                    spellings.push((spelling, word.clone()));
                }
            }
            if !words.contains(&word) {
                words.push(word);
            }
        }
        spellings.sort_by_key(|(spelling, _)| std::cmp::Reverse(spelling.len()));
        Self { words, spellings }
    }

    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// Puts the user's spelling wherever one of the others stands as a whole word.
    pub fn correct(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(next) = rest.chars().next() {
            let inside = out.chars().next_back().is_some_and(is_word);
            let found = self
                .spellings
                .iter()
                .take_while(|_| !inside)
                .find_map(|(spelling, word)| Some((matched(rest, spelling)?, word)));
            if let Some((length, word)) = found {
                push(&mut out, word, next.is_uppercase());
                rest = &rest[length..];
            } else {
                out.push(next);
                rest = &rest[next.len_utf8()..];
            }
        }
        out
    }
}

/// How much of the start of `text` is `spelling`, up to the end of a word.
fn matched(text: &str, spelling: &str) -> Option<usize> {
    let mut rest = text;
    for wanted in spelling.chars() {
        let next = rest.chars().next()?;
        rest = match wanted {
            ' ' if is_space(next) => rest.trim_start_matches(is_space),
            _ if same(wanted, next) => &rest[next.len_utf8()..],
            _ => return None,
        };
    }
    let ends = !rest.chars().next().is_some_and(is_word);
    ends.then(|| text.len() - rest.len())
}

/// A word written in lowercase still starts a sentence with a capital.
fn push(out: &mut String, word: &str, capital: bool) {
    let mut letters = word.chars();
    match letters.next() {
        Some(first) if capital && !word.contains(char::is_uppercase) => {
            out.extend(first.to_uppercase());
            out.push_str(letters.as_str());
        }
        _ => out.push_str(word),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_space(c: char) -> bool {
    c.is_whitespace() && c != '\n' && c != '\r'
}

fn same(a: char, b: char) -> bool {
    let quote = |c| if c == '’' { '\'' } else { c };
    quote(a) == quote(b) || a.to_lowercase().eq(b.to_lowercase())
}

fn fold(text: &str) -> String {
    text.replace('’', "'").to_lowercase()
}

/// `text` with single spaces, unless it is empty or too long to be a name.
fn plain(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty() && text.chars().count() <= LONGEST).then_some(text)
}
