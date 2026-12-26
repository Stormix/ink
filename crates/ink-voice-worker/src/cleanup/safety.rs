//! Vetoes on what the model may delete. A word it would remove stays when its own context makes it
//! part of the clause: the quotative "like", or "I mean" right after "when". No list of correction
//! cues, guessed pair of fillers or repair of punctuation belongs here.

use super::atoms::cjk;
use super::decode::Action;
use super::itn::{self, norm};
use super::terms::ProtectedTerms;
use super::text::{CLOSERS, ends_terminal, plain, starts_uppercase};

/// Structured tokens must not be repunctuated. Plain integers may change
/// trailing clause punctuation, but remain deletion-protected and case-locked.
pub fn surface_locked(word: &str) -> bool {
    word.chars().any(cjk)
        || word.contains(['。', '、', '，', '！', '？', '：', '；'])
        || word.contains(['@', '/', '\\', '_', '`', '-'])
        || word.starts_with("--")
        || word.chars().any(char::is_numeric) && !norm(word).chars().all(|c| c.is_ascii_digit())
        || word
            .chars()
            .zip(word.chars().skip(1))
            .any(|(a, b)| a.is_lowercase() && b.is_uppercase())
        || word.contains('.')
            && word
                .split('.')
                .filter(|p| p.chars().any(char::is_alphanumeric))
                .count()
                > 1
}

pub fn case_locked(word: &str) -> bool {
    surface_locked(word) || word.chars().any(char::is_numeric)
}

fn is_vocal_backchannel(bare: &str) -> bool {
    matches!(bare, "uh-huh" | "mm-hmm" | "mm-hm" | "uh-uh")
}

fn is_negation(bare: &str) -> bool {
    matches!(
        bare,
        "no" | "not"
            | "never"
            | "none"
            | "nothing"
            | "nobody"
            | "cannot"
            | "neither"
            | "nor"
            | "without"
    ) || bare.ends_with("n't")
}

fn protected(word: &str, terms: &ProtectedTerms) -> bool {
    let bare = plain(word);
    if is_vocal_backchannel(&bare) {
        return terms.contains(word);
    }
    terms.contains(word)
        || case_locked(word)
        || word.chars().any(cjk)
        || word.contains('-')
        || is_negation(&bare)
}

/// "She was like we should wait", never "was like super flaky".
fn quotative(words: &[&str], i: usize) -> bool {
    if i == 0 || i + 1 == words.len() || norm(words[i]) != "like" {
        return false;
    }
    let left = plain(words[i - 1]);
    let right = plain(words[i + 1]);
    matches!(
        left.as_str(),
        "am" | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "i'm"
            | "he's"
            | "she's"
            | "it's"
            | "we're"
            | "they're"
            | "you're"
            | "say"
            | "says"
            | "said"
            | "go"
            | "goes"
            | "went"
    ) && (words[i + 1].starts_with(['"', '“', '‘'])
        || matches!(
            right.as_str(),
            "i" | "we"
                | "you"
                | "he"
                | "she"
                | "they"
                | "it"
                | "let's"
                | "wait"
                | "stop"
                | "hey"
                | "wow"
                | "oh"
                | "what"
                | "why"
                | "how"
        ))
}

/// The start of a filler-tagged "I mean" that is the subject and verb of a
/// subordinate clause ("when I mean best flight", "what I mean is"), never a
/// discourse filler. Any punctuation after the subordinator ("when, I mean,")
/// leaves it a filler.
fn subordinate_i_mean(words: &[&str], actions: &[Action], i: usize) -> bool {
    i > 0
        && i + 1 < words.len()
        && actions[i] == Action::Filler
        && actions[i + 1] == Action::Filler
        && norm(words[i]) == "i"
        && norm(words[i + 1]) == "mean"
        && words[i - 1].ends_with(char::is_alphanumeric)
        && matches!(
            norm(words[i - 1]).as_str(),
            "when" | "whenever" | "what" | "whatever" | "if"
        )
}

