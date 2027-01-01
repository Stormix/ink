//! Each conversation uses a local program or a T3 Code scratch thread.

mod acp;
mod activity;
mod ask;
mod cli;
mod connection;
mod draft;
pub mod models;
mod partial;
mod past;
mod picture;
mod process;
pub mod program;
pub mod t3;
mod trust;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

pub use activity::{AgentRun, Event, Status, Step, ToolCall, Usage};
pub use ask::{Answer, Ask, Kind};
use connection::Connection;
pub use connection::Home;
pub use draft::Draft;
pub use past::Past;
pub use picture::{MOST_PICTURES, Picture};
use process::Process;
pub use trust::trusts;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Driver {
    #[default]
    Codex,
    Claude,
    Acp,
    #[serde(skip)]
    T3,
}

impl Driver {
    pub fn supports_steering(self) -> bool {
        matches!(self, Self::Claude | Self::T3)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub driver: Driver,
    pub executable: String,
    pub args: Vec<String>,
    pub model: String,
    #[serde(skip)]
    pub options: models::Options,
    /// For a program from T3 Code, the folder to read its connection from.
    #[serde(skip)]
    pub home: Option<Home>,
}

impl Provider {
    pub fn same_connection(&self, other: &Self) -> bool {
        self.id == other.id
            && self.driver == other.driver
            && self.executable == other.executable
            && self.args == other.args
            && self.name == other.name
            && self.home == other.home
    }

    /// Whether the user set this provider up in T3 Code. Ink starts the program itself unless the
    /// driver is [`Driver::T3`].
    pub fn from_t3(&self) -> bool {
        self.id.starts_with(t3::PREFIX)
    }
}

pub struct Canvas {
    pub command: String,
    pub args: Vec<String>,
}

#[derive(Default)]
pub struct Update {
    pub text: String,
    pub steer_declined: bool,
    /// Byte offset in the full reply when the event was first seen in this batch.
    pub events: Vec<(usize, Event)>,
    /// Canvas programs the provider is writing, newest state only.
    pub drafts: Vec<Draft>,
    /// What waits for the user's permission now, when that changed.
    pub asks: Option<Vec<Ask>>,
    pub status: Option<String>,
    pub finished: Option<Result<(), String>>,
}

impl Update {
    /// Nothing the reader still has to be woken for.
    fn is_empty(&self) -> bool {
        self.text.is_empty()
            && self.events.is_empty()
            && self.drafts.is_empty()
            && self.asks.is_none()
    }
}

/// What the user sends in one turn.
struct Message {
    text: String,
    pictures: Vec<Picture>,
    steering: mpsc::Receiver<String>,
}

struct Prompt {
    text: String,
    images: Vec<picture::Encoded>,
}

/// The most images Ink sends with one message to a provider that takes more than T3 Code.
const MOST_SENT: usize = 20;

/// How many images each picture of a message arrives as. A tall one is split from top to bottom,
/// because its text would be too small in one image.
pub fn parts(driver: Driver, pictures: &[Picture]) -> Vec<usize> {
    let most = match driver {
        Driver::T3 => MOST_PICTURES,
        _ => MOST_SENT,
    };
    picture::share(pictures, most)
}

pub struct Conversation {
    prompts: mpsc::Sender<Message>,
    steering: Option<mpsc::Sender<String>>,
    answers: mpsc::UnboundedSender<(String, Answer)>,
    output: Arc<Mutex<Update>>,
    past: Arc<Mutex<Past>>,
    // Dropping the conversation cancels even a provider blocked on I/O.
    lifetime: Option<oneshot::Sender<()>>,
}

impl Conversation {
    /// `project` is the folder the agent works in, which the user has to
    /// [trust](trusts()). Without one it gets an empty folder. A `past`
    /// conversation that [fits](Past::fits) continues, in its own folder.
    pub fn start(
        provider: Provider,
        canvas: Option<Canvas>,
        project: Option<PathBuf>,
        past: Option<Past>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::open(provider, canvas, project, past, false, wake)
    }

