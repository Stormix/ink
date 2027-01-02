use std::collections::{BTreeMap, BTreeSet};

/// Collects one line per kind of loss, with the layers it affects. Missing content comes first,
/// since a notice may only have room for one line.
#[derive(Clone, Default)]
pub struct Report(BTreeMap<(Weight, String), BTreeSet<String>>);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    Missing,
    Changed,
}

impl Report {
    pub fn add(&mut self, message: impl Into<String>, layer: &str) {
        self.put(Weight::Changed, message.into(), layer);
    }

    pub fn note(&mut self, message: impl Into<String>) {
        self.0.entry((Weight::Changed, message.into())).or_default();
    }

    /// Something that is not there at all, and that someone may want to put back.
    pub fn missing(&mut self, message: impl Into<String>, layer: &str) {
        self.put(Weight::Missing, message.into(), layer);
    }

    fn put(&mut self, weight: Weight, message: String, layer: &str) {
        self.0
            .entry((weight, message))
            .or_default()
            .insert(layer.to_owned());
    }

    pub fn lines(self) -> Vec<String> {
        self.0
            .into_iter()
            .map(|((_, message), layers)| {
                if layers.is_empty() {
                    return message;
                }
                let shown: Vec<_> = layers.iter().take(5).map(String::as_str).collect();
                let rest = layers.len() - shown.len();
                let more = if rest > 0 {
                    format!(" and {rest} more")
                } else {
                    String::new()
                };
                format!("{message}: {}{more}", shown.join(", "))
            })
            .collect()
    }
}
