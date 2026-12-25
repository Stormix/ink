//! Turns the model's scores into a cleaned line.

use super::atoms::Atoms;
use super::config::Config;
use super::terms::ProtectedTerms;
use super::{crf, render, safety};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Keep,
    Opener,
    Filler,
    Restart,
    Correction,
}

impl Action {
    fn of(state: usize) -> Self {
        match state {
            0 => Self::Keep,
            1 | 2 => Self::Opener,
            3..=6 => Self::Filler,
            7..=10 => Self::Restart,
            _ => Self::Correction,
        }
    }

    pub fn is_delete(self) -> bool {
        self != Self::Keep
    }
}

/// How many values the model gives each token, output by output.
pub const WIDTHS: [usize; 5] = [15, 64, 64, 4, 11];

#[derive(Clone, Debug)]
pub struct Logits {
    pub action: [f32; 15],
    pub left: [f32; 64],
    pub right: [f32; 64],
    pub case: [f32; 4],
    pub span: [f32; 11],
}

impl Logits {
    pub fn from_heads(heads: &[Vec<f32>], count: usize) -> Option<Vec<Self>> {
        fn row<const N: usize>(head: &[f32], i: usize) -> [f32; N] {
            std::array::from_fn(|j| head[i * N + j])
        }
        let [action, left, right, case, span] = heads else {
            return None;
        };
        let fits = heads.iter().zip(WIDTHS).all(|(head, width)| {
            head.len() == count * width && head.iter().all(|value| value.is_finite())
        });
        fits.then(|| {
            (0..count)
                .map(|i| Self {
                    action: row(action, i),
                    left: row(left, i),
                    right: row(right, i),
                    case: row(case, i),
                    span: row(span, i),
                })
                .collect()
        })
    }
}

pub fn decode(
    atoms: &Atoms<'_>,
    logits: &[Logits],
    config: &Config,
    terms: &ProtectedTerms,
) -> Option<String> {
    if atoms.items.len() != logits.len() {
        return None;
    }
    let settings = config.decode();
    let mut emissions: Vec<_> = logits.iter().map(|row| row.action).collect();
    if !settings.delete_openers {
        for row in &mut emissions {
            row[1] = f32::NEG_INFINITY;
            row[2] = f32::NEG_INFINITY;
        }
    }
    let states = crf::action_crf(&config.action_crf, settings.keep_bias)
        .gated(&emissions, settings.min_span_prob);
    let spans: Vec<_> = logits.iter().map(|row| row.span).collect();
    let spans = crf::span_crf().gated_spans(&spans, settings.min_span_prob);
    let mut actions: Vec<_> = states.iter().map(|&state| Action::of(state)).collect();
    let paired: Vec<_> = states.iter().map(|&state| state >= 11).collect();
    let words: Vec<_> = atoms.items.iter().map(|atom| atom.core).collect();
    safety::enforce(&words, &mut actions, &paired, terms);
    Some(
        render::Line {
            atoms,
            logits,
            actions: &actions,
            spans: &spans,
            pair: &config.punct_pair,
            settings,
        }
        .render(),
    )
}
