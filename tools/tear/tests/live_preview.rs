//! A program shows on the canvas while the provider is still writing it. These check the two
//! readers that make that possible, for a text that stops at every place it can.

#[path = "../../../crates/ink-agent/src/code_mode/draft.rs"]
mod draft;
#[path = "../../../crates/ink-provider/src/partial.rs"]
mod partial;

use serde_json::{Value, json};
use tear_pbt::prelude::*;

/// A program as an agent writes it, with the places where a shorter text can end.
#[derive(Default)]
struct Program {
    text: String,
    /// What closes the brackets that are open, innermost last.
    open: Vec<char>,
    /// Once the text is this long, it can be cut at the second number and closed with the third.
    cuts: Vec<(usize, usize, String)>,
    /// A tool was called, so nothing after it is tried.
    called: bool,
}

impl Program {
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    fn opens(&mut self, text: &str, closer: char) {
        self.push(text);
        self.open.push(closer);
    }

    /// The text can end here once `ahead` more bytes have arrived.
    fn cut(&mut self, ahead: usize) {
        if !self.called {
            let closers = self.open.iter().rev().collect();
            self.cuts
                .push((self.text.len() + ahead, self.text.len(), closers));
        }
    }

    /// Closes a bracket. What showed inside it still shows.
    fn closes(&mut self, showed: bool) {
        let closer = self.open.pop().unwrap();
        self.text.push(closer);
        if showed {
            self.cut(0);
        }
    }

    fn item(&mut self, kind: u8) {
        match kind % 7 {
            0 => self.push(r#"{ kind: "text", text: "plain" }"#),
            1 => self.push(r#"{ kind: "text", text: "a, b; ] } ) // \" ," }"#),
            2 => self.push(r#"{ kind: "text", text: 'it\'s /* not */ a `comment`' }"#),
            3 => self.push("{ kind: \"text\", text: `t ${[1, 2].length} }, ]` }"),
            4 => self.push(
                r#"{ kind: "frame", padding: [8, 8, 8, 8], width: 10 / 2 /* , ] */, children: [] }"#,
            ),
            5 => self.push(r#"Label("a", /[,\]]+\//.test("x") ? 1 : 2)"#),
            _ => {
                self.opens(r#"{ kind: "frame", children: "#, '}');
                self.opens("[", ']');
                self.cut(1);
                self.push(r#"{ kind: "text", text: "in" }"#);
                self.cut(1);
                self.push(r#", { kind: "text", text: "side" }"#);
                self.closes(true);
                self.push(r##", fill: "#fff" "##);
                self.closes(true);
            }
        }
    }

    fn section(&mut self, index: usize, items: &[u8], semicolon: bool) {
        self.opens(&format!("const s{index} = Insert"), ')');
        self.push("(");
        self.opens(r#"ink.page, { kind: "frame", name: "S", children: "#, '}');
        self.push("[");
        self.open.push(']');
        for (at, kind) in items.iter().enumerate() {
            self.push("\n  ");
            if at == 0 {
                self.cut(1);
            }
            self.item(*kind);
            self.cut(1);
            self.push(",");
        }
        self.push("\n");
        let showed = !items.is_empty();
        self.closes(showed);
        self.push(" ");
        self.closes(showed);
        self.closes(showed);
        self.statement_ends(semicolon);
    }

    fn statement_ends(&mut self, semicolon: bool) {
        if semicolon {
            self.push(";");
            self.cut(0);
            self.push("\n");
        } else {
            // The line ends the statement once the next one has begun.
            let line = self.text.len();
            self.push("\n// next\n");
            if !self.called {
                self.cuts.push((self.text.len() + 1, line, String::new()));
            }
        }
    }

    fn expected(&self, length: usize) -> Option<String> {
        let (_, cut, closers) = self.cuts.iter().rev().find(|cut| cut.0 <= length)?;
        Some(format!("{}{closers}", &self.text[..*cut]))
    }
}

fn program(sections: &[(Vec<u8>, bool)], call: u8) -> Program {
    let mut program = Program::default();
    program.push("// Build the page\n");
    for (index, (items, semicolon)) in sections.iter().take(5).enumerate() {
        if usize::from(call % 8) == index {
            program.push("const state = Call(\"get_document\")");
            program.called = true;
            program.statement_ends(true);
        }
        let items = &items[..items.len().min(5)];
        program.section(index, items, *semicolon);
    }
    program.push("return 1");
    program
}

/// However much of a program has arrived, what shows is its complete statements and the complete
/// items of the lists that are open, and nothing from a tool call on.
#[tear_pbt::test]
fn what_runs_is_what_is_complete(sections: Vec<(Vec<u8>, bool)>, call: u8) {
    let program = program(&sections, call);
    // A longer text never shows less.
    prop_assert!(program.cuts.is_sorted_by_key(|cut| cut.1));
    for length in 0..=program.text.len() {
        let runs = draft::runnable(&program.text[..length]);
        prop_assert_eq!((length, runs), (length, program.expected(length)));
    }
}

/// The arguments of a tool call read the same before all of them have arrived: every finished one
/// as it is in the end, and the program up to a whole character.
#[tear_pbt::test]
fn arguments_read_before_they_are_complete(
    sections: Vec<(Vec<u8>, bool)>,
    label: String,
    revision: u16,
    escaped: bool,
) {
    let source = format!("{}\n// 😀 \\ \"done\"\t", program(&sections, 9).text);
    let whole = json!({
        "base_revision": revision,
        "document_id": "doc",
        "dry_run": false,
        "inputs": { "tone": "#fff", "sizes": [1, 2, { "a": "}" }], "label": label },
        "label": label,
        "page_id": "page-1",
        "source": source,
        "target": null,
    });
    let mut text = whole.to_string();
    if escaped {
        text = text.replace('😀', "\\ud83d\\ude00");
    }
    let mut program = 0;
    for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
        let Some(read) = partial::arguments(&text[..end], "source") else {
            prop_assert_eq!(end, 0);
            continue;
        };
        for (key, value) in &read {
            if key == "source" {
                let part = value.as_str().unwrap();
                prop_assert!(source.starts_with(part) && part.len() >= program);
                program = part.len();
            } else {
                prop_assert_eq!(value, &whole[key]);
            }
        }
    }
    prop_assert_eq!(
        Value::Object(partial::arguments(&text, "source").unwrap()),
        whole
    );
}