    /// Asks one thing without canvas tools. Codex and Claude Code don't save it, T3 Code archives
    /// its thread, and an ACP agent may keep it.
    pub fn once(
        provider: Provider,
        prompt: String,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let mut conversation = Self::open(provider, None, None, None, true, wake)?;
        conversation.send(prompt, vec![])?;
        Ok(conversation)
    }

    fn open(
        provider: Provider,
        canvas: Option<Canvas>,
        project: Option<PathBuf>,
        past: Option<Past>,
        once: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let from_t3 = provider.driver == Driver::T3;
        let (prompts, input) = mpsc::channel(1);
        let (answers, decisions) = mpsc::unbounded_channel();
        let (lifetime, cancelled) = oneshot::channel();
        let output = Arc::new(Mutex::new(Update::default()));
        let pending = output.clone();
        let place = match past.filter(|past| past.fits(&provider)) {
            Some(past) => past,
            None => Past::new(provider.clone(), project)?,
        };
        let past = Arc::new(Mutex::new(place.clone()));
        let latest = past.clone();
        let wake = Arc::new(wake);
        std::thread::Builder::new()
            .name("ink-provider".into())
            .spawn(move || {
                let run = || -> Result<()> {
                    let mut session = Session {
                        provider,
                        canvas,
                        once,
                        place,
                        latest,
                        input,
                        steering: mpsc::channel(1).1,
                        answers: decisions,
                        asks: Vec::new(),
                        output: pending.clone(),
                        wake: wake.clone(),
                        bytes: 0,
                        activity: activity::Activity::default(),
                        drafting: HashSet::new(),
                    };
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?;
                    runtime.block_on(async {
                        if from_t3 {
                            return t3::run(&mut session, cancelled).await;
                        }
                        let talk = async {
                            match session.provider.driver {
                                Driver::Acp => acp::run(&mut session).await,
                                Driver::Codex | Driver::Claude => cli::run(&mut session).await,
                                Driver::T3 => unreachable!(),
                            }
                        };
                        tokio::select! {
                            biased;
                            _ = cancelled => Ok(()),
                            result = talk => result,
                        }
                    })
                };
                let result = run();
                if from_t3 || result.is_err() {
                    pending.lock().unwrap().finished =
                        Some(result.map_err(|error| error.to_string()));
                    wake();
                }
            })?;
        Ok(Self {
            prompts,
            steering: None,
            answers,
            output,
            past,
            lifetime: Some(lifetime),
        })
    }

    pub fn send(&mut self, text: String, pictures: Vec<Picture>) -> Result<()> {
        ensure!(!text.trim().is_empty(), "Enter a message.");
        ensure!(
            pictures.len() <= MOST_PICTURES,
            "A message can have up to {MOST_PICTURES} images."
        );
        // A follow-up racing completion must never enter a later turn.
        let (sender, steering) = mpsc::channel(1);
        self.prompts
            .try_send(Message {
                text,
                pictures,
                steering,
            })
            .map_err(|_| anyhow::anyhow!("The provider isn’t ready. Start a new chat."))?;
        self.steering = Some(sender);
        Ok(())
    }

    pub fn steer(&self, message: String) -> bool {
        self.steering
            .as_ref()
            .is_some_and(|sender| sender.try_send(message).is_ok())
    }

    /// What another conversation needs to go on from here, if the program can do that.
    pub fn past(&self) -> Option<Past> {
        Some(self.past.lock().unwrap().clone()).filter(Past::started)
    }

    /// Decides what an [`Ask`] of the running reply wants to do.
    pub fn answer(&self, ask: &str, answer: Answer) {
        let _ = self.answers.send((ask.into(), answer));
    }

    pub fn take(&self) -> Update {
        std::mem::take(&mut *self.output.lock().unwrap())
    }

    /// Keep receiving the result while T3 confirms the interruption.
    pub fn stop(&mut self) {
        self.lifetime.take();
    }

