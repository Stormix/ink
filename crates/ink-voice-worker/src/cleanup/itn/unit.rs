//! Spoken units: "two hundred fifty milliseconds" is 250 milliseconds.

use super::norms;
use super::number::number_value;
use super::tables::{UNITS, lookup};

pub fn unit(tokens: &[&str]) -> Option<String> {
    let norms = norms(tokens);
    let (last, before) = norms.split_last()?;
    if let Some((degrees, count)) = before.split_last()
        && matches!(degrees.as_str(), "degree" | "degrees")
        && matches!(last.as_str(), "fahrenheit" | "celsius")
        && let Some(parsed) = number_value(count)
    {
        let scale = if last == "fahrenheit" { "°F" } else { "°C" };
        return Some(format!("{} {scale}", parsed.written));
    }
    let written = lookup(UNITS, last)?;
    let parsed = number_value(before)?;
    // "twenty second" is the 22nd, not 20 second.
    if matches!(last.as_str(), "second" | "minute" | "hour" | "milligram")
        && parsed.whole.is_some_and(|value| value != 1)
    {
        return None;
    }
    Some(format!("{} {written}", parsed.written))
}
