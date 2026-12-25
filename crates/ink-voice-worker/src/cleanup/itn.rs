//! Spoken numbers, units, emails, links and code, written the way they are read.
//!
//! Only spans the model tagged are formatted, and each grammar is closed: a span it does not
//! recognise gives `None` and stays as heard. A formatter only rewrites the words it is given
//! into digits and symbols, and never adds a word.

mod address;
mod code;
mod code_words;
mod number;
mod tables;
mod time;
mod unit;

use std::sync::LazyLock;

use regex::Regex;

pub use number::number;
use tables::{CURRENCIES, UNITS, lookup};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Number,
    Unit,
    Email,
    Url,
    Code,
}

static LEAD: LazyLock<Regex> =
    LazyLock::new(|| regex(r#"^[(\[{"\x{201c}\x{2018}\x{2014}\x{2013}]+"#));
static TRAIL: LazyLock<Regex> = LazyLock::new(|| regex(r#"[,.?!:;)\]}\x{201d}\x{2019}"]+$"#));

pub fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern compiles")
}

/// A word as the grammars read it: without quotes, brackets and trailing punctuation, lowercased.
pub fn norm(token: &str) -> String {
    token
        .trim_matches(|ch| "\"'()[]{}\u{201c}\u{201d}\u{2018}\u{2019}`".contains(ch))
        .trim_end_matches(|ch| ",.?!;:".contains(ch))
        .to_lowercase()
}

fn norms(tokens: &[&str]) -> Vec<String> {
    tokens
        .iter()
        .map(|token| norm(token))
        .filter(|norm| !norm.is_empty())
        .collect()
}

/// Whether a word names a unit or a currency.
pub fn is_amount_word(word: &str) -> bool {
    lookup(UNITS, word).is_some() || lookup(CURRENCIES, word).is_some()
}

/// Formats a span and keeps the punctuation around it. The kept words on either side decide
/// between readings: "one" before "hundred", "the second one" and "ten thirteen" stay prose.
pub fn format(
    kind: Kind,
    tokens: &[&str],
    prev: Option<&str>,
    next: Option<&str>,
) -> Option<String> {
    let mut cores = tokens.to_vec();
    let first = cores.first_mut()?;
    let mut lead = "";
    if let Some(found) = LEAD.find(first)
        && found.len() < first.len()
    {
        lead = found.as_str();
        *first = &first[found.len()..];
    }
    let last = cores.last_mut()?;
    let mut trail = "";
    if let Some(found) = TRAIL.find(last)
        && found.len() < last.len()
    {
        trail = found.as_str();
        *last = &last[..found.start()];
    }
    let clause_mark = [',', '.', '?', '!', ';', ':'];
    let prev = prev.filter(|prev| {
        !prev
            .trim_end_matches(super::text::CLOSERS)
            .ends_with(clause_mark)
    });
    let next = next.filter(|_| !trail.contains(clause_mark));
    let formatted = match kind {
        Kind::Number => number::number_between(&cores, prev, next),
        Kind::Unit => unit::unit(&cores),
        Kind::Email => address::email(&cores),
        Kind::Url => address::url(&cores),
        Kind::Code => code::code(&cores),
    }?;
    Some(format!("{lead}{formatted}{trail}"))
}
