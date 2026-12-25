//! Writes the words that stay. Only edits the model is sure of change what was heard.

use super::atoms::{Atoms, cjk};
use super::config::{Decode, PairReadout};
use super::decode::{Action, Logits};
use super::itn::{self, Kind, norm};
use super::text::{CLOSERS, ends_terminal, plain, starts_uppercase, unclosed};
use super::{cli, clock, safety};

pub struct Line<'a> {
    pub atoms: &'a Atoms<'a>,
    pub logits: &'a [Logits],
    pub actions: &'a [Action],
    pub spans: &'a [usize],
    pub pair: &'a PairReadout,
    pub settings: Decode,
}

/// The kept atoms `first..=last`, written as one word.
struct Piece {
    core: String,
    first: usize,
    last: usize,
}

/// What the words written so far mean for the next one.
struct Before {
    ended_sentence: bool,
    ended_prose: bool,
    clause_has_wh: bool,
    last: Option<usize>,
}

impl Line<'_> {
    pub fn render(&self) -> String {
        let kept: Vec<usize> = (0..self.actions.len())
            .filter(|&i| !self.actions[i].is_delete())
            .collect();
        let mut out = self.atoms.leading.to_owned();
        let mut before = Before {
            ended_sentence: true,
            ended_prose: true,
            clause_has_wh: false,
            last: None,
        };
        let mut at = 0;
        while at < kept.len() {
            let piece = self.piece(&kept[at..], before.last);
            at += piece.last + 1 - piece.first;
            before.clause_has_wh |= self.cores(&piece).any(|core| {
                matches!(
                    norm(core).as_str(),
                    "what" | "which" | "who" | "whom" | "where" | "whatever" | "whichever"
                )
            });
            let next = kept.get(at).copied();
            let next_core = next.map(|next| self.core(next));
            let punct = self.punct_edit(&piece, next, &before);
            let cased = casing(&piece.core, self.case_edit(&piece, next_core, &before));
            let trailing = if next.is_none() {
                self.atoms.items.last()
            } else {
                self.atoms.items.get(piece.last)
            };
            let trailing = trailing.map_or("", |atom| atom.trailing_sep);
            let (core, sep) = punctuation(&cased, trailing, punct, next_core);
            before.ended_prose = sep.contains('\n') || ends_terminal(&core);
            before.ended_sentence = before.ended_prose || unclosed(&core).ends_with([':', '：']);
            if before.ended_sentence {
                before.clause_has_wh = false;
            }
            before.last = Some(piece.last);
            out.push_str(&core);
            out.push_str(&sep);
        }
        if self.settings.use_itn {
            clock::format_text(&out)
        } else {
            out
        }
    }

    fn core(&self, i: usize) -> &str {
        self.atoms.items[i].core
    }

    fn cores(&self, piece: &Piece) -> impl Iterator<Item = &str> {
        self.atoms.items[piece.first..=piece.last]
            .iter()
            .map(|atom| atom.core)
    }

    /// The next word to write. A tagged span is formatted only when all of it stays.
    fn piece(&self, kept: &[usize], prev: Option<usize>) -> Piece {
        let first = kept[0];
        let span = self.spans[first];
        if self.settings.use_itn && span % 2 == 1 {
            let kind =
                [Kind::Number, Kind::Email, Kind::Url, Kind::Code, Kind::Unit][(span - 1) / 2];
            let inside = self.spans[first + 1..]
                .iter()
                .take_while(|&&s| s == span + 1);
            let end = first + 1 + inside.count();
            let words: Vec<_> = (first..end).map(|i| self.core(i)).collect();
            let prev = prev.map(|i| self.core(i));
            let next = kept.get(end - first).map(|&i| self.core(i));
            if !self.actions[first..end].iter().any(|a| a.is_delete())
                && let Some(core) = itn::format(kind, &words, prev, next)
            {
                return Piece {
                    core,
                    first,
                    last: end - 1,
                };
            }
        }
        Piece {
            core: self.core(first).to_owned(),
            first,
            last: first,
        }
    }

    /// The punctuation edit between a word and the next one kept. Parakeet's own punctuation
    /// stays, except where words between the two were deleted.
    fn punct_edit(&self, piece: &Piece, next: Option<usize>, before: &Before) -> usize {
        if safety::surface_locked(&piece.core) || self.cores(piece).any(safety::surface_locked) {
            return 0;
        }
        let i = piece.last;
        let atom = self.atoms.items[i];
        let right = next.unwrap_or(self.actions.len());
        let seam = right > i + 1;
        let punctuated = atom.dashed()
            || atom
                .core
                .trim_end_matches(CLOSERS)
                .ends_with([',', '.', '?', '!', ';', ':']);
        let mut features = [0_f32; 131];
        features[..64].copy_from_slice(&self.logits[i].left);
        if let Some(next) = next {
            features[64..128].copy_from_slice(&self.logits[next].right);
        }
        features[128] = f32::from(seam);
        features[129] = f32::from(atom.core.ends_with(',') || atom.dashed());
        features[130] = f32::from((i + 1..right).any(|deleted| {
            self.core(deleted)
                .trim_end_matches(CLOSERS)
                .ends_with(['.', '?', '!'])
        }));
        let scores: [f32; 9] = std::array::from_fn(|edit| {
            let allowed = match edit {
                0 => true,
                2..=4 => seam || !punctuated,
                7 | 8 => seam && next.is_some(),
                _ => seam,
            };
            if !allowed {
                return f32::NEG_INFINITY;
            }
            let weights = self.pair.weight[edit].iter().zip(features);
            self.pair.bias[edit] + weights.map(|(weight, x)| weight * x).sum::<f32>()
        });
        let edit = winner(&scores, self.settings.min_punct_edit_prob);
        if !seam
            && matches!(edit, 3 | 4)
            && next.is_some_and(|next| dangles(atom.core, self.core(next), before))
        {
            return 0;
        }
        edit
    }

    fn case_edit(&self, piece: &Piece, next: Option<&str>, before: &Before) -> usize {
        if safety::case_locked(&piece.core) || self.cores(piece).any(safety::case_locked) {
            return 0;
        }
        let edit = winner(
            &self.logits[piece.first].case,
            self.settings.min_case_edit_prob,
        );
        let stays_lower = cli::stays_lowercase(&piece.core, next);
        let deleted = before.last.map_or(0, |last| last + 1)..piece.first;
        if before.ended_prose
            && edit != 3
            && !stays_lower
            && deleted.into_iter().any(|i| starts_uppercase(self.core(i)))
        {
            return 1;
        }
        if edit == 1 && (!before.ended_sentence || stays_lower) {
            return 0;
        }
        edit
    }
}

