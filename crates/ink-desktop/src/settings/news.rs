//! What changed in each version, from the changelog this build was made with.

const LOG: &str = include_str!("../../../../CHANGELOG.md");

pub struct Release {
    pub version: &'static str,
    /// The day it was prepared, such as `2026-12-28`.
    pub day: &'static str,
    /// Markdown, starting at the first `###` heading.
    pub notes: &'static str,
}

/// Every release in the changelog, newest first.
pub fn releases() -> impl Iterator<Item = Release> {
    LOG.split("\n## ")
        .map(|part| part.strip_prefix("## ").unwrap_or(part))
        .filter_map(|part| {
            let (title, notes) = part.split_once('\n')?;
            let (version, day) = title.split_once(' ').unwrap_or((title, ""));
            let numbered = version.starts_with(|c: char| c.is_ascii_digit());
            numbered.then_some(Release {
                version,
                day: day.trim_matches(['(', ')', ' ', '\r']),
                notes: notes.trim(),
            })
        })
}

/// Whether this build's own notes are in the changelog. A build between releases has none yet.
pub fn has(version: &str) -> bool {
    releases().any(|release| release.version == version)
}
