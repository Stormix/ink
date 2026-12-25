//! Helpers for setup's text.

use std::fmt::Display;

pub fn t(text: &'static str) -> &'static str {
    text
}

/// `t` with `{0}`, `{1}` and so on filled in.
pub fn tf(text: &'static str, values: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut rest = t(text);
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let (slot, after) = after.split_once('}').expect("every slot closes");
        let slot: usize = slot.parse().expect("slots are numbers");
        out.push_str(&values[slot].to_string());
        rest = after;
    }
    out + rest
}