/// The likeliest edit, or none when it is less likely than `floor`.
fn winner(logits: &[f32], floor: f64) -> usize {
    let peak = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let best = logits.iter().position(|&v| v == peak).unwrap_or(0);
    let total: f64 = logits.iter().map(|&v| f64::from(v - peak).exp()).sum();
    if total.recip() >= floor { best } else { 0 }
}

/// Edits 1 and 2 change only the first character, 3 the whole word.
fn casing(raw: &str, edit: usize) -> String {
    let mut chars = raw.chars();
    let Some(ch) = chars.next() else {
        return String::new();
    };
    match edit {
        1 => ch.to_uppercase().chain(chars).collect(),
        2 => ch.to_lowercase().chain(chars).collect(),
        3 => raw.to_uppercase(),
        _ => raw.to_owned(),
    }
}

/// `edit` counts through `config::PUNCT_NAMES`.
fn punctuation(core: &str, sep: &str, edit: usize, next: Option<&str>) -> (String, String) {
    if edit == 0 {
        return (core.into(), sep.into());
    }
    let end = core.trim_end_matches(CLOSERS).len();
    let bare = core[..end].trim_end_matches([',', '.', '?', '!', ';', ':', '—', '–']);
    let mark = ["", "", ",", ".", "?", "!", ":", "", ""][edit];
    let gap = match edit {
        7 => "\n".into(),
        8 => "\n- ".into(),
        _ => {
            let gap = sep.replace(['—', '–', '-'], "");
            let spaced = next.is_some_and(|next| !next.starts_with(cjk) && !bare.ends_with(cjk));
            if gap.is_empty() && !sep.is_empty() && spaced {
                " ".into()
            } else {
                gap
            }
        }
    };
    (format!("{bare}{mark}{}", &core[end..]), gap)
}

/// Whether a sentence can't end after `left`: an article, or a preposition before an auxiliary
/// when no question word lets the clause end on one ("what is this used for").
fn dangles(left: &str, right: &str, before: &Before) -> bool {
    let word = norm(left);
    if matches!(word.as_str(), "the" | "an") || left == "a" || before.ended_sentence && left == "A"
    {
        return true;
    }
    !before.clause_has_wh
        && matches!(
            word.as_str(),
            "about"
                | "against"
                | "among"
                | "at"
                | "between"
                | "by"
                | "despite"
                | "during"
                | "for"
                | "from"
                | "in"
                | "into"
                | "of"
                | "on"
                | "onto"
                | "through"
                | "to"
                | "toward"
                | "towards"
                | "under"
                | "upon"
                | "via"
                | "with"
                | "within"
                | "without"
        )
        && matches!(
            plain(right).as_str(),
            "am" | "is"
                | "are"
                | "was"
                | "were"
                | "be"
                | "isn't"
                | "aren't"
                | "wasn't"
                | "weren't"
                | "do"
                | "does"
                | "did"
                | "don't"
                | "doesn't"
                | "didn't"
                | "have"
                | "has"
                | "had"
                | "haven't"
                | "hasn't"
                | "hadn't"
                | "can"
                | "can't"
                | "cannot"
                | "could"
                | "couldn't"
                | "should"
                | "shouldn't"
                | "would"
                | "wouldn't"
                | "will"
                | "won't"
                | "shall"
                | "may"
                | "might"
                | "must"
        )
}
