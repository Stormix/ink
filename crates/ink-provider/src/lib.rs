//! One local provider session per conversation. Only the optional tool configuration
//! knows how to reach a canvas. Credentials belong to the provider.

mod acp;
mod cli;
mod process;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use process::Process;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Driver {
    #[default]
    Codex,
    Claude,
    Acp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub driver: Driver,
    pub executable: String,
    pub args: Vec<String>,
    pub model: String,
}

pub struct Canvas {
    pub command: String,
    pub args: Vec<String>,
}

#[derive(Default)]
pub struct Update {
    pub text: String,
    pub finished: Option<Result<(), String>>,
}

pub struct Conversation {
    prompts: mpsc::Sender<String>,
    output: Arc<Mutex<Update>>,
    // Dropping the conversation cancels even a provider blocked on I/O.
    _lifetime: oneshot::Sender<()>,
}

impl Conversation {
    pub fn start(
        provider: Provider,
        canvas: Option<Canvas>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let (prompts, input) = mpsc::channel(1);
        let (lifetime, cancelled) = oneshot::channel();
        let output = Arc::new(Mutex::new(Update::default()));
        let pending = output.clone();
        let wake = Arc::new(wake);
        std::thread::Builder::new()
            .name("ink-provider".into())
            .spawn(move || {
                let run = || -> Result<()> {
                    let dir = tempfile::Builder::new().prefix("ink-chat-").tempdir()?;
                    let mut session = Session {
                        provider,
                        canvas,
                        cwd: dir.path().to_owned(),
                        input,
                        output: pending.clone(),
                        wake: wake.clone(),
                        bytes: 0,
                    };
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?;
                    runtime.block_on(async {
                        let talk = async {
                            match session.provider.driver {
                                Driver::Acp => acp::run(&mut session).await,
                                Driver::Codex | Driver::Claude => cli::run(&mut session).await,
                            }
                        };
                        tokio::select! {
                            biased;
                            _ = cancelled => Ok(()),
                            result = talk => result,
                        }
                    })
                };
                if let Err(error) = run() {
                    pending.lock().unwrap().finished = Some(Err(error.to_string()));
                    wake();
                }
            })?;
        Ok(Self {
            prompts,
            output,
            _lifetime: lifetime,
        })
    }

    pub fn send(&self, prompt: String) -> Result<()> {
        ensure!(!prompt.trim().is_empty(), "Enter a message.");
        self.prompts
            .try_send(prompt)
            .map_err(|_| anyhow::anyhow!("The provider isn’t ready. Start a new chat."))
    }

    pub fn take(&self) -> Update {
        std::mem::take(&mut *self.output.lock().unwrap())
    }
}

struct Session {
    provider: Provider,
    canvas: Option<Canvas>,
    cwd: PathBuf,
    input: mpsc::Receiver<String>,
    output: Arc<Mutex<Update>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    bytes: usize,
}

impl Session {
    async fn prompt(&mut self) -> Option<String> {
        self.bytes = 0;
        self.input.recv().await
    }

    fn spawn(&self, args: &[String]) -> Result<Process> {
        Process::start(&self.provider.executable, args, &self.cwd).with_context(|| {
            format!(
                "Couldn’t start {}. Check the executable in Providers.",
                self.provider.name
            )
        })
    }

    fn text(&mut self, text: &str) -> Result<()> {
        self.bytes += text.len();
        ensure!(self.bytes <= 1024 * 1024, "The reply exceeded 1 MiB.");
        let mut output = self.output.lock().unwrap();
        let wake = output.text.is_empty();
        output.text.push_str(text);
        drop(output);
        if wake {
            (self.wake)();
        }
        Ok(())
    }

    fn done(&self) -> Result<()> {
        ensure!(self.bytes != 0, "The provider returned no text.");
        self.output.lock().unwrap().finished = Some(Ok(()));
        (self.wake)();
        Ok(())
    }
}
