//! Direct conversations belong to a tab. No chat data is part of the design.
mod panel;
pub mod t3;

use std::env;
use std::sync::Arc;

use anyhow::{Context, Result};
use ink_provider::{Canvas, Conversation, Driver, Provider};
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
    model: rune_kit::ComboboxState,
    // The chosen conversation is first. Switching keeps both drafts and live replies.
    threads: Vec<Thread>,
}

struct Thread {
    provider: Provider,
    canvas: bool,
    draft: TextEdit,
    turns: Vec<Turn>,
    run: Run,
    status: Option<String>,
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
            status: None,
        }
    }

    fn sending(&self) -> bool {
        matches!(self.run, Run::Sending(_))
    }

    fn stopping(&self) -> bool {
        matches!(&self.run, Run::Sending(c) if c.stopping())
    }

    fn stop(&mut self) {
        if self.provider.driver == Driver::T3
            && let Run::Sending(c) = &mut self.run
        {
            c.stop();
        } else {
            self.run = Run::Stopped;
        }
    }

    fn reset(&mut self) {
        self.run = Run::New;
        self.canvas = false;
        self.turns.clear();
    }

    fn poll(&mut self) -> bool {
        if self.provider.driver == Driver::T3
            && matches!(self.run, Run::Ready(_))
            && !ink_provider::t3::connected()
        {
            self.run = Run::Stopped;
            return true;
        }
        let (Run::Ready(connection) | Run::Sending(connection)) = &self.run else {
            return false;
        };
        let update = connection.take();
        if update.text.is_empty() && update.finished.is_none() && update.status.is_none() {
            return false;
        }
        if let Some(message) = update.status {
            self.status = Some(message);
        }
        if let Some(turn) = self.turns.last_mut() {
            turn.reply.push_str(&update.text);
        }
        match update.finished {
            Some(Ok(())) if self.stopping() => self.run = Run::Stopped,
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
        self.status = None;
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
    pub fn t3_busy(&self) -> bool {
        self.threads
            .iter()
            .any(|t| t.provider.driver == Driver::T3 && t.sending())
    }

    pub fn is_open(&self) -> bool {
        self.visibility == Visibility::Open
    }

    pub fn select(&mut self, provider: &Provider) {
        let previous = self
            .threads
            .iter()
            .find(|t| t.provider.id == provider.id && t.provider.driver == provider.driver);
        let selected = previous.map_or(provider, |t| &t.provider).clone();
        self.choose(&selected);
    }

    pub fn choose(&mut self, provider: &Provider) {
        self.model = Default::default();
        if let Some(index) = self.threads.iter().position(|t| t.provider == *provider) {
            self.threads[..=index].rotate_right(1);
        } else {
            self.threads.insert(0, Thread::new(provider.clone()));
        }
    }

    pub fn poll(&mut self, providers: &[Provider], t3: &t3::State) -> bool {
        let count = self.threads.len();
        self.threads.retain(|thread| match thread.provider.driver {
            Driver::T3 => t3
                .models(&thread.provider.id)
                .contains(&thread.provider.model),
            _ => providers.contains(&thread.provider),
        });
        if self.is_open()
            && self.threads.is_empty()
            && let Some(first) = t3.all(providers).next()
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
    t3::refresh(s);
    s.chat
        .poll(&settings::prefs().providers, &s.ext.settings.t3);
    if !s.chat.threads.is_empty() {
        tx.focus(panel::COMPOSER, false);
    }
}

fn send(s: &mut Ink, tx: &mut Tx) {
    if tabs::is_leaving(s) {
        return;
    }
    let thread = s.chat.active();
    if thread.provider.driver == Driver::T3 && !ink_provider::t3::connected() {
        t3::connect(s);
        return;
    }
    if let Err(error) = thread.send(s.link.clone(), &s.pipe, s.server.as_ref()) {
        thread.run = Run::Failed(error.to_string());
    }
    tx.focus(panel::COMPOSER, false);
}
