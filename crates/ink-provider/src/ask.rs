use serde_json::Value;

use super::Session;

/// Something the agent may not do until the user allows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub id: String,
    pub kind: Kind,
    /// The command, the address or what changes in a file. Nothing is left out without saying so,
    /// because the user decides by it.
    pub input: String,
}

/// What the agent wants to do. [`Answer::Always`] covers everything of the same kind.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Command,
    Files,
    Page,
    Search,
    Tool(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// Until the conversation ends.
    Always,
    No,
}

const SHOWN: usize = 8 * 1024;

impl Kind {
    /// The kind of a tool of Claude Code.
    pub(super) fn of(tool: &str) -> Self {
        match tool {
            "Bash" | "PowerShell" => Self::Command,
            "Edit" | "Write" | "NotebookEdit" => Self::Files,
            "WebFetch" => Self::Page,
            "WebSearch" => Self::Search,
            _ => Self::Tool(
                tool.strip_prefix("mcp__")
                    .map_or_else(|| tool.to_owned(), |name| name.replace("__", ": ")),
            ),
        }
    }
}

impl Ask {
    pub(super) fn new(id: &str, kind: Kind, input: &Value) -> Self {
        let field = |name: &str| input[name].as_str().filter(|text| !text.trim().is_empty());
        let mut text = match (&kind, field("file_path").or_else(|| field("notebook_path"))) {
            (Kind::Files, Some(path)) => {
                let lines = |name: &str, sign: char| {
                    let text = field(name).unwrap_or_default();
                    text.lines()
                        .map(|line| format!("\n{sign} {line}"))
                        .collect::<String>()
                };
                let added = ["content", "new_string", "new_source"].map(|name| lines(name, '+'));
                format!("{path}{}{}", lines("old_string", '-'), added.concat())
            }
            (Kind::Command, _) => field("command").unwrap_or_default().to_owned(),
            (Kind::Page, _) => field("url").unwrap_or_default().to_owned(),
            (Kind::Search, _) => field("query").unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        if text.is_empty() {
            text = serde_json::to_string_pretty(input).unwrap_or_default();
        }
        if text.len() > SHOWN {
            let end = text.floor_char_boundary(SHOWN);
            let left = text.len() - end;
            text.truncate(end);
            text.push_str(&format!("\n… {left} more bytes"));
        }
        Self {
            id: id.into(),
            kind,
            input: text,
        }
    }
}

impl Session {
    pub(super) fn allows(&self, kind: &Kind) -> bool {
        self.place.allowed.contains(kind)
    }

    /// Shows `ask` to the user. `reply` comes back with the answer.
    pub(super) fn ask(&mut self, ask: Ask, reply: Value) {
        self.asks.push((ask, reply));
        self.show_asks();
    }

    /// What `answer` settles: the question with this `id`, and for [`Answer::Always`] every other of
    /// its kind.
    pub(super) fn answered(&mut self, id: &str, answer: Answer) -> Vec<(Ask, Value)> {
        let Some(kind) = self.asks.iter().find(|(ask, _)| ask.id == id) else {
            return vec![];
        };
        let kind = kind.0.kind.clone();
        let always = answer == Answer::Always;
        let (settled, asks) = std::mem::take(&mut self.asks)
            .into_iter()
            .partition(|(ask, _)| ask.id == id || always && ask.kind == kind);
        self.asks = asks;
        if always {
            self.place.allowed.insert(kind);
            self.share_place();
        }
        self.show_asks();
        settled
    }

    pub(super) fn withdraw(&mut self, id: &str) {
        self.asks.retain(|(ask, _)| ask.id != id);
        self.show_asks();
    }

    pub(super) fn withdraw_all(&mut self) {
        if !self.asks.is_empty() {
            self.asks.clear();
            self.show_asks();
        }
    }

    fn show_asks(&self) {
        let asks = self.asks.iter().map(|(ask, _)| ask.clone()).collect();
        self.output.lock().unwrap().asks = Some(asks);
        (self.wake)();
    }
}
