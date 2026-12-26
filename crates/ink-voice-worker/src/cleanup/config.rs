//! The model's `runtime.json`. Every weight must be finite and every dimension exact.

use std::collections::HashMap;

use serde::Deserialize;

use super::crf::{ACTION_NAMES, Crf};

pub const PUNCT_NAMES: [&str; 9] = [
    "KEEP_RAW",
    "STRIP_PUNCT",
    "SET_COMMA",
    "SET_PERIOD",
    "SET_QUESTION",
    "SET_EXCLAMATION",
    "SET_COLON",
    "SET_NEWLINE",
    "SET_BULLET",
];
pub const CASE_NAMES: [&str; 4] = ["KEEP_RAW", "CAP_FIRST", "LOWER_FIRST", "ALL_CAPS"];
pub const SPAN_NAMES: [&str; 11] = [
    "O", "B_NUMBER", "I_NUMBER", "B_EMAIL", "I_EMAIL", "B_URL", "I_URL", "B_CODE", "I_CODE",
    "B_UNIT", "I_UNIT",
];

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct Decode {
    pub keep_bias: f64,
    pub min_span_prob: f64,
    pub min_punct_edit_prob: f64,
    pub min_case_edit_prob: f64,
    pub delete_openers: bool,
    pub use_itn: bool,
}

impl Default for Decode {
    fn default() -> Self {
        Self {
            keep_bias: 0.2,
            min_span_prob: 0.5,
            min_punct_edit_prob: 0.95,
            min_case_edit_prob: 0.95,
            delete_openers: false,
            use_itn: true,
        }
    }
}

impl Decode {
    fn is_valid(&self) -> bool {
        self.keep_bias.is_finite()
            && [
                self.min_span_prob,
                self.min_punct_edit_prob,
                self.min_case_edit_prob,
            ]
            .iter()
            .all(|probability| (0.0..=1.0).contains(probability))
    }
}

#[derive(Default, Deserialize)]
struct ByAsr {
    parakeet: Option<Decode>,
}

#[derive(Deserialize)]
pub struct PairReadout {
    /// For each punctuation edit: the word's 64 left values, the next word's 64 right values,
    /// then whether words were deleted between them, whether a comma or dash was heard, and
    /// whether a deleted word ended a sentence.
    pub weight: Vec<Vec<f32>>,
    pub bias: Vec<f32>,
}

impl PairReadout {
    fn is_valid(&self) -> bool {
        self.weight.len() == PUNCT_NAMES.len()
            && self.bias.len() == PUNCT_NAMES.len()
            && self.weight.iter().all(|row| row.len() == 131)
            && self
                .weight
                .iter()
                .flatten()
                .chain(&self.bias)
                .all(|weight| weight.is_finite())
    }
}

#[derive(Deserialize)]
struct Schema {
    heads: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
pub struct Config {
    schema_version: u32,
    pub max_seq_len: usize,
    pub expected_folded_matmuls: usize,
    pub action_crf: Crf<15>,
    pub punct_pair: PairReadout,
    #[serde(default)]
    pub prefix_tokens: bool,
    #[serde(default)]
    decode: Decode,
    #[serde(default)]
    decode_by_asr: ByAsr,
    schema: Schema,
}

impl Config {
    pub fn parse(json: &[u8]) -> Option<Self> {
        let config: Self = serde_json::from_slice(json).ok()?;
        let labelled = [
            ("action", ACTION_NAMES.as_slice()),
            ("punct_edit", PUNCT_NAMES.as_slice()),
            ("case_edit", CASE_NAMES.as_slice()),
            ("span", SPAN_NAMES.as_slice()),
        ]
        .iter()
        .all(|(name, labels)| {
            let found = config.schema.heads.get(*name);
            found.is_some_and(|found| found.iter().eq(labels.iter()))
        });
        (labelled
            && config.schema_version == 3
            && (5..=512).contains(&config.max_seq_len)
            && config.action_crf.is_valid()
            && config.punct_pair.is_valid()
            && config.decode.is_valid()
            && config.decode().is_valid())
        .then_some(config)
    }

    pub fn decode(&self) -> Decode {
        self.decode_by_asr.parakeet.unwrap_or(self.decode)
    }
}
