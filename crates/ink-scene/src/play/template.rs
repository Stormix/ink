//! Text formulas use the same parsed operations in the native and exported players.

use ink_model::{Kind, Node, Scalar};
use serde::Serialize;

pub(crate) fn may_read(node: &Node) -> bool {
    node.kind == Kind::Text && node.text.contains('{') && node.text.contains('}')
}

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum Token {
    Number(f64),
    Name { value: String },
    Op(char),
}

#[derive(Serialize)]
pub(crate) struct Formula<'a> {
    pub raw: &'a str,
    pub tokens: Vec<Token>,
}

/// Only the innermost matching braces are candidates. Never reparse substituted text.
pub(crate) fn formulas(text: &str) -> impl Iterator<Item = (usize, Formula<'_>)> {
    let mut start = None;
    text.match_indices(['{', '}'])
        .filter_map(move |(at, mark)| {
            if mark == "{" {
                start = Some(at);
                return None;
            }
            let open = start.take()?;
            let raw = &text[open + 1..at];
            if raw.trim().is_empty() || raw.len() > 512 {
                return None;
            }
            let mut parser = Parser {
                rest: raw,
                tokens: vec![],
            };
            if parser.expression(0, 0).is_none() || !parser.rest.trim().is_empty() {
                parser.tokens.clear();
            }
            Some((
                open,
                Formula {
                    raw,
                    tokens: parser.tokens,
                },
            ))
        })
}

struct Parser<'a> {
    rest: &'a str,
    tokens: Vec<Token>,
}

impl Parser<'_> {
    fn expression(&mut self, min: u8, depth: u8) -> Option<()> {
        if depth > 32 {
            return None;
        }
        self.rest = self.rest.trim_start();
        match self.rest.as_bytes().first()? {
            b'(' => {
                self.rest = &self.rest[1..];
                self.expression(0, depth + 1)?;
                self.rest = self.rest.trim_start().strip_prefix(')')?;
            }
            b'-' => {
                self.rest = &self.rest[1..];
                self.expression(3, depth + 1)?;
                self.tokens.push(Token::Op('~'));
            }
            b'0'..=b'9' => {
                let part = |c: char| c.is_ascii_digit() || c == '.';
                let end = self.rest.find(|c| !part(c)).unwrap_or(self.rest.len());
                let value = self.rest[..end].parse::<f64>().ok()?;
                if !value.is_finite() {
                    return None;
                }
                self.tokens.push(Token::Number(value));
                self.rest = &self.rest[end..];
            }
            _ => {
                let end = self
                    .rest
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap_or(self.rest.len());
                if end == 0 {
                    return None;
                }
                self.tokens.push(Token::Name {
                    value: self.rest[..end].to_owned(),
                });
                self.rest = &self.rest[end..];
            }
        }
        loop {
            self.rest = self.rest.trim_start();
            let (op, rank) = match self.rest.chars().next() {
                Some(op @ ('+' | '-')) => (op, 1),
                Some(op @ ('*' | '/')) => (op, 2),
                _ => break,
            };
            if rank < min {
                break;
            }
            self.rest = &self.rest[1..];
            self.expression(rank + 1, depth + 1)?;
            self.tokens.push(Token::Op(op));
        }
        Some(())
    }
}

impl Formula<'_> {
    fn show(&self, read: &impl Fn(&str) -> Option<Scalar>) -> Option<String> {
        if let Some(value) = read(self.raw.trim()) {
            return Some(value.shown());
        }
        let mut stack: Vec<f64> = vec![];
        for token in &self.tokens {
            let value = match token {
                Token::Name { value } => read(value)?.number()?,
                Token::Number(n) => *n,
                Token::Op('~') => -stack.pop()?,
                Token::Op(op) => {
                    let right = stack.pop()?;
                    let left = stack.pop()?;
                    match op {
                        '+' => left + right,
                        '-' => left - right,
                        '*' => left * right,
                        '/' => left / right,
                        _ => return None,
                    }
                }
            };
            if !value.is_finite() {
                return None;
            }
            stack.push(value);
        }
        let result = (stack.pop()? * 100. + 0.5).floor() / 100.;
        result.is_finite().then(|| result.to_string())
    }
}

pub(super) fn fill(text: &str, read: impl Fn(&str) -> Option<Scalar>) -> Option<String> {
    let mut out = String::new();
    let mut from = 0;
    for (open, formula) in formulas(text) {
        if let Some(value) = formula.show(&read) {
            out.push_str(&text[from..open]);
            out.push_str(&value);
            from = open + formula.raw.len() + 2;
        }
    }
    if from == 0 {
        return None;
    }
    out.push_str(&text[from..]);
    Some(out)
}
