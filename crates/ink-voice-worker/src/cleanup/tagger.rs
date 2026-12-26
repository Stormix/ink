//! Reads dictated lines with the model and writes them cleaned.

use std::path::Path;
use std::time::{Duration, Instant};

use super::atoms::Atoms;
use super::bpe::{Bpe, Window};
use super::bundle::Bundle;
use super::compound::Compounds;
use super::config::Config;
use super::decode::{Logits, decode};
use super::model::Model;
use super::terms::ProtectedTerms;
use super::{dev, email};

/// The deadline is only checked between windows, so each one is kept short.
const MAX_TOKENS: usize = 256;
const OVERLAP: usize = 16;

/// The first run is several times slower than the next, so it happens while loading.
const WARM_UP: &str =
    "Um, so I was going to send the notes at two thirty, actually let's meet tomorrow.";

pub struct Tagger {
    bpe: Bpe,
    config: Config,
    model: Model,
    /// The tokens that say which recogniser wrote the text, and for what kind of writing.
    prefix: Vec<i32>,
}

impl Tagger {
    pub fn load(archive: &Path) -> Option<Self> {
        let bundle = Bundle::read(archive)?;
        let config = Config::parse(&bundle.runtime)?;
        let bpe = Bpe::from_json(&bundle.tokenizer)?;
        let prefix = if config.prefix_tokens {
            vec![bpe.added("<asr:parakeet>")?, bpe.added("<style:prose>")?]
        } else {
            Vec::new()
        };
        let model = Model::load(&bundle.model, config.expected_folded_matmuls)?;
        let tagger = Self {
            bpe,
            config,
            model,
            prefix,
        };
        tagger.clean(WARM_UP, &[], Instant::now() + Duration::from_secs(60))?;
        Some(tagger)
    }

    pub fn clean(&self, text: &str, terms: &[String], deadline: Instant) -> Option<String> {
        clean(text, terms, &self.config, |words| {
            self.score(words, deadline)
        })
    }

    fn score(&self, words: &[String], deadline: Instant) -> Option<Vec<Logits>> {
        let max = self.config.max_seq_len.min(MAX_TOKENS);
        let windows = self.bpe.windows(words, max, &self.prefix, OVERLAP);
        stitch(&windows, words.len(), |ids| {
            if Instant::now() >= deadline {
                return None;
            }
            self.model.run(ids)
        })
    }
}

/// Each line is cleaned on its own and keeps the space around it. When one line can't be read,
/// none is changed.
fn clean(
    text: &str,
    terms: &[String],
    config: &Config,
    mut score: impl FnMut(&[String]) -> Option<Vec<Logits>>,
) -> Option<String> {
    let terms = || terms.iter().map(String::as_str);
    let protected = ProtectedTerms::new(terms());
    let compounds = Compounds::new(terms());
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                return Some(line.to_owned());
            }
            let atoms = Atoms::new(line);
            let logits = score(&atoms.model_words())?;
            let cleaned = decode(&atoms, &logits, config, &protected)?;
            (!cleaned.trim().is_empty()).then(|| compounds.join(&cleaned))
        })
        .collect::<Option<_>>()?;
    let text = email::join_spoken_at(&lines.join("\n"));
    Some(dev::join_tokens(&email::match_spoken_names(&text)))
}

/// Each word's scores at its first token, from the window that holds it furthest from an edge.
fn stitch(
    windows: &[Window],
    count: usize,
    mut run: impl FnMut(&[i32]) -> Option<Vec<Logits>>,
) -> Option<Vec<Logits>> {
    let mut best: Vec<Option<(usize, Logits)>> = vec![None; count];
    for window in windows {
        let scores = run(&window.input_ids)?;
        for (local, &at) in window.first.iter().enumerate() {
            let margin = local.min(window.first.len() - 1 - local) + 1;
            let best = &mut best[window.start + local];
            if best.as_ref().is_none_or(|(found, _)| margin > *found) {
                *best = Some((margin, scores.get(at)?.clone()));
            }
        }
    }
    best.into_iter()
        .map(|best| best.map(|(_, logits)| logits))
        .collect()
}
