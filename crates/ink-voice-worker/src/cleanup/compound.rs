//! Joins the words of a dictionary spelling the recogniser heard apart: "Cloud sync" is
//! "CloudSync" and "react query" is "react-query".

mod kebab;
mod short;

use std::collections::HashMap;

use kebab::is_technical;
use short::{is_identifier, is_stopword};

use super::text::OPENERS;

/// Spellings by their lowercase letters and digits. The first of two alike wins.
#[derive(Default)]
pub struct Compounds {
    by_alnum: HashMap<String, String>,
}

impl Compounds {
    /// Only a mixed-case name, a technical hyphenated term, or a short identifier of letters and
    /// digits joins. Ordinary words never do.
    pub fn new<'a>(terms: impl IntoIterator<Item = &'a str>) -> Self {
        let mut by_alnum = HashMap::new();
        for term in terms.into_iter().map(str::trim) {
            if let Some(key) = key(term) {
                by_alnum.entry(key).or_insert_with(|| term.to_owned());
            }
        }
        Self { by_alnum }
    }

    /// Joins two or three plain words that spell a term, and keeps the punctuation at their
    /// edges and a "'s".
    pub fn join(&self, rendered: &str) -> String {
        if self.by_alnum.is_empty() || rendered.is_empty() {
            return rendered.to_owned();
        }
        rendered
            .split('\n')
            .map(|subline| self.join_subline(subline))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn join_subline(&self, line: &str) -> String {
        let leading_spaces = line.len() - line.trim_start_matches(' ').len();
        let trimmed = &line[leading_spaces..];
        if trimmed.is_empty() {
            return line.to_owned();
        }
        let tokens: Vec<&str> = trimmed.split(' ').collect();
        let mut out = Vec::with_capacity(tokens.len());
        let mut index = 0;
        while index < tokens.len() {
            let mut matched = None;
            for span in [3_usize, 2_usize] {
                if index + span <= tokens.len()
                    && let Some(joined) = self.try_span(&tokens[index..index + span])
                {
                    matched = Some((joined, span));
                    break;
                }
            }
            if let Some((joined, span)) = matched {
                out.push(joined);
                index += span;
            } else {
                out.push(tokens[index].to_owned());
                index += 1;
            }
        }
        format!("{}{}", &line[..leading_spaces], out.join(" "))
    }

    fn try_span(&self, span: &[&str]) -> Option<String> {
        let first = span.first()?;
        let lead_len = first.len() - first.trim_start_matches(OPENERS).len();
        let lead = &first[..lead_len];
        let first_core = &first[lead_len..];
        if !is_plain_alnum(first_core) {
            return None;
        }
        let mut key = alnum_lower(first_core);
        for &middle in &span[1..span.len() - 1] {
            if !is_plain_alnum(middle) {
                return None;
            }
            key.push_str(&alnum_lower(middle));
        }
        let last = *span.last()?;
        let trimmed_last = last.trim_end_matches(|ch: char| {
            matches!(
                ch,
                ',' | '.' | '?' | '!' | ';' | ':' | ')' | ']' | '}' | '"' | '\u{201d}'
            )
        });
        let trail = &last[trimmed_last.len()..];
        let (last_core, possessive) = if let Some(stem) = trimmed_last.strip_suffix("'s") {
            (stem, "'s")
        } else if let Some(stem) = trimmed_last.strip_suffix("\u{2019}s") {
            (stem, "\u{2019}s")
        } else {
            (trimmed_last, "")
        };
        if !is_plain_alnum(last_core) {
            return None;
        }
        key.push_str(&alnum_lower(last_core));
        if key.chars().count() < 5 {
            let mut cores = Vec::with_capacity(span.len());
            cores.push(first_core);
            cores.extend_from_slice(&span[1..span.len() - 1]);
            cores.push(last_core);
            let has_prose_word = cores
                .iter()
                .any(|core| core.chars().count() >= 2 && is_stopword(core));
            let all_single_chars = cores.iter().all(|core| core.chars().count() == 1);
            if has_prose_word || (all_single_chars && cores.len() < 3) {
                return None;
            }
        }
        let canonical = self.by_alnum.get(&key)?;
        Some(format!("{lead}{canonical}{possessive}{trail}"))
    }
}

fn key(term: &str) -> Option<String> {
    if term.contains(char::is_whitespace) || term.contains(['@', '/', '\\', ':']) {
        return None;
    }
    let mixed_case =
        term.chars().skip(1).any(char::is_uppercase) && term.chars().any(char::is_lowercase);
    if !mixed_case && !is_technical(term) && !is_identifier(term) {
        return None;
    }
    let key = alnum_lower(term);
    let len = key.chars().count();
    (len >= 5 || (3..=4).contains(&len) && !is_stopword(&key)).then_some(key)
}

fn is_plain_alnum(token: &str) -> bool {
    !token.is_empty() && token.chars().all(char::is_alphanumeric)
}

fn alnum_lower(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