/// The start of an "I mean" that corrects what came before it ("add twenty, I mean four"). Without
/// it both would stand side by side.
fn correcting_i_mean(words: &[&str], actions: &[Action], i: usize) -> bool {
    i > 0
        && i + 2 < words.len()
        && actions[i] == Action::Filler
        && actions[i + 1] == Action::Filler
        && norm(words[i]) == "i"
        && norm(words[i + 1]) == "mean"
        && !ends_terminal(words[i - 1])
}

/// Whether a false start has a word that isn't said again right after it. Then it may be an
/// instruction of its own: "show the grid, hide the grid".
fn loses_words(words: &[&str], actions: &[Action], start: usize, end: usize) -> bool {
    let after = &words[end..words.len().min(end + 2 * (end - start) + 2)];
    (start..end).any(|i| {
        let word = norm(words[i]);
        actions[i] == Action::Restart
            && !matches!(word.as_str(), "a" | "an" | "the")
            && !after.iter().any(|next| norm(next) == word)
    })
}

/// Text for the design rather than speech: "should say sorry, we are closed", "the Like button".
fn quoted(words: &[&str], actions: &[Action], start: usize, i: usize) -> bool {
    let says = matches!(norm(words[i]).as_str(), "say" | "says" | "read" | "reads");
    let named = i > 0 && words[i].starts_with("Like") && !ends_terminal(words[i - 1]);
    named || i == start && says && actions[i] == Action::Correction
}

/// Emphatic auxiliary or transitive verb `"like"` (`"I do like the..."`,
/// `"I kind of do like being..."`, `"you actually like it"`), never filler `"like"`.
fn grammatical_verb_like(words: &[&str], i: usize) -> bool {
    if i == 0 || i + 1 >= words.len() || norm(words[i]) != "like" {
        return false;
    }
    let prev_raw = words[i - 1];
    if !prev_raw.ends_with(|c: char| c.is_alphanumeric() || c == '\'' || c == '’') {
        return false;
    }
    let left = plain(prev_raw);
    let right = plain(words[i + 1]);
    let is_gerund = right.len() >= 5
        && right.ends_with("ing")
        && !matches!(
            right.as_str(),
            "anything" | "everything" | "nothing" | "something"
        );
    let is_definite_obj_or_gerund = is_gerund
        || matches!(
            right.as_str(),
            "the"
                | "this"
                | "that"
                | "these"
                | "those"
                | "it"
                | "them"
                | "him"
                | "her"
                | "us"
                | "me"
                | "you"
                | "my"
                | "our"
                | "your"
                | "his"
                | "its"
                | "their"
        );
    let is_any_np_or_gerund = is_definite_obj_or_gerund || matches!(right.as_str(), "a" | "an");
    let prev2 = i
        .checked_sub(2)
        .filter(|&p| words[p].ends_with(|c: char| c.is_alphanumeric() || c == '\'' || c == '’'))
        .map(|p| plain(words[p]));

    match left.as_str() {
        "don't" | "doesn't" | "didn't" => is_any_np_or_gerund,
        "do" | "does" | "did" => {
            is_definite_obj_or_gerund
                && prev2.as_deref().is_some_and(|p2| {
                    !matches!(
                        p2,
                        "to" | "let's"
                            | "lets"
                            | "can"
                            | "could"
                            | "will"
                            | "would"
                            | "shall"
                            | "should"
                            | "may"
                            | "might"
                            | "must"
                    )
                })
        }
        "actually" | "really" => {
            is_any_np_or_gerund
                && prev2
                    .as_deref()
                    .is_some_and(|p2| matches!(p2, "i" | "you" | "we" | "they" | "who"))
        }
        _ => false,
    }
}

fn idiomatic_la_la(words: &[&str], i: usize) -> bool {
    norm(words[i]) == "la"
        && (i + 1 < words.len() && norm(words[i + 1]) == "la"
            || i > 0 && norm(words[i - 1]) == "la")
}

