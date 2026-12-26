//! Lossless slices of a line. ASCII punctuation stays on its word; CJK characters and full-width
//! punctuation are atoms of their own. A dash belongs to the separator of the atom before it.
//! Links, email addresses and leading command-line flags are never split.

#[derive(Clone, Copy, Debug)]
pub struct Atom<'a> {
    pub core: &'a str,
    pub trailing_sep: &'a str,
}

#[derive(Debug)]
pub struct Atoms<'a> {
    pub leading: &'a str,
    pub items: Vec<Atom<'a>>,
}

pub fn cjk(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff |
        0x20000..=0x323af | 0x3000..=0x303f | 0xff01..=0xff60 | 0xffe0..=0xffee)
}

impl Atom<'_> {
    /// Whether a dash follows, which reads as a comma would.
    pub fn dashed(&self) -> bool {
        self.trailing_sep.contains(['—', '–']) || self.trailing_sep.contains("--")
    }
}

impl<'a> Atoms<'a> {
    pub fn new(text: &'a str) -> Self {
        let body = text.trim_start();
        let first = text.len() - body.len();
        let mut items = Vec::new();
        let mut pos = first;
        while pos < text.len() {
            let start = pos;
            pos += core_len(&text[pos..]);
            let core = &text[start..pos];
            let after = pos;
            pos += separator_len(&text[pos..]);
            items.push(Atom {
                core,
                trailing_sep: &text[after..pos],
            });
        }
        Self {
            leading: &text[..first],
            items,
        }
    }

    pub fn model_words(&self) -> Vec<String> {
        self.items
            .iter()
            .map(|atom| format!("{}{}", atom.core, atom.trailing_sep.trim_end()))
            .collect()
    }
}

/// `rest` starts with a character that is not whitespace.
fn core_len(rest: &str) -> usize {
    let token = rest.split(char::is_whitespace).next().unwrap_or(rest);
    if token.contains("://") || token.contains('@') || token.starts_with("--") {
        return token.len();
    }
    let mut chars = token.char_indices();
    let Some((_, first)) = chars.next() else {
        return 0;
    };
    if cjk(first) {
        return first.len_utf8();
    }
    chars
        .find(|&(at, ch)| cjk(ch) || matches!(ch, '—' | '–') || token[at..].starts_with("--"))
        .map_or(token.len(), |(at, _)| at)
}

fn separator_len(rest: &str) -> usize {
    let dashes = if rest.starts_with("--") { 2 } else { 0 };
    let tail = &rest[dashes..];
    let kept = tail.trim_start_matches(|ch: char| ch.is_whitespace() || matches!(ch, '—' | '–'));
    rest.len() - kept.len()
}
