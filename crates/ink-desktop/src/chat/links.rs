//! Web addresses in plain text.

use std::ops::Range;

/// Where a plain text has web addresses, without the punctuation of the sentence around them.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find("http").map(|start| at + start) {
        let rest = &text[start..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let mut url = &rest[..end];
        at = start + end.max(4);
        if !url.starts_with("http://") && !url.starts_with("https://") {
            at = start + 4;
            continue;
        }
        loop {
            let less =
                url.trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'', '”', '’', '>']);
            let less = match less.ends_with(')')
                && less.matches(')').count() > less.matches('(').count()
            {
                true => &less[..less.len() - 1],
                false => less,
            };
            if less.len() == url.len() {
                break;
            }
            url = less;
        }
        if url.len() > "https://".len() {
            found.push(start..start + url.len());
        }
    }
    found
}

/// A link in the message, excluding addresses embedded in other words or parameters.
pub fn mentioned(text: &str) -> impl Iterator<Item = &str> {
    find(text).into_iter().filter_map(|range| {
        let before = text[..range.start].chars().next_back();
        before
            .is_none_or(|c| c.is_whitespace() || "([<\"'“‘".contains(c))
            .then_some(&text[range])
    })
}

/// The address in a text that is nothing else, such as one that was just copied.
pub fn alone(text: &str) -> Option<&str> {
    const STARTS: [&str; 5] = ["http://", "https://", "localhost:", "127.0.0.1:", "[::1]:"];
    let text = text.trim();
    let whole = !text.contains(char::is_whitespace);
    (whole && STARTS.iter().any(|start| text.starts_with(start))).then_some(text)
}
