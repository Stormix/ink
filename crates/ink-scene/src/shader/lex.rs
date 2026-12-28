//! Splits source into tokens and applies simple preprocessor directives.

use std::collections::HashMap;

pub(super) const MAX_SOURCE: usize = 16 * 1024;
pub(super) const MAX_TOKENS: usize = 2048;
const MAX_MACROS: usize = 64;
const MAX_MACRO_TOKENS: usize = 64;

const PAIRS: [&str; 13] = [
    "<=", ">=", "==", "!=", "&&", "||", "^^", "++", "--", "+=", "-=", "*=", "/=",
];

type Macros<'a> = HashMap<&'a str, Vec<&'a str>>;

/// Leaves `at` where reading stopped.
pub(super) fn tokens<'a>(mut code: &'a str, at: &mut &'a str) -> Option<Vec<&'a str>> {
    if code.len() > MAX_SOURCE {
        return None;
    }
    let mut out = Vec::new();
    let mut macros = Macros::new();
    let mut conditions = Vec::new();
    loop {
        *at = code;
        if conditions.contains(&false) {
            if code.is_empty() {
                return None;
            }
            let (text, rest) = line(code);
            if !text.trim_ascii_start().starts_with('#') {
                code = rest;
                continue;
            }
        }
        let (token, rest) = lex(code)?;
        code = rest;
        match token {
            "" => return conditions.is_empty().then_some(out),
            "#" => {
                let (text, rest) = line(code);
                code = rest;
                directive(text, &mut macros, &mut conditions)?;
            }
            _ => expand(token, &macros, &mut out, MAX_TOKENS)?,
        }
    }
}

pub(super) fn line(code: &str) -> (&str, &str) {
    code.split_once('\n').unwrap_or((code, ""))
}

fn expand<'a>(
    token: &'a str,
    macros: &Macros<'a>,
    out: &mut Vec<&'a str>,
    limit: usize,
) -> Option<()> {
    match macros.get(token) {
        Some(body) => out.extend(body),
        None => out.push(token),
    }
    (out.len() <= limit).then_some(())
}

fn directive<'a>(text: &'a str, macros: &mut Macros<'a>, conditions: &mut Vec<bool>) -> Option<()> {
    let (name, rest) = lex(text)?;
    match name {
        "ifdef" | "ifndef" => {
            let (key, _) = lex(rest)?;
            let known =
                matches!(key, "GL_ES" | "GL_FRAGMENT_PRECISION_HIGH") || macros.contains_key(key);
            conditions.push(known == (name == "ifdef"));
        }
        "else" => {
            let last = conditions.last_mut()?;
            *last = !*last;
        }
        "endif" => {
            conditions.pop()?;
        }
        "if" | "elif" => return None,
        _ if conditions.contains(&false) => {}
        "define" => {
            let (key, mut rest) = lex(rest)?;
            if !identifier(key) || rest.starts_with('(') || macros.len() >= MAX_MACROS {
                return None;
            }
            let mut body = Vec::new();
            loop {
                let (token, next) = lex(rest)?;
                if token.is_empty() {
                    break;
                }
                expand(token, macros, &mut body, MAX_MACRO_TOKENS)?;
                rest = next;
            }
            macros.insert(key, body);
        }
        "" | "version" | "extension" | "pragma" => {}
        _ => return None,
    }
    Some(())
}

pub(super) fn identifier(token: &str) -> bool {
    token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

/// The next token and what follows it. The token is empty at the end.
pub(super) fn lex(mut code: &str) -> Option<(&str, &str)> {
    loop {
        code = code.trim_ascii_start();
        if code.starts_with("//") {
            code = line(code).1;
        } else if let Some(comment) = code.strip_prefix("/*") {
            code = comment.split_once("*/")?.1;
        } else {
            break;
        }
    }
    let bytes = code.as_bytes();
    let Some(first) = bytes.first() else {
        return Some(("", ""));
    };
    let digits = |mut n: usize| {
        while bytes.get(n).is_some_and(u8::is_ascii_digit) {
            n += 1;
        }
        n
    };
    let n = if identifier(code) {
        bytes
            .iter()
            .position(|b| !b.is_ascii_alphanumeric() && *b != b'_')
            .unwrap_or(bytes.len())
    } else if first.is_ascii_digit()
        || (*first == b'.' && bytes.get(1).is_some_and(u8::is_ascii_digit))
    {
        let mut n = digits(0);
        if bytes.get(n) == Some(&b'.') {
            n = digits(n + 1);
        }
        if matches!(bytes.get(n), Some(b'e' | b'E')) {
            n += 1;
            if matches!(bytes.get(n), Some(b'+' | b'-')) {
                n += 1;
            }
            n = digits(n);
        }
        if matches!(bytes.get(n), Some(b'f' | b'F')) {
            n += 1;
        }
        n
    } else if PAIRS.iter().any(|pair| code.starts_with(pair)) {
        2
    } else if b"(){}[];=.,+-*/%<>?:!#".contains(first) {
        1
    } else {
        return None;
    };
    Some(code.split_at(n))
}
