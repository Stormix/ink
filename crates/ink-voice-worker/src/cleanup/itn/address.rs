//! Spoken email addresses and links.

use std::sync::LazyLock;

use regex::Regex;

use super::tables::{SYMBOLS, lookup};
use super::{norms, regex};

const WEB_TLDS: &[&str] = &[
    "com", "org", "net", "io", "dev", "ai", "co", "app", "edu", "gov", "ly", "gg", "xyz", "me",
    "uk", "ca", "de", "fr", "jp", "sh", "so", "to",
];

static HOST_TLD: LazyLock<Regex> = LazyLock::new(|| regex(r"[a-z0-9]\.([a-z]{2,})$"));

fn joined(norms: &[String]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < norms.len() {
        let word = norms[index].as_str();
        let next = norms.get(index + 1).map(String::as_str);
        let (written, words) = match (word, next) {
            ("forward", Some("slash")) => ("/", 2),
            ("colon", Some("colon")) => ("::", 2),
            _ => (lookup(SYMBOLS, word).unwrap_or(word), 1),
        };
        out.push_str(written);
        index += words;
    }
    out
}

/// "john at foo dot com" is john@foo.com.
pub fn email(tokens: &[&str]) -> Option<String> {
    let norms = norms(tokens);
    if let Some(at) = norms.iter().position(|word| word == "at") {
        // A prose word before the address ("be ops at example.io") is no part of it.
        let local = &norms[..at];
        let is_word = |word: &String| lookup(SYMBOLS, word).is_none();
        if local.is_empty() || local.windows(2).any(|pair| pair.iter().all(is_word)) {
            return None;
        }
    }
    let joined = joined(&norms);
    let (local, domain) = joined.split_once('@')?;
    if local.is_empty() || domain.contains('@') {
        return None;
    }
    let (_, tld) = domain.rsplit_once('.')?;
    (tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic)).then_some(joined)
}

/// "foo dot com slash docs" is foo.com/docs.
pub fn url(tokens: &[&str]) -> Option<String> {
    let norms = norms(tokens);
    let joined = joined(&norms);
    let scheme = ["http://", "https://", "www."]
        .iter()
        .any(|prefix| joined.starts_with(prefix));
    let host = joined.split('/').next().unwrap_or_default();
    let bare = HOST_TLD.captures(host).is_some_and(|tld| {
        WEB_TLDS.contains(&&tld[1])
            && (joined.contains('/') || norms.iter().any(|word| word == "dot"))
    });
    (scheme || bare).then_some(joined)
}