/// Comma-separated `[object, subject]` pronoun boundary (`"Archive all that, that sounds good"`,
/// `"drop it, it works"`), never a subject or complementizer stutter.
fn clause_boundary_repeat(words: &[&str], start: usize, end: usize) -> bool {
    if end - start != 1 || start == 0 || end + 1 >= words.len() {
        return false;
    }
    let word = words[start];
    if !word.ends_with(',') {
        return false;
    }
    let bare = norm(word);
    if !matches!(bare.as_str(), "it" | "that" | "this") || norm(words[end]) != bare {
        return false;
    }
    let prev_raw = words[start - 1];
    if !prev_raw.ends_with(|c: char| c.is_alphanumeric()) {
        return false;
    }
    let prev = norm(prev_raw);
    if matches!(
        prev.as_str(),
        "and"
            | "but"
            | "or"
            | "nor"
            | "so"
            | "yet"
            | "if"
            | "when"
            | "whenever"
            | "while"
            | "because"
            | "since"
            | "although"
            | "though"
            | "unless"
            | "until"
            | "whereas"
            | "whether"
            | "where"
            | "i"
            | "you"
            | "he"
            | "she"
            | "we"
            | "they"
            | "who"
            | "the"
            | "a"
            | "an"
            | "am"
            | "is"
            | "are"
            | "was"
            | "were"
    ) {
        return false;
    }
    if start == 1
        && matches!(
            prev.as_str(),
            "at" | "by" | "for" | "from" | "in" | "of" | "on" | "to" | "with"
        )
    {
        return false;
    }
    let next2 = plain(words[end + 1]);
    !matches!(
        next2.as_str(),
        "i" | "you"
            | "he"
            | "she"
            | "we"
            | "they"
            | "the"
            | "a"
            | "an"
            | "my"
            | "our"
            | "your"
            | "his"
            | "her"
            | "their"
    )
}

fn clause_final_actually(words: &[&str], actions: &[Action], start: usize, end: usize) -> bool {
    end - start >= 2
        && (start..end).any(|i| actions[i] == Action::Correction)
        && norm(words[end - 1]) == "actually"
        && (end == words.len()
            || ends_terminal(words[end - 1])
            || words[end - 1]
                .trim_end_matches(CLOSERS)
                .ends_with([';', ':']))
}

fn paired_replacement_allows(
    words: &[&str],
    start: usize,
    end: usize,
    i: usize,
    terms: &ProtectedTerms,
) -> bool {
    if end >= words.len() {
        return false;
    }
    let word = words[i];
    let bare = plain(word);
    let right = words[end];
    let right_bare = plain(right);
    if is_negation(&bare) {
        let cue_no = bare == "no"
            && !matches!(
                right_bare.as_str(),
                "what" | "why" | "how" | "where" | "who" | "when"
            )
            && (start..end).any(|j| {
                matches!(
                    norm(words[j]).as_str(),
                    "wait" | "sorry" | "mean" | "meant" | "instead" | "rather"
                )
            });
        if !cue_no && !is_negation(&right_bare) {
            return false;
        }
    }
    if word.chars().any(char::is_numeric)
        && !right.chars().any(char::is_numeric)
        && itn::number(&[right]).is_none()
    {
        return false;
    }
    if word.chars().any(cjk) && !right.chars().any(cjk) {
        return false;
    }
    if (surface_locked(word) || word.contains('-'))
        && !surface_locked(right)
        && !right.contains('-')
        && !(starts_uppercase(word) && starts_uppercase(right))
    {
        return false;
    }
    if terms.contains(word)
        && !terms.contains(right)
        && !surface_locked(right)
        && !(starts_uppercase(word) && starts_uppercase(right))
    {
        return false;
    }
    true
}

