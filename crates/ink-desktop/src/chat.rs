//! Direct conversations belong to a tab. No chat data is part of the design.
mod panel;

use std::env;
use std::sync::Arc;

use anyhow::{Context, Result};
use ink_provider::{Canvas, Conversation, Provider};
use rune::{TextEdit, Tx};

use crate::{link::Link, settings, state::Ink, tabs};

pub use panel::build;

#[derive(Default, PartialEq)]
enum Visibility {
    #[default]
    Hidden,
    Collapsed,
    Open,
}

#[derive(Default)]
pub struct Chat {
    visibility: Visibility,
    offset: Option<[f32; 2]>,
    picker: rune_kit::SelectState,
    // The chosen conversation is first. Switching keeps both drafts and live replies.
    threads: Vec<Thread>,
}

struct Thread {
    provider: Provider,
    canvas: bool,
    draft: TextEdit,
    turns: Vec<Turn>,
    run: Run,
}

struct Turn {
    prompt: String,
    reply: String,
}

enum Run {
    New,
    Sending(Conversation),
    Ready(Conversation),
    Stopped,
    Failed(String),
}

impl Thread {
    fn new(provider: Provider) -> Self {
        Self {
            provider,
            canvas: false,
            draft: TextEdit::default(),
            turns: Vec::new(),
            run: Run::New,
        }
    }

    fn sending(&self) -> bool {
        matches!(self.run, Run::Sending(_))
    }

    fn reset(&mut self) {
        self.run = Run::New;
        self.canvas = false;
        self.turns.clear();
    }

    fn poll(&mut self) -> bool {
        let (Run::Ready(connection) | Run::Sending(connection)) = &self.run else {
            return false;
        };
        let update = connection.take();
        if update.text.is_empty() && update.finished.is_none() {
            return false;
        }
        if let Some(turn) = self.turns.last_mut() {
            turn.reply.push_str(&update.text);
        }
        match update.finished {
            Some(Ok(())) => {
                if let Run::Sending(connection) = std::mem::replace(&mut self.run, Run::New) {
                    self.run = Run::Ready(connection);
                }
            }
            Some(Err(message)) => {
                if self.sending()
                    && self.draft.text.is_empty()
                    && let Some(turn) = self.turns.last()
                    && turn.reply.is_empty()
                {
                    self.draft = TextEdit::new(&turn.prompt);
                }
                self.run = Run::Failed(message);
            }
            None => {}
        }
        true
    }

    fn send(
        &mut self,
        link: Arc<Link>,
        pipe: &str,
        server: Option<&ink_agent::Server>,
    ) -> Result<()> {
        let prompt = self.draft.text.trim().to_owned();
        if prompt.is_empty() || self.sending() {
            return Ok(());
        }
        let connection = match std::mem::replace(&mut self.run, Run::New) {
            Run::Ready(connection) => connection,
            _ => {
                let canvas = if self.canvas {
                    let address = server
                        .context("Canvas tools are unavailable for this tab.")?
                        .pipe();
                    let path = env::current_exe()?
                        .with_file_name(format!("ink-mcp{}", env::consts::EXE_SUFFIX));
                    Some(Canvas {
                        command: path
                            .into_os_string()
                            .into_string()
                            .map_err(|_| anyhow::anyhow!("Check the Ink adapter path."))?,
                        args: vec![
                            "--pipe".into(),
                            pipe.into(),
                            "--only-pipe".into(),
                            address.into(),
                            "--name".into(),
                            self.provider.name.clone(),
                        ],
                    })
                } else {
                    None
                };
                let connection =
                    Conversation::start(self.provider.clone(), canvas, move || link.wake())?;
                self.turns.clear();
                connection
            }
        };
        connection.send(prompt.clone())?;
        self.run = Run::Sending(connection);
        self.draft = TextEdit::default();
        self.turns.push(Turn {
            prompt,
            reply: String::new(),
        });
        Ok(())
    }
}

impl Chat {
    pub fn is_open(&self) -> bool {
        self.visibility == Visibility::Open
    }

    pub fn choose(&mut self, provider: &Provider) {
        self.threads
            .retain(|t| t.provider.id != provider.id || t.provider == *provider);
        if let Some(index) = self
            .threads
            .iter()
            .position(|t| t.provider.id == provider.id)
        {
            self.threads.swap(0, index);
        } else {
            self.threads.insert(0, Thread::new(provider.clone()));
        }
    }

    pub fn poll(&mut self, providers: &[Provider]) -> bool {
        let count = self.threads.len();
        self.threads.retain(|t| providers.contains(&t.provider));
        if self.is_open()
            && self.threads.is_empty()
            && let Some(first) = providers.first()
        {
            self.choose(first);
        }
        let mut changed = count != self.threads.len();
        for thread in &mut self.threads {
            changed |= thread.poll();
        }
        changed && self.visibility != Visibility::Hidden
    }

    fn active(&mut self) -> &mut Thread {
        self.threads.first_mut().expect("composer has a provider")
    }
}

pub fn open(s: &mut Ink, tx: &mut Tx) {
    if s.at_home || tabs::is_leaving(s) {
        return;
    }
    s.open = None;
    s.chat.visibility = Visibility::Open;
    s.chat.poll(&settings::prefs().providers);
    if s.chat.threads.is_empty() {
        settings::open(s, settings::Panel::Providers, tx);
    } else {
        tx.focus(panel::COMPOSER, false);
    }
}

fn send(s: &mut Ink, tx: &mut Tx) {
    if tabs::is_leaving(s) {
        return;
    }
    let thread = s.chat.active();
    if let Err(error) = thread.send(s.link.clone(), &s.pipe, s.server.as_ref()) {
        thread.run = Run::Failed(error.to_string());
    }
    tx.focus(panel::COMPOSER, false);
}
