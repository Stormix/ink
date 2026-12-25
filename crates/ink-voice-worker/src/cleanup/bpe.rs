//! The model's tokenizer: Hugging Face's byte-level BPE, read from its `tokenizer.json`.
//!
//! The model learned from words given one at a time, so each word is encoded on its own.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use super::itn::regex;

/// GPT-2's pattern without its whitespace branches: a word holds no whitespace.
static PIECES: LazyLock<Regex> =
    LazyLock::new(|| regex(r"'s|'t|'re|'ve|'m|'ll|'d| ?\p{L}+| ?\p{N}+| ?[^\s\p{L}\p{N}]+|\s+"));

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    added_tokens: Vec<Added>,
    normalizer: Option<Normalizer>,
    pre_tokenizer: Option<PreTokenizer>,
    model: Model,
}

#[derive(Deserialize)]
struct Added {
    id: u32,
    content: String,
}

#[derive(Deserialize)]
struct Normalizer {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct PreTokenizer {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    add_prefix_space: bool,
    #[serde(default = "yes")]
    use_regex: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
struct Model {
    #[serde(rename = "type")]
    kind: String,
    vocab: HashMap<String, u32>,
    merges: Vec<Merge>,
}

/// Newer files write a merge as a pair, older ones as "a b".
#[derive(Deserialize)]
#[serde(untagged)]
enum Merge {
    Pair([String; 2]),
    Joined(String),
}

pub struct Bpe {
    /// Each pair of ids that merges: its rank, and the id it becomes.
    merges: HashMap<(u32, u32), (usize, u32)>,
    /// A vocabulary may leave out bytes that UTF-8 never holds.
    bytes: [Option<u32>; 256],
    /// Longest first.
    added: Vec<(String, u32)>,
    cls: i32,
    sep: i32,
}

/// As many whole words as one run of the model reads.
#[derive(Debug)]
pub struct Window {
    /// The line's word that it starts with.
    pub start: usize,
    pub input_ids: Vec<i32>,
    /// Where each word's first token is in `input_ids`.
    pub first: Vec<usize>,
}

/// GPT-2's map from bytes to printable characters.
fn byte_chars() -> [char; 256] {
    let mut next = (256_u32..).filter_map(char::from_u32);
    std::array::from_fn(|byte| match byte as u8 {
        byte @ (b'!'..=b'~' | 0xA1..=0xAC | 0xAE..=0xFF) => char::from(byte),
        _ => next.next().unwrap_or_default(),
    })
}

impl Bpe {
    /// Refuses a tokenizer it would not encode the way the model was trained.
    pub fn from_json(json: &[u8]) -> Option<Self> {
        let file: File = serde_json::from_slice(json).ok()?;
        let split = file
            .pre_tokenizer
            .is_some_and(|pre| pre.kind == "ByteLevel" && !pre.add_prefix_space && pre.use_regex);
        let composed = file.normalizer.is_none_or(|it| it.kind == "NFC");
        if file.model.kind != "BPE" || !composed || !split {
            return None;
        }
        let vocab = file.model.vocab;
        let bytes = byte_chars().map(|ch| vocab.get(ch.encode_utf8(&mut [0; 4]) as &str).copied());
        if bytes[..0x80].contains(&None) {
            return None;
        }
        let mut merges = HashMap::with_capacity(file.model.merges.len());
        for (rank, merge) in file.model.merges.iter().enumerate() {
            let (left, right) = match merge {
                Merge::Pair([left, right]) => (left.as_str(), right.as_str()),
                Merge::Joined(joined) => match joined.split_once(' ') {
                    Some(pair) => pair,
                    None => continue,
                },
            };
            if let (Some(&left), Some(&right), Some(&merged)) = (
                vocab.get(left),
                vocab.get(right),
                vocab.get(&format!("{left}{right}")),
            ) {
                merges.entry((left, right)).or_insert((rank, merged));
            }
        }
        let mut added: Vec<_> = file
            .added_tokens
            .into_iter()
            .filter(|token| !token.content.trim().is_empty())
            .map(|token| (token.content, token.id))
            .collect();
        added.sort_by_key(|(content, _)| Reverse(content.len()));
        let mut bpe = Self {
            merges,
            bytes,
            added,
            cls: 0,
            sep: 0,
        };
        bpe.cls = bpe.added("[CLS]")?;
        bpe.sep = bpe.added("[SEP]")?;
        Some(bpe)
    }

    /// The id of one of the tokens added to the vocabulary.
    pub fn added(&self, token: &str) -> Option<i32> {
        let (_, id) = self.added.iter().find(|(content, _)| content == token)?;
        i32::try_from(*id).ok()
    }

    fn word(&self, word: &str) -> Vec<u32> {
        let word: String = word.nfc().collect();
        let mut ids = Vec::new();
        let mut rest = word.as_str();
        // The leftmost added token is cut out first, the longest where two start together.
        while let Some((at, content, id)) = self
            .added
            .iter()
            .filter_map(|(content, id)| rest.find(content).map(|at| (at, content, *id)))
            .min_by_key(|(at, content, _)| (*at, Reverse(content.len())))
        {
            self.text(&rest[..at], &mut ids);
            ids.push(id);
            rest = &rest[at + content.len()..];
        }
        self.text(rest, &mut ids);
        ids
    }

    fn text(&self, text: &str, ids: &mut Vec<u32>) {
        for piece in PIECES.find_iter(text) {
            self.piece(piece.as_str(), ids);
        }
    }

    /// Merges the lowest rank first, and the leftmost of equal ranks.
    fn piece(&self, piece: &str, ids: &mut Vec<u32>) {
        let mut symbols: Vec<u32> = piece
            .bytes()
            .filter_map(|byte| self.bytes[usize::from(byte)])
            .collect();
        while let Some((_, at, merged)) = symbols
            .windows(2)
            .enumerate()
            .filter_map(|(at, pair)| {
                let &(rank, merged) = self.merges.get(&(pair[0], pair[1]))?;
                Some((rank, at, merged))
            })
            .min()
        {
            symbols[at] = merged;
            symbols.remove(at + 1);
        }
        ids.extend(symbols);
    }

    /// Splits a line so that each window shares `overlap` words with the one before it. A word
    /// longer than a window is cut to fit one.
    pub fn windows(
        &self,
        words: &[String],
        max_tokens: usize,
        prefix: &[i32],
        overlap: usize,
    ) -> Vec<Window> {
        let room = max_tokens.saturating_sub(2 + prefix.len()).max(1);
        let encoded: Vec<Vec<u32>> = words
            .iter()
            .map(|word| {
                let mut ids = self.word(word);
                ids.truncate(room);
                ids
            })
            .collect();
        let mut windows = Vec::new();
        let mut start = 0;
        while start < words.len() {
            let mut input_ids = vec![self.cls];
            input_ids.extend_from_slice(prefix);
            let mut first = Vec::new();
            let mut end = start;
            let mut used = 0;
            while end < words.len() && used + encoded[end].len() <= room {
                first.push(input_ids.len());
                input_ids.extend(encoded[end].iter().map(|&id| id as i32));
                used += encoded[end].len();
                end += 1;
            }
            input_ids.push(self.sep);
            windows.push(Window {
                start,
                input_ids,
                first,
            });
            if end == words.len() {
                break;
            }
            start = end
                .saturating_sub(overlap.min((end - start).saturating_sub(1)))
                .max(start + 1);
        }
        windows
    }
}
