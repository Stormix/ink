//! The part of a program that can run before the agent has written all of it.
//!
//! A program is cut after its last complete statement, or after the last complete item of a list
//! that is still open, and what is open there is closed. A layer with children then shows as soon
//! as it has a list for them, and each child once it is whole:
//!
//! ```text
//! Insert(ink.page, { kind: "frame", children: [{ kind: "text", text: "One" }, { kind: "te
//! Insert(ink.page, { kind: "frame", children: [{ kind: "text", text: "One" }]})
//! ```
//!
//! The cut never falls inside the properties or arguments of something, so nothing shows half
//! described. What shows stays when its list closes, so a longer text never shows less. This reads
//! JavaScript only as far as that needs: strings, comments, regular expressions and brackets. When
//! it reads something wrong, the result does not run and nothing is shown.

/// A tool the program uses while it runs. It can act at once, so nothing from there on is tried.
const CALL: &str = "Call";

/// What `source`, which may stop anywhere, can already do. `None` when that is nothing.
pub fn runnable(source: &str) -> Option<String> {
    let mut open = vec![Open::new(0, false)];
    let mut scan = Scan {
        text: source.as_bytes(),
        at: 0,
        before: Before::Operator,
    };
    while scan.step(&mut open).is_some() {}

    let innermost = open.iter().rposition(|open| open.cut.is_some())?;
    let cut = open[innermost].cut?;
    let mut program = source.get(..cut)?.to_owned();
    if program.trim().is_empty() {
        return None;
    }
    for open in open[..=innermost].iter().rev() {
        match open.kind {
            b'(' => program.push(')'),
            b'[' => program.push(']'),
            b'{' | b'$' => program.push('}'),
            b'`' => program.push('`'),
            _ => {}
        }
    }
    Some(program)
}

/// Something that is not closed yet: `(`, `[`, `{`, a template (`` ` ``), a `${` in one (`$`), or
/// the program itself (0).
struct Open {
    kind: u8,
    /// Where the text can end, with this and what is around it closed after it.
    cut: Option<usize>,
    /// The end of a line that ends a statement if the next line starts one.
    line: Option<usize>,
    /// A list of layers or other things that stand for themselves, not of numbers or points.
    items: bool,
    /// Nothing but space since it opened.
    fresh: bool,
}

impl Open {
    fn new(kind: u8, list: bool) -> Self {
        Self {
            kind,
            cut: None,
            line: None,
            items: false,
            fresh: list,
        }
    }

    fn holds_statements(&self) -> bool {
        matches!(self.kind, 0 | b'{')
    }

    /// A line ended on a value and something new starts, so the statement ended there.
    fn new_statement(&mut self) {
        if let Some(end) = self.line.take() {
            self.cut = Some(end);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Before {
    /// A name, a value or a closing bracket. A slash after it divides.
    Operand,
    Operator,
}

struct Scan<'a> {
    text: &'a [u8],
    at: usize,
    before: Before,
}

impl Scan<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.text.get(self.at + ahead).copied()
    }

