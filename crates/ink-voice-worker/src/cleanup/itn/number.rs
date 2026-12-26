//! Spoken amounts, percentages, times, ordinals, digit strings and cardinals.
//!
//! A number past `u128` is not formatted.

use std::sync::LazyLock;

use regex::Regex;

use super::tables::{CURRENCIES, ONES, ORDINALS, SCALES, TENS, lookup};
use super::time::time;
use super::{norm, norms, regex};
use crate::cleanup::clock;

static INTEGER: LazyLock<Regex> = LazyLock::new(|| regex(r"^(?:\d{1,3}(?:,\d{3})+|\d+)$"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| regex(r"^\d+$"));
static DIGIT: LazyLock<Regex> = LazyLock::new(|| regex(r"^\d$"));
static DECIMAL: LazyLock<Regex> = LazyLock::new(|| regex(r"^(?:\d{1,3}(?:,\d{3})+|\d+)\.\d+$"));
/// Already written: "250", "$500", "7:30", "3.5", "20%".
static WRITTEN: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"^(?:[$\x{20ac}\x{a3}]?\d[\d,]*(?:\.\d+)?(?:%|k|st|nd|rd|th)?|\d{1,2}:\d{2}(?:am|pm)?)$")
});

fn ones(word: &str) -> Option<u128> {
    lookup(ONES, word)
}

fn digit_word(word: &str) -> Option<u128> {
    ones(word).filter(|&value| value < 10)
}

fn is_digit_string(words: &[String]) -> bool {
    words.len() >= 2
        && words
            .iter()
            .all(|word| digit_word(word).is_some() || DIGIT.is_match(word))
}

fn digit_string(words: &[String]) -> String {
    words
        .iter()
        .map(|word| digit_word(word).map_or_else(|| word.clone(), |value| value.to_string()))
        .collect()
}

/// `1234567` as `1,234,567`.
fn grouped(value: u128) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Last {
    One,
    Teen,
    Ten,
    Hundred,
    Scale,
    Num,
}

/// Cardinal words, round hundreds included: "twenty four hundred" is 2400. Spoken single digits
/// are a digit string and not a number.
pub fn int_words(words: &[String]) -> Option<u128> {
    if words.is_empty() {
        return None;
    }
    if words.len() == 1 && INTEGER.is_match(&words[0]) {
        return words[0].replace(',', "").parse().ok();
    }
    if is_digit_string(words) {
        return None;
    }
    let (mut total, mut current) = (0_u128, 0_u128);
    let mut last: Option<Last> = None;
    for word in words {
        let word = word.as_str();
        if word == "and" {
            if !matches!(last, Some(Last::Hundred | Last::Scale)) {
                return None;
            }
            continue;
        }
        if DIGITS.is_match(word) {
            if last.is_some() {
                return None;
            }
            current = word.parse().ok()?;
            last = Some(Last::Num);
        } else if let Some(value) = ones(word) {
            if word == "oh" || matches!(last, Some(Last::One | Last::Teen | Last::Num)) {
                return None;
            }
            if last == Some(Last::Ten) && value >= 10 {
                return None;
            }
            current = current.checked_add(value)?;
            last = Some(if value >= 10 { Last::Teen } else { Last::One });
        } else if let Some(value) = lookup(TENS, word) {
            if matches!(last, Some(Last::One | Last::Teen | Last::Ten | Last::Num)) {
                return None;
            }
            current = current.checked_add(value)?;
            last = Some(Last::Ten);
        } else if word == "hundred" {
            if last == Some(Last::Hundred) {
                return None;
            }
            current = match current {
                0 => 100,
                below if below < 100 => below * 100,
                _ => return None,
            };
            last = Some(Last::Hundred);
        } else {
            let scale = lookup(SCALES, word)?;
            if last == Some(Last::Scale) {
                return None;
            }
            total = total.checked_add(current.max(1).checked_mul(scale)?)?;
            current = 0;
            last = Some(Last::Scale);
        }
    }
    last?;
    total.checked_add(current)
}

pub struct Parsed {
    /// The value, when it is a whole number.
    pub whole: Option<u128>,
    pub written: String,
}

impl Parsed {
    fn amount(&self, symbol: &str) -> String {
        match self.whole {
            Some(value) if value >= 1000 => format!("{symbol}{}", grouped(value)),
            _ => format!("{symbol}{}", self.written),
        }
    }
}

