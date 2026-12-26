//! Tidies English dictation and finds its place in a draft that may have changed meanwhile.
//!
//! The rules are adapted from T3 Code's `voice-input/controller.ts` and `speech/fillerWords.ts`.

use std::ops::Range;

/// A draft as it was when the recording started.
#[derive(Clone, Debug)]
pub struct Before {
    pub text: String,
    pub selection: Range<usize>,
}

/// An edit that puts dictation into a draft. Offsets are bytes.
#[derive(Debug, PartialEq, Eq)]
pub struct Insertion {
    /// What `text` replaces.
    pub at: Range<usize>,
    pub text: String,
    /// The selection afterwards.
    pub selection: Range<usize>,
}

impl Before {
    /// Where `spoken` goes in the draft as it is now. Text typed since the recording started is
    /// never replaced, and neither is a draft that was selected as a whole.
    pub fn place(&self, now: &str, selection: Range<usize>, spoken: &str) -> Insertion {
        let same = now == self.text;
        let whole = |range: &Range<usize>| !now.is_empty() && *range == (0..now.len());
        let keep = same && whole(&self.selection);
        let end = if same {
            self.selection.end
        } else {
            // Repeated text makes the place of an edit ambiguous, so go after both candidates.
            let end = self.selection.end;
            follow(&self.text, now, end, false).max(follow(&self.text, now, end, true))
        };
        let at = if same && !keep {
            self.selection.clone()
        } else {
            end..end
        };
        let text = if at.is_empty() {
            space(&now[..at.start], spoken, &now[at.end..])
        } else {
            spoken.to_owned()
        };
        let after = at.start + text.len();
        let moved = |position: usize| after + position.saturating_sub(at.end);
        let selection = if keep && whole(&selection) {
            after..after
        } else if selection.start >= at.start {
            moved(selection.start)..moved(selection.end)
        } else if selection.end <= at.start {
            selection
        } else {
            // Around the new text, where the next key would erase it.
            after..after
        };
        Insertion {
            at,
            text,
            selection,
        }
    }
}

/// Where `position` in `old` is in `new`, after anything inserted there.
fn follow(old: &str, new: &str, position: usize, tail_first: bool) -> usize {
    let head = |old: &str, new: &str| -> usize {
        let pairs = old.chars().zip(new.chars());
        pairs
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum()
    };
    let tail = |old: &str, new: &str| -> usize {
        let pairs = old.chars().rev().zip(new.chars().rev());
        pairs
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum()
    };
    let (start, end) = if tail_first {
        let end = tail(old, new);
        (head(&old[..old.len() - end], &new[..new.len() - end]), end)
    } else {
        let start = head(old, new);
        (start, tail(&old[start..], &new[start..]))
    };
    if position < start {
        position
    } else if position >= old.len() - end {
        position + new.len() - old.len()
    } else {
        new.len() - end
    }
}

fn space(left: &str, spoken: &str, right: &str) -> String {
    let (before, after) = (left.chars().next_back(), right.chars().next());
    let closes = |c: char| c.is_alphanumeric() || ".!?,:;)]}'\"”’…".contains(c);
    let opens = |c: char| c.is_alphanumeric() || "([{'\"“‘".contains(c);
    let lead = before.is_some_and(closes) && after.is_none_or(char::is_whitespace);
    let trail = after.is_some_and(opens) && before.is_none_or(char::is_whitespace);
    let gap = |on: bool| if on { " " } else { "" };
    format!("{}{spoken}{}", gap(lead), gap(trail))
}

const FILLERS: &[&str] = &[
    "uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm", "um", "ah", "eh",
];

/// Leaves out hesitations. Empty when nothing else was said.
pub fn tidy(text: &str) -> String {
    let mut out = String::new();
    // A sentence that starts with a filler starts with the next word instead.
    let mut starts = false;
    for word in text.split_whitespace() {
        let bare = word.trim_end_matches([',', '.', '?', '!', '…', ';', ':']);
        if FILLERS.contains(&bare.to_lowercase().as_str()) {
            let ending = word[bare.len()..].trim_start_matches(',');
            let sentence = out.is_empty() || out.ends_with(['.', '?', '!', '…']);
            if sentence {
                starts |= bare.starts_with(char::is_uppercase);
            } else if !ending.is_empty() {
                out.truncate(out.trim_end_matches([',', ';', ':']).len());
                out.push_str(ending);
            }
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if std::mem::take(&mut starts) => {
                out.extend(first.to_uppercase());
                out.push_str(letters.as_str());
            }
            _ => out.push_str(word),
        }
    }
    out
}