    /// Reads one piece. `None` at the end, at something left unfinished, or at a tool call.
    fn step(&mut self, open: &mut Vec<Open>) -> Option<()> {
        let byte = self.peek(0)?;
        let here = open.last_mut()?;
        if here.kind == b'`' {
            return self.template(open);
        }
        if byte.is_ascii_whitespace() {
            if byte == b'\n' && self.before == Before::Operand && here.holds_statements() {
                here.line.get_or_insert(self.at);
            }
            self.at += 1;
            return Some(());
        }
        if byte == b'/' && self.peek(1) == Some(b'/') {
            self.at += self.text[self.at..].iter().position(|b| *b == b'\n')?;
            return Some(());
        }
        if byte == b'/' && self.peek(1) == Some(b'*') {
            let end = find(&self.text[self.at + 2..], b"*/")?;
            self.at += end + 4;
            return Some(());
        }
        if here.fresh {
            here.fresh = false;
            here.items = !matches!(
                byte,
                b'0'..=b'9' | b'"' | b'\'' | b'`' | b'-' | b'+' | b'[' | b']'
            );
            if here.items {
                here.cut = Some(self.at);
            }
        }
        match byte {
            b'"' | b'\'' => {
                here.new_statement();
                self.quoted(byte)?;
                self.before = Before::Operand;
            }
            b'`' => {
                here.line = None;
                open.push(Open::new(b'`', false));
                self.at += 1;
            }
            b'/' if self.before == Before::Operator => {
                here.line = None;
                self.pattern()?;
                self.before = Before::Operand;
            }
            b'(' | b'[' | b'{' => {
                here.line = None;
                // After a name, `[` reads one of its items and is no list.
                let list = byte == b'[' && self.before == Before::Operator;
                open.push(Open::new(byte, list));
                self.at += 1;
                self.before = Before::Operator;
            }
            b')' | b']' | b'}' => {
                let closes = match byte {
                    b')' => [b'(', b'('],
                    b']' => [b'[', b'['],
                    _ => [b'{', b'$'],
                };
                if here.kind == 0 || !closes.contains(&here.kind) {
                    return None;
                }
                let closed = open.pop()?;
                self.at += 1;
                self.before = Before::Operand;
                // What showed while this was open stays, without what its parent gets later.
                if closed.cut.is_some()
                    && let Some(around) = open.last_mut()
                {
                    around.cut = Some(self.at);
                }
            }
            b';' => {
                self.at += 1;
                here.line = None;
                if here.holds_statements() {
                    here.cut = Some(self.at);
                }
                self.before = Before::Operator;
            }
            b',' => {
                here.line = None;
                if here.kind == b'[' && here.items {
                    here.cut = Some(self.at);
                }
                self.at += 1;
                self.before = Before::Operator;
            }
            _ if is_word(byte) => {
                let start = self.at;
                while self.peek(0).is_some_and(is_word) {
                    self.at += 1;
                }
                let word = &self.text[start..self.at];
                if byte.is_ascii_digit() {
                    here.line = None;
                    self.before = Before::Operand;
                    return Some(());
                }
                if !CONTINUES.contains(&word) {
                    here.new_statement();
                }
                here.line = None;
                if word == CALL.as_bytes() && self.rest().first() == Some(&b'(') {
                    return None;
                }
                self.before = if EXPECTS_VALUE.contains(&word) {
                    Before::Operator
                } else {
                    Before::Operand
                };
            }
            _ => {
                here.line = None;
                self.at += 1;
                self.before = Before::Operator;
            }
        }
        Some(())
    }

    fn rest(&self) -> &[u8] {
        let rest = &self.text[self.at..];
        let space = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
        &rest[space..]
    }

    fn quoted(&mut self, quote: u8) -> Option<()> {
        let mut at = self.at + 1;
        loop {
            match *self.text.get(at)? {
                b'\\' => at += 1,
                b'\n' => return None,
                byte if byte == quote => break,
                _ => {}
            }
            at += 1;
        }
        self.at = at + 1;
        Some(())
    }

    fn template(&mut self, open: &mut Vec<Open>) -> Option<()> {
        match self.peek(0)? {
            b'\\' => {
                self.peek(1)?;
                self.at += 2;
            }
            b'`' => {
                open.pop();
                self.at += 1;
                self.before = Before::Operand;
            }
            b'$' if self.peek(1) == Some(b'{') => {
                open.push(Open::new(b'$', false));
                self.at += 2;
                self.before = Before::Operator;
            }
            _ => self.at += 1,
        }
        Some(())
    }

    /// A regular expression, where a slash in brackets does not end it.
    fn pattern(&mut self) -> Option<()> {
        let mut at = self.at + 1;
        let mut class = false;
        loop {
            match *self.text.get(at)? {
                b'\\' => at += 1,
                b'\n' => return None,
                b'[' => class = true,
                b']' => class = false,
                b'/' if !class => break,
                _ => {}
            }
            at += 1;
        }
        self.at = at + 1;
        while self.peek(0).is_some_and(is_word) {
            self.at += 1;
        }
        Some(())
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || !byte.is_ascii()
}

fn find(text: &[u8], wanted: &[u8]) -> Option<usize> {
    text.windows(wanted.len()).position(|part| part == wanted)
}

/// Words that go on with the statement of the line before.
const CONTINUES: [&[u8]; 6] = [
    b"in",
    b"of",
    b"instanceof",
    b"else",
    b"catch",
    b"finally",
];

/// Words that a value follows, so a slash after one starts a regular expression.
const EXPECTS_VALUE: [&[u8]; 14] = [
    b"return",
    b"typeof",
    b"case",
    b"do",
    b"else",
    b"in",
    b"of",
    b"instanceof",
    b"new",
    b"delete",
    b"void",
    b"throw",
    b"yield",
    b"await",
];