    pub fn stopping(&self) -> bool {
        self.lifetime.is_none()
    }
}

struct Session {
    provider: Provider,
    canvas: Option<Canvas>,
    once: bool,
    place: Past,
    /// The same as `place`, for the editor.
    latest: Arc<Mutex<Past>>,
    input: mpsc::Receiver<Message>,
    steering: mpsc::Receiver<String>,
    answers: mpsc::UnboundedReceiver<(String, Answer)>,
    /// What waits for an answer, with what the provider needs to get back.
    asks: Vec<(Ask, serde_json::Value)>,
    output: Arc<Mutex<Update>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    bytes: usize,
    activity: activity::Activity,
    /// Tool calls with a draft out.
    drafting: HashSet<String>,
}

impl Session {
    /// Where the agent works.
    fn folder(&self) -> &Path {
        self.place
            .project()
            .filter(|folder| folder.is_dir())
            .unwrap_or(self.place.scratch())
    }

    /// Keeps the ID that continues this conversation, so that a stopped reply can too. Without one
    /// the next message starts a new conversation.
    fn remember(&mut self, id: Option<uuid::Uuid>) {
        if self.place.id != id {
            self.place.id = id;
            self.share_place();
        }
    }

    fn share_place(&self) {
        *self.latest.lock().unwrap() = self.place.clone();
    }

    async fn prompt(&mut self) -> Result<Option<Prompt>> {
        self.bytes = 0;
        self.activity = activity::Activity::default();
        self.drafting.clear();
        let Some(message) = self.input.recv().await else {
            return Ok(None);
        };
        self.steering = message.steering;
        // This thread belongs to the conversation, so scaling here holds up nothing else.
        let mut images = vec![];
        let parts = parts(self.provider.driver, &message.pictures);
        for (picture, parts) in message.pictures.iter().zip(parts) {
            images.extend(picture.encode(parts)?);
        }
        Ok(Some(Prompt {
            images,
            text: message.text,
        }))
    }

    fn status(&self, message: &str) {
        self.output.lock().unwrap().status = Some(message.into());
        (self.wake)();
    }

    fn spawn(&self, args: &[String], mut connection: Connection) -> Result<Process> {
        let grant = self.canvas.as_ref().and_then(|canvas| {
            canvas
                .args
                .windows(2)
                .find(|pair| pair[0] == "--chat-grant" && !pair[1].is_empty())
                .map(|pair| pair[1].clone())
        });
        // Without this, Claude Code holds a tool's arguments back until the model has written all
        // of them.
        if self.provider.driver == Driver::Claude && self.canvas.is_some() {
            let name = "CLAUDE_CODE_ENABLE_FINE_GRAINED_TOOL_STREAMING";
            connection.env.push((name.into(), "1".into()));
        }
        // The reply ends with the turn, so nothing may keep working after it.
        if self.provider.driver == Driver::Claude {
            let name = "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS";
            connection.env.push((name.into(), "1".into()));
        }
        Process::start_with(
            &self.provider.executable,
            args,
            self.folder(),
            grant,
            &connection,
        )
        .with_context(|| {
            let place = if self.provider.from_t3() {
                "binary path in T3 Code"
            } else {
                "executable in Providers"
            };
            format!("Couldn’t start {}. Check the {place}.", self.provider.name)
        })
    }

    fn text(&mut self, text: &str) -> Result<()> {
        self.bytes += text.len();
        ensure!(self.bytes <= 1024 * 1024, "The reply exceeded 1 MiB.");
        let mut output = self.output.lock().unwrap();
        let wake = output.is_empty();
        output.text.push_str(text);
        drop(output);
        if wake {
            (self.wake)();
        }
        Ok(())
    }

    fn done(&mut self) -> Result<()> {
        ensure!(
            self.bytes != 0 || self.activity.has_content(),
            "The provider returned no text or activity."
        );
        self.steering.close();
        self.withdraw_all();
        self.output.lock().unwrap().finished = Some(Ok(()));
        (self.wake)();
        Ok(())
    }
}
