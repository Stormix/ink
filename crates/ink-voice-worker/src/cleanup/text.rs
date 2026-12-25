//! Word shapes that several rules share.

use super::itn::norm;

pub const OPENERS: [char; 7] = ['(', '[', '{', '"', '\'', '“', '‘'];
pub const CLOSERS: [char; 7] = ['"', '\'', '”', '’', ')', ']', '}'];

/// A word as the rules compare it, with a straight apostrophe.
pub fn plain(word: &str) -> String {
    norm(word).replace('’', "'")
}

/// A word without the quotes and brackets that close after its punctuation.
pub fn unclosed(word: &str) -> &str {
    word.trim_end_matches(['"', '\'', '”', '’', ')', ']', '}', '»'])
}

pub fn ends_terminal(word: &str) -> bool {
    unclosed(word).ends_with(['.', '?', '!', '。', '？', '！'])
}

pub fn starts_uppercase(word: &str) -> bool {
    word.trim_start_matches(['"', '\'', '(', '[', '{', '“', '‘', '«'])
        .starts_with(char::is_uppercase)
}
