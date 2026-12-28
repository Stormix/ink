use std::collections::VecDeque;
use std::io::{BufRead, stdin};

use anyhow::Result;
use rustyline::completion::Completer;
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::MemHistory;
use rustyline::validate::{ValidationContext, ValidationResult, Validator};
use rustyline::{Config, Editor, Helper};

use crate::commands::NAMES;

const FUNCTIONS: &[&str] = &[
    "AddImage",
    "AddPage",
    "Bounds",
    "Children",
    "Combine",
    "Command",
    "Copy",
    "Delete",
    "Detach",
    "EditPath",
    "Find",
    "Flatten",
    "Get",
    "Insert",
    "Instantiate",
    "MakeComponent",
    "Move",
    "Override",
    "Pages",
    "Path",
    "Print",
    "Random",
    "Reorder",
    "Reset",
    "Select",
    "Update",
    "Visit",
    "ink.input",
    "ink.page",
    "ink.selection",
];

pub enum Reader {
    Terminal(Box<Editor<Assist, MemHistory>>),
    Piped,
    Fixed(VecDeque<String>),
}

impl Reader {
    pub fn new(interactive: bool) -> Result<Self> {
        if !interactive {
            return Ok(Self::Piped);
        }
        let config = Config::builder().auto_add_history(true).build();
        let mut editor = Editor::with_history(config, MemHistory::new())?;
        editor.set_helper(Some(Assist));
        Ok(Self::Terminal(Box::new(editor)))
    }

    pub fn fixed(lines: Vec<String>) -> Self {
        Self::Fixed(lines.into())
    }

    /// The next complete entry, or `None` at the end of the input.
    pub fn next(&mut self, prompt: &str) -> Result<Option<String>> {
        match self {
            Self::Terminal(editor) => loop {
                match editor.readline(prompt) {
                    Ok(line) => return Ok(Some(line)),
                    Err(ReadlineError::Interrupted) => println!("Type .exit to leave."),
                    Err(ReadlineError::Eof) => return Ok(None),
                    Err(error) => return Err(error.into()),
                }
            },
            Self::Piped => {
                let mut entry = String::new();
                for line in stdin().lock().lines() {
                    entry.push_str(&line?);
                    if !is_open(&entry) {
                        return Ok(Some(entry));
                    }
                    entry.push('\n');
                }
                Ok((!entry.trim().is_empty()).then_some(entry))
            }
            Self::Fixed(lines) => Ok(lines.pop_front()),
        }
    }

    pub fn confirm(&mut self, question: &str) -> Result<bool> {
        let answer = self.next(&format!("{question} [y/N] "))?;
        Ok(answer.is_none_or(|answer| answer.trim().eq_ignore_ascii_case("y")))
    }
}

/// True while JavaScript has a bracket, template or comment left to close.
fn is_open(entry: &str) -> bool {
    if entry.trim_start().starts_with('.') {
        return false;
    }
    let mut depth = 0i32;
    let mut chars = entry.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '/' if chars.peek() == Some(&'/') => {
                chars.by_ref().find(|c| *c == '\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                if !chars.by_ref().any(|c| std::mem::replace(&mut last, c) == '*' && c == '/') {
                    return true;
                }
            }
            '"' | '\'' | '`' => {
                let mut closed = false;
                while let Some(inner) = chars.next() {
                    if inner == '\\' {
                        chars.next();
                    } else if inner == c || (c != '`' && inner == '\n') {
                        closed = true;
                        break;
                    }
                }
                if !closed && c == '`' {
                    return true;
                }
            }
            _ => {}
        }
    }
    depth > 0
}

pub struct Assist;

impl Completer for Assist {
    type Candidate = String;

    fn complete(
        &self,
        line: &str,
        at: usize,
        _: &rustyline::Context<'_>,
    ) -> rustyline::Result<(usize, Vec<String>)> {
        let typed = &line[..at];
        let start = typed
            .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_')
            .map_or(0, |index| {
                index + typed[index..].chars().next().map_or(1, char::len_utf8)
            });
        let word = &typed[start..];
        let words = if start == 0 && word.starts_with('.') {
            NAMES
        } else {
            FUNCTIONS
        };
        let found = words.iter().filter(|name| name.starts_with(word));
        Ok((start, found.map(|name| name.to_string()).collect()))
    }
}

impl Validator for Assist {
    fn validate(&self, context: &mut ValidationContext) -> rustyline::Result<ValidationResult> {
        Ok(if is_open(context.input()) {
            ValidationResult::Incomplete
        } else {
            ValidationResult::Valid(None)
        })
    }
}

impl Hinter for Assist {
    type Hint = String;
}
impl Highlighter for Assist {}
impl Helper for Assist {}
