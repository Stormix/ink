//! A page of the editor's own browser, in its panel or on the canvas.
pub use super::access::installed;
pub use super::import::Finalized;
use super::import::{Prepared, Variables};
pub use super::tab::{Engine, Picture, Setup, Shot, destination};
use super::{Access, Import, Session, browser::failed, input, session::Area};
use crate::wire::Fault;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

#[derive(Clone, Debug)]
pub struct Site {
    url: String,
    origin: String,
}

impl Site {
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        let (url, origin) = super::access::canvas_url(raw)?;
        Ok(Self { url, origin })
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn origin(&self) -> &str {
        &self.origin
    }
}

/// Rune delivers points relative to the unclipped surface, even when only part is visible.
pub fn css_point(local: [f32; 2], zoom: f32) -> [f32; 2] {
    local.map(|v| v / zoom)
}

#[derive(Clone, Deserialize, Debug)]
pub struct Pick {
    pub id: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub parent: bool,
    /// Finds the element again on a later visit. Empty when nothing can.
    #[serde(default)]
    pub selector: String,
}

/// From a picked element to one next to it.
#[derive(Clone, Copy, PartialEq)]
pub enum Walk {
    Before,
    After,
    Child,
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub enum Action {
    Visible(bool),
    Reload,
    Back,
    Forward,
    Pointer {
        at: [f32; 2],
        phase: Pointer,
        modifiers: u8,
        count: u8,
    },
    Wheel {
        at: [f32; 2],
        delta: [f32; 2],
        modifiers: u8,
    },
    Text(String),
    Key {
        key: String,
        code: u32,
        modifiers: u8,
    },
    Release,
    Navigate(String),
    /// Goes to an address in place of the visit the page shows, and forgets the way back from it.
    /// It is how a page returns to where it was before it was unloaded.
    Return(String),
    Stop,
    /// The page's size, and how many pixels of the screen each of its own gets.
    Fit([u32; 2], f32),
    Dark(bool),
    Capture {
        ticket: u64,
        shot: Shot,
        /// The page's size for the picture, or the one it has on screen.
        size: Option<[u32; 2]>,
    },
    Pick {
        at: [f32; 2],
        parent: Option<String>,
        ticket: u64,
    },
    Import {
        ticket: u64,
        element: Option<String>,
        layers: bool,
        page: String,
        base: u64,
        at: [f32; 2],
        ask: bool,
    },
    /// Picks the element beside or inside a picked one.
    Step {
        from: String,
        to: Walk,
        ticket: u64,
    },
    /// Asks where the page is, and can pause its scripts until it is woken.
    Rest {
        freeze: bool,
    },
    /// Runs a paused page again, and can put it back at a place from `Event::Rested`.
    Wake {
        place: Option<String>,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pointer {
    Down,
    Move,
    Up,
}

pub struct Edit {
    pub ticket: u64,
    pub layers: bool,
    pub commands: Vec<ink_model::Command>,
    pub root: String,
    pub base: u64,
    pub page: String,
    pub report: Value,
    pub preview: Option<Image>,
    label: String,
    variables: Variables,
}

impl Edit {
    pub fn from_prepared(
        prepared: Prepared,
        ticket: u64,
        layers: bool,
        page: String,
        base: u64,
    ) -> Result<Self, Fault> {
        if !prepared.commands.iter().any(|command| {
            matches!(command, ink_model::Command::Create { node, .. } if node.id == prepared.root)
        }) {
            return Err(failed("Missing imported frame"));
        }
        Ok(Self {
            ticket,
            layers,
            page,
            base,
            preview: None,
            root: prepared.root,
            commands: prepared.commands,
            report: prepared.report,
            label: prepared.label,
            variables: prepared.variables,
        })
    }

    pub fn finalize(self, known: &BTreeMap<String, ink_model::Variable>) -> Finalized {
        Prepared {
            root: self.root,
            commands: self.commands,
            report: self.report,
            label: self.label,
            variables: self.variables,
        }
        .finalize(Some(known))
    }
}

pub enum Event {
    Location(String),
    Route(String),
    Blocked(Vec<String>),
    Error(String),
    Failed(String),
    Picked(u64, Option<Pick>),
    Imported(Edit),
    /// What the page looks like, and its size in its own pixels.
    Frame(Image, [u32; 2]),
    /// Text that was copied from the page.
    Copied(String),
    /// The pointer's shape, by its name in CSS.
    Cursor(String),
    /// The page could not be opened, but another one can.
    Unavailable(String),
    Loading(bool),
    About {
        title: String,
        back: bool,
        forward: bool,
    },
    Icon(Image),
    /// The page asked for a new window.
    Popup(String),
    Progress(f32),
    Captured(Picture),
    /// The reason is empty after a cancelled capture.
    NotCaptured(u64, String),
    /// Where the page is scrolled to, for `Action::Wake`, and how many of its fields were changed.
    Rested {
        place: String,
        unsaved: u32,
        frozen: bool,
    },
    /// The page runs again. `returned` says whether it got back to the place it was given.
    Woke {
        returned: Option<bool>,
    },
}

pub(super) struct Shared {
    reads: mpsc::Sender<PageRead>,
    commands: Mutex<VecDeque<(u64, Action)>>,
    ready: Notify,
    events: Mutex<VecDeque<(u64, Event)>>,
    generation: AtomicU64,
    /// The generation the open document came with. Addresses can change without a new one.
    document: AtomicU64,
    /// Held by whoever relies on Ink's script in the page, which each of them sets up anew.
    pub(super) script: tokio::sync::Mutex<()>,
    pub(super) cancelled: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}
impl Shared {
    pub(super) async fn next(&self) -> (u64, Action) {
        loop {
            if let Some(item) = self.commands.lock().unwrap().pop_front() {
                return item;
            }
            self.ready.notified().await;
        }
    }

    pub(super) fn epoch(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub(super) fn document(&self) -> u64 {
        self.document.load(Ordering::Acquire)
    }
    pub(super) fn publish(&self, epoch: u64, event: Event) {
        let mut events = self.events.lock().unwrap();
        // Only the latest of these matters.
        if matches!(event, Event::Frame(..)) {
            events.retain(|(_, e)| !matches!(e, Event::Frame(..)));
        } else if matches!(event, Event::Progress(_)) {
            events.retain(|(_, e)| !matches!(e, Event::Progress(_)));
        }
        let wake = events.is_empty();
        events.push_back((epoch, event));
        drop(events);
        if wake {
            (self.wake)()
        }
    }
}
pub struct Canvas {
    shared: Arc<Shared>,
    _close: oneshot::Sender<()>,
}

/// One visit, even if the same tab later returns to this address.
#[derive(Clone)]
pub struct SharedPage {
    epoch: u64,
    url: String,
    tab: Weak<Shared>,
}

pub(super) struct PageRead {
    pub epoch: u64,
    pub tool: String,
    pub arguments: Value,
    pub reply: oneshot::Sender<Result<Value, Fault>>,
}

fn unavailable() -> Fault {
    Fault::new(
        "no_page",
        "The shared page changed or closed. Ask the user to send its current URL again.",
    )
}

impl SharedPage {
    pub fn current(&self) -> bool {
        self.tab
            .upgrade()
            .is_some_and(|tab| tab.epoch() == self.epoch && !tab.reads.is_closed())
    }

    pub fn matches(&self, url: &str) -> bool {
        super::chat::same_address(&self.url, url)
    }

    pub(super) async fn read(&self, tool: &str, arguments: Value) -> Result<Value, Fault> {
        let (reply, result) = oneshot::channel();
        let tab = self.tab.upgrade().ok_or_else(unavailable)?;
        tab.reads
            .try_send(PageRead {
                epoch: self.epoch,
                tool: tool.into(),
                arguments,
                reply,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Closed(_) => unavailable(),
                mpsc::error::TrySendError::Full(_) => {
                    Fault::new("busy", "The page is busy. Try again.")
                }
            })?;
        let info = result.await.map_err(|_| unavailable())??;
        if info["url"] != self.url || !self.current() {
            return Err(unavailable());
        }
        Ok(info)
    }
}

impl Canvas {
    pub fn share(&self, epoch: u64, url: &str) -> Option<SharedPage> {
        (epoch != 0 && epoch == self.generation()).then(|| SharedPage {
            epoch,
            url: url.into(),
            tab: Arc::downgrade(&self.shared),
        })
    }

    /// A tab of the browser. `wake` is called when the page has something to say.
    pub fn tab(setup: Setup, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        let (reads, requests) = mpsc::channel(4);
        let shared = Arc::new(Shared {
            reads,
            commands: Mutex::default(),
            ready: Notify::new(),
            events: Mutex::default(),
            generation: AtomicU64::new(0),
            document: AtomicU64::new(0),
            script: tokio::sync::Mutex::default(),
            cancelled: AtomicBool::new(false),
            wake: Box::new(wake),
        });
        let worker = shared.clone();
        let (close, closed) = oneshot::channel();
        std::thread::Builder::new()
            .name("ink-browser".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| failed(e.to_string()))
                    .and_then(|rt| {
                        rt.block_on(async {
                            tokio::select! {
                                _ = closed => Ok(()),
                                result = super::tab::run(&worker, setup, requests) => result,
                            }
                        })
                    });
                if let Err(e) = result {
                    let message = if e.message.contains("ERR_CONNECTION_REFUSED") {
                        "Start the server or check the port, then retry.".into()
                    } else if e.code=="web_blocked" {
                        "This page needs a different origin. Check the address and open it directly.".into()
                    } else {
                        e.message
                    };
                    worker.publish(worker.epoch(), Event::Failed(message));
                }
            })?;
        Ok(Self {
            shared,
            _close: close,
        })
    }

    /// Ends the capture that is running.
    pub fn cancel_capture(&self) {
        self.shared.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn generation(&self) -> u64 {
        self.shared.epoch()
    }
    pub fn take(&self) -> VecDeque<(u64, Event)> {
        std::mem::take(&mut *self.shared.events.lock().unwrap())
    }
    pub fn send(&self, epoch: u64, action: Action) {
        let mut q = self.shared.commands.lock().unwrap();
        if input::merge(&mut q, &action) {
            return;
        }
        // Dragging the panel's edge asks for many sizes, and the page only needs the last.
        if matches!(action, Action::Fit(..)) {
            q.retain(|(_, waiting)| !matches!(waiting, Action::Fit(..)));
        }
        if let Some((previous, last)) = q.back()
            && *previous == epoch
            && matches!(
                (last, &action),
                (
                    Action::Pick { parent: None, .. },
                    Action::Pick { parent: None, .. }
                )
            )
        {
            q.pop_back();
        }
        q.push_back((epoch, action));
        drop(q);
        self.shared.ready.notify_one();
    }
}

pub(super) struct Viewer {
    shared: Arc<Shared>,
    access: Arc<Access>,
    main_frame: String,
    frames: watch::Sender<Option<(u64, String)>>,
    loading: watch::Sender<bool>,
}
impl Viewer {
    pub(super) fn new(
        shared: Arc<Shared>,
        access: Arc<Access>,
        frames: watch::Sender<Option<(u64, String)>>,
        loading: watch::Sender<bool>,
    ) -> Self {
        Self {
            shared,
            access,
            main_frame: String::new(),
            frames,
            loading,
        }
    }

    pub(super) fn event(&mut self, method: &str, params: &Value) {
        let s = &self.shared;
        match method {
            "Page.screencastFrame" => {
                if let Some(data) = params["data"].as_str() {
                    self.frames
                        .send_replace(Some((s.document(), data.to_owned())));
                }
            }
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                let frame = &params["frame"];
                self.main_frame = frame["id"].as_str().unwrap_or_default().into();
                let epoch = s.generation.fetch_add(1, Ordering::AcqRel) + 1;
                self.access.moved(frame["url"].as_str().unwrap_or_default());
                if frame["url"] != "about:blank" {
                    s.document.store(epoch, Ordering::Release);
                }
                if frame["unreachableUrl"].is_string() {
                    s.publish(
                        epoch,
                        Event::Unavailable("Check the address or the server, then retry.".into()),
                    )
                } else if let Some(url) = frame["url"].as_str().filter(|url| *url != "about:blank")
                {
                    // The browser keeps the place on the page apart.
                    let place = frame["urlFragment"].as_str().unwrap_or_default();
                    s.publish(epoch, Event::Location(format!("{url}{place}")))
                }
            }
            "Page.navigatedWithinDocument"
                if params["frameId"].as_str() == Some(&self.main_frame) =>
            {
                if let Some(url) = params["url"].as_str() {
                    let epoch = s.generation.fetch_add(1, Ordering::AcqRel) + 1;
                    s.publish(epoch, Event::Route(url.into()));
                }
            }
            "Page.frameStartedLoading" | "Page.frameStoppedLoading"
                if params["frameId"].as_str() == Some(&self.main_frame) =>
            {
                self.loading
                    .send_replace(method == "Page.frameStartedLoading");
            }
            "Page.windowOpen" => {
                if let Some(url) = params["url"]
                    .as_str()
                    .filter(|url| url.starts_with("http") && self.access.allows(url))
                {
                    s.publish(s.epoch(), Event::Popup(url.to_owned()));
                }
            }
            "Inspector.targetCrashed" => s.publish(
                s.epoch(),
                Event::Failed("Browser closed unexpectedly. Retry to reconnect.".into()),
            ),
            _ => {}
        }
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Image, Fault> {
    let image = image::load_from_memory(bytes)
        .map_err(|_| failed("Could not read the page image"))?
        .into_rgba8();
    Ok(Image {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}
/// A picture file as pixels, no wider than `most`.
pub fn picture(file: &[u8], most: u32) -> Option<Image> {
    let image = image::load_from_memory(file).ok()?;
    let image = match image.width() > most {
        true => image.resize(most, u32::MAX, image::imageops::FilterType::Triangle),
        false => image,
    }
    .into_rgba8();
    Some(Image {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}
/// Starts reading a picture on another thread.
pub(super) fn read(data: String) -> JoinHandle<Result<Image, Fault>> {
    tokio::task::spawn_blocking(move || {
        let bytes = STANDARD
            .decode(data)
            .map_err(|_| failed("Invalid page image"))?;
        decode(&bytes)
    })
}
/// Picks and imports elements.
pub(super) async fn handle(
    session: &Session,
    s: &Shared,
    epoch: u64,
    action: Action,
) -> Result<(), Fault> {
    let _turn = s.script.lock().await;
    match action {
        Action::Pick {
            at: [x, y],
            parent,
            ticket,
        } => {
            let page = session.enter().await?;
            let found = session
                .run(&page, &format!("ink.pick({x},{y},{})", json!(parent)))
                .await?;
            let pick =
                serde_json::from_value(found).map_err(|_| failed("Could not pick that element"))?;
            s.publish(epoch, Event::Picked(ticket, pick));
        }
        Action::Step { from, to, ticket } => {
            let page = session.enter().await?;
            let to = match to {
                Walk::Before => "before",
                Walk::After => "after",
                Walk::Child => "child",
            };
            let found = session
                .run(&page, &format!("ink.step({},{})", json!(from), json!(to)))
                .await?;
            let pick =
                serde_json::from_value(found).map_err(|_| failed("Could not pick that element"))?;
            s.publish(epoch, Event::Picked(ticket, pick));
        }
        Action::Import {
            ticket,
            element,
            layers,
            page,
            base,
            at: [x, y],
            ask,
        } => {
            let target = session.enter().await?;
            let viewport = if element.is_none() {
                let view = session.run(&target, "ink.page().viewport").await?;
                let number = |k: &str| view[k].as_f64().unwrap_or_default();
                Some(Area {
                    x: number("scroll_x"),
                    y: number("scroll_y"),
                    width: number("width"),
                    height: number("height"),
                })
            } else {
                None
            };
            let request: Import = super::parse(json!({
                "document_id":"local","page_id":page,"base_revision":base,
                "request_id":uuid::Uuid::new_v4().to_string(),"x":x,"y":y,
                "element":element,"mode":if layers{"layers"}else{"image"}
            }))?;
            request.check()?;
            let prepared = request.run_in(session, &target, viewport).await?;
            if let Some(id) = element {
                session.node_of(&target, &id).await?;
            }
            let mut edit = Edit::from_prepared(prepared, ticket, layers, page, base)?;
            if !layers {
                for command in &mut edit.commands {
                    if let ink_model::Command::Create { node, .. } = command {
                        node.name = if ask {
                            "Web element"
                        } else {
                            "Viewport capture"
                        }
                        .into();
                    }
                }
            }
            if ask {
                let data = edit
                    .commands
                    .iter()
                    .find_map(|c| match c {
                        ink_model::Command::PutAsset { asset, .. } => Some(&asset.data),
                        _ => None,
                    })
                    .ok_or_else(|| failed("Missing image"))?;
                edit.preview = Some(decode(data)?);
            }
            s.publish(epoch, Event::Imported(edit));
        }
        _ => {}
    }
    Ok(())
}