/// Marks tokens in `start..end` covered by a stacked or suffix lexical repeat
/// of `words[end..]` (allowing model-tagged filler bridges, e.g.
/// `"can't we [uh] can't we"` and `"[I,] [I don't,] I don't"`).
fn repeated_mask(words: &[&str], actions: &[Action], start: usize, end: usize) -> Vec<bool> {
    let len = end - start;
    let mut valid_tail = vec![false; len + 1];
    let mut step_end = vec![None; len];
    valid_tail[len] = true;
    for off in (0..len).rev() {
        let idx = start + off;
        if actions[idx] == Action::Filler && valid_tail[off + 1] {
            valid_tail[off] = true;
            step_end[off] = Some((off + 1, false));
            continue;
        }
        for next_off in (off + 1..=len).rev() {
            if !valid_tail[next_off] {
                continue;
            }
            let n = next_off - off;
            if end + n <= words.len()
                && actions[end..end + n].iter().all(|a| !a.is_delete())
                && words[idx..start + next_off]
                    .iter()
                    .zip(&words[end..end + n])
                    .all(|(a, b)| !norm(a).is_empty() && norm(a) == norm(b))
                && !(n == 1 && matches!(norm(words[idx]).as_str(), "no" | "not" | "never"))
            {
                valid_tail[off] = true;
                step_end[off] = Some((next_off, true));
                break;
            }
        }
    }
    let mut mask = vec![false; len];
    if let Some(mut cur) = (0..len).find(|&off| valid_tail[off]) {
        while let Some((next_off, is_rep)) = step_end.get(cur).copied().flatten() {
            if is_rep {
                mask[cur..next_off].fill(true);
            }
            cur = next_off;
        }
    }
    mask
}

/// Keeps a whole gap when a protected word would be lost with it. `paired` marks the words of a
/// correction: what was taken back, and the cue that says so.
pub fn enforce(words: &[&str], actions: &mut [Action], paired: &[bool], terms: &ProtectedTerms) {
    let mut start = 0;
    while start < actions.len() {
        if !actions[start].is_delete() {
            start += 1;
            continue;
        }
        // Evaluate leading fillers/openers separately from an adjacent restart
        // or correction so a protected token in one never vetoes the other.
        let end = if matches!(actions[start], Action::Filler | Action::Opener) {
            let kind = actions[start];
            (start..actions.len())
                .find(|&i| actions[i] != kind)
                .unwrap_or(actions.len())
        } else {
            (start..actions.len())
                .find(|&i| !actions[i].is_delete())
                .unwrap_or(actions.len())
        };
        let prev_kept = (0..start).rev().find(|&p| !actions[p].is_delete());
        if prev_kept.is_some_and(|p| !ends_terminal(words[p]))
            && let Some(term_idx) = (start..end).find(|&i| ends_terminal(words[i]))
            && !(start..=term_idx).all(|i| actions[i] == Action::Filler)
        {
            let n = term_idx + 1 - start;
            let exact_repeat = end + n <= words.len()
                && actions[end..end + n].iter().all(|a| !a.is_delete())
                && words[start..=term_idx]
                    .iter()
                    .zip(&words[end..end + n])
                    .all(|(a, b)| !norm(a).is_empty() && norm(a) == norm(b))
                && !(n == 1
                    && (matches!(norm(words[start]).as_str(), "no" | "not" | "never")
                        || !ends_terminal(words[end])));
            if !exact_repeat {
                actions[start..=term_idx].fill(Action::Keep);
                start = term_idx + 1;
                continue;
            }
        }
        let span_paired = start == 0 || !paired[start - 1] || actions[start - 1].is_delete();
        let repeated = repeated_mask(words, actions, start, end);
        let veto = loses_words(words, actions, start, end)
            || clause_final_actually(words, actions, start, end)
            || clause_boundary_repeat(words, start, end)
            || (start..end).any(|i| {
                (quotative(words, i) || grammatical_verb_like(words, i)) && actions[i].is_delete()
                    || idiomatic_la_la(words, i)
                    || quoted(words, actions, start, i)
                    || !repeated[i - start]
                        && protected(words[i], terms)
                        && !(span_paired
                            && paired[i]
                            && paired_replacement_allows(words, start, end, i, terms))
            });
        if veto {
            actions[start..end].fill(Action::Keep);
        } else {
            // Only the two words return; other fillers in the run still go.
            for i in start..end {
                if subordinate_i_mean(words, actions, i) || correcting_i_mean(words, actions, i) {
                    actions[i..i + 2].fill(Action::Keep);
                }
            }
        }
        start = end;
    }
    if actions.iter().all(|a| a.is_delete()) {
        actions.fill(Action::Keep);
    }
}