pub fn number_value(words: &[String]) -> Option<Parsed> {
    if words.is_empty() {
        return None;
    }
    if words.len() == 1 && DECIMAL.is_match(&words[0]) {
        return Some(Parsed {
            whole: None,
            written: words[0].replace(',', ""),
        });
    }
    if let Some(point) = words.iter().position(|word| word == "point") {
        let (left, right) = (&words[..point], &words[point + 1..]);
        if right.is_empty() {
            return None;
        }
        let left = if left.is_empty() { 0 } else { int_words(left)? };
        let mut fraction = String::new();
        for word in right {
            if let Some(digit) = digit_word(word) {
                fraction.push_str(&digit.to_string());
            } else if DIGITS.is_match(word) {
                fraction.push_str(word);
            } else {
                return None;
            }
        }
        return Some(Parsed {
            whole: None,
            written: format!("{left}.{fraction}"),
        });
    }
    int_words(words).map(|value| Parsed {
        whole: Some(value),
        written: value.to_string(),
    })
}

/// "forty two dollars and fifty cents" is $42.50.
fn with_cents(norms: &[String]) -> Option<String> {
    let [body @ .., last] = norms else {
        return None;
    };
    if norms.len() < 4 || !matches!(last.as_str(), "cent" | "cents") {
        return None;
    }
    let at = body
        .iter()
        .position(|word| lookup(CURRENCIES, word).is_some())
        .filter(|&at| at > 0)?;
    let symbol = lookup(CURRENCIES, &body[at])?;
    let mut cents = &body[at + 1..];
    if cents.first().is_some_and(|word| word == "and") {
        cents = &cents[1..];
    }
    let (whole, cents) = (int_words(&body[..at])?, int_words(cents)?);
    (cents < 100).then(|| {
        let whole = if whole >= 1000 {
            grouped(whole)
        } else {
            whole.to_string()
        };
        format!("{symbol}{whole}.{cents:02}")
    })
}

/// "twelve oh eight" is 1208.
fn with_oh(norms: &[String]) -> Option<String> {
    let [prefix @ .., oh, last] = norms else {
        return None;
    };
    if prefix.is_empty() || oh != "oh" {
        return None;
    }
    let digit =
        digit_word(last).or_else(|| DIGIT.is_match(last).then(|| last.parse().ok()).flatten())?;
    let prefix = int_words(prefix)?;
    (10..=99)
        .contains(&prefix)
        .then(|| format!("{prefix}0{digit}"))
}

pub fn number(tokens: &[&str]) -> Option<String> {
    number_between(tokens, None, None)
}

pub fn number_between(tokens: &[&str], prev: Option<&str>, next: Option<&str>) -> Option<String> {
    let norms = norms(tokens);
    let (last, before) = norms.split_last()?;
    if next.is_some_and(|next| {
        matches!(
            norm(next).as_str(),
            "hundred" | "thousand" | "million" | "billion" | "trillion"
        )
    }) {
        return None;
    }
    // Half of a number would read as another number.
    let scale = |word: &str| word == "hundred" || lookup(SCALES, word).is_some();
    let counts = |word: &str| {
        let word = norm(word);
        lookup(ONES, &word).is_some() || lookup(TENS, &word).is_some() || scale(&word)
    };
    let goes_on = |next: &str| counts(next) || norm(next) == "and" && scale(last);
    if prev.is_some_and(counts) || next.is_some_and(goes_on) {
        return None;
    }
    if before.is_empty() && WRITTEN.is_match(last) {
        return Some(tokens[0].to_owned());
    }
    if let Some(amount) = with_cents(&norms) {
        return Some(amount);
    }
    if let Some(symbol) = lookup(CURRENCIES, last)
        && let Some(parsed) = number_value(before)
    {
        return Some(parsed.amount(symbol));
    }
    if matches!(last.as_str(), "percent" | "percentage")
        && let Some(parsed) = number_value(before)
    {
        return Some(format!("{}%", parsed.written));
    }
    let follows = next.is_some_and(clock::is_time_follower);
    if let Some(time) = time(&norms, follows) {
        return Some(time);
    }
    if let Some(&(_, value, suffix)) = ORDINALS.iter().find(|(said, ..)| said == last) {
        if before.is_empty() {
            return (!is_prose_ordinal(last, prev, next)).then(|| format!("{value}{suffix}"));
        }
        if let Some(prefix) = int_words(before) {
            return Some(format!("{}{suffix}", prefix.checked_add(value)?));
        }
    }
    if matches!(last.as_str(), "k" | "grand")
        && let Some(value) = int_words(before)
    {
        return Some(format!("{value}k"));
    }
    if is_digit_string(&norms) {
        return Some(digit_string(&norms));
    }
    with_oh(&norms).or_else(|| number_value(&norms).map(|parsed| parsed.written))
}

/// "the second one", "a second", "per second".
fn is_prose_ordinal(word: &str, prev: Option<&str>, next: Option<&str>) -> bool {
    next.is_some_and(|next| matches!(norm(next).as_str(), "one" | "ones"))
        || word == "second"
            && prev.is_some_and(|prev| {
                matches!(
                    norm(prev).as_str(),
                    "a" | "another" | "each" | "every" | "one" | "per" | "split"
                )
            })
}
