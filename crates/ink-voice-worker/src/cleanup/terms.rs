//! The person's dictionary, held word by word the way safety compares words.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;

#[derive(Default)]
pub struct ProtectedTerms(HashSet<String>);

impl ProtectedTerms {
    /// A term of several words protects each of them, and a single letter protects nothing.
    pub fn new<'a>(terms: impl IntoIterator<Item = &'a str>) -> Self {
        Self(
            terms
                .into_iter()
                .flat_map(str::split_whitespace)
                .map(bare)
                .filter(|word| word.chars().count() >= 2)
                .collect(),
        )
    }

    pub fn contains(&self, word: &str) -> bool {
        self.0.contains(&bare(word))
    }
}

/// Lowercased and composed, without leading punctuation (but "$", "#") or trailing punctuation
/// (but "%").
fn bare(word: &str) -> String {
    let lowered: String = word.to_lowercase().nfc().collect();
    lowered
        .trim_start_matches(|ch| !(is_word_character(ch) || ch == '$' || ch == '#'))
        .trim_end_matches(|ch| !(is_word_character(ch) || ch == '%'))
        .to_owned()
}

fn is_word_character(ch: char) -> bool {
    ch.is_alphabetic() || ch.is_numeric() || ch == '_'
}
