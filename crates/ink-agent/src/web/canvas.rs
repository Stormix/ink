//! A local viewport for the editor. Each instance owns a fresh browser, independent of MCP.
use super::{Access, Import, Session, browser::failed, session::Area};
use crate::wire::Fault;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::{Notify, oneshot, watch};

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
}

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub enum Action {
    Visible(bool),
    Resize(u32, u32),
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
    pub pictures: usize,
    pub omitted: usize,
    pub preview: Option<Image>,
}
pub enum Event {
    Location(String),
    Route(String),
    Blocked(Vec<String>),
    Still,
    Live,
    Error(String),
    Failed(String),
    Picked(u64, Option<Pick>),
    Imported(Edit),
    Frame(Image),
}

struct Shared {
    commands: Mutex<VecDeque<(u64, Action)>>,
    ready: Notify,
    events: Mutex<VecDeque<(u64, Event)>>,
    generation: AtomicU64,
    wake: Box<dyn Fn() + Send + Sync>,
}
impl Shared {
    async fn next(&self) -> (u64, Action) {
        loop {
            if let Some(item) = self.commands.lock().unwrap().pop_front() {
                return item;
            }
            self.ready.notified().await;
        }
    }

    fn epoch(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    fn publish(&self, epoch: u64, event: Event) {
        let mut events = self.events.lock().unwrap();
        if matches!(event, Event::Frame(_)) {
            events.retain(|(_, e)| !matches!(e, Event::Frame(_)));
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

impl Canvas {
    pub fn start(
        site: Site,
        dimensions: [u32; 2],
        wake: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            commands: Mutex::default(),
            ready: Notify::new(),
            events: Mutex::default(),
            generation: AtomicU64::new(0),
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
                                result = run(&worker, site, dimensions) => result,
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

    pub fn generation(&self) -> u64 {
        self.shared.epoch()
    }
    pub fn take(&self) -> VecDeque<(u64, Event)> {
        std::mem::take(&mut *self.shared.events.lock().unwrap())
    }
    pub fn send(&self, epoch: u64, action: Action) {
        let mut q = self.shared.commands.lock().unwrap();
        if let Some((previous, last)) = q.back_mut()
            && *previous == epoch
        {
            match (last, &action) {
                (
                    Action::Pointer {
                        phase: Pointer::Move,
                        ..
                    },
                    Action::Pointer {
                        phase: Pointer::Move,
                        ..
                    },
                )
                | (Action::Pick { parent: None, .. }, Action::Pick { parent: None, .. })
                | (Action::Resize(..), Action::Resize(..)) => {
                    q.pop_back();
                }
                (
                    Action::Wheel {
                        delta, modifiers, ..
                    },
                    Action::Wheel {
                        delta: d,
                        modifiers: m,
                        ..
                    },
                ) if modifiers == m => {
                    delta[0] += d[0];
                    delta[1] += d[1];
                    return;
                }
                _ => {}
            }
        }
        q.push_back((epoch, action));
        drop(q);
        self.shared.ready.notify_one();
    }
}

pub(super) struct Viewer {
    shared: Arc<Shared>,
    main_frame: String,
    frames: watch::Sender<Option<(u64, String)>>,
}
impl Viewer {
    pub(super) fn event(&mut self, method: &str, params: &Value) {
        let s = &self.shared;
        match method {
            "Page.screencastFrame" => {
                if let Some(data) = params["data"].as_str() {
                    self.frames.send_replace(Some((s.epoch(), data.to_owned())));
                }
            }
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                let frame = &params["frame"];
                self.main_frame = frame["id"].as_str().unwrap_or_default().into();
                let epoch = s.generation.fetch_add(1, Ordering::AcqRel) + 1;
                if frame["unreachableUrl"].is_string() {
                    s.publish(
                        epoch,
                        Event::Failed("Page unavailable. Check the server and retry.".into()),
                    )
                } else if let Some(url) = frame["url"].as_str() {
                    s.publish(epoch, Event::Location(url.to_owned()))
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
            "Inspector.targetCrashed" => s.publish(
                s.epoch(),
                Event::Failed("Browser closed unexpectedly. Retry to reconnect.".into()),
            ),
            _ => {}
        }
    }
}

fn decode(bytes: &[u8]) -> Result<Image, Fault> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|_| failed("Could not read the page image"))?
        .into_rgba8();
    Ok(Image {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}
async fn show(s: &Shared, epoch: u64, data: String, dimensions: [u32; 2]) -> Result<bool, Fault> {
    let image = tokio::task::spawn_blocking(move || {
        let bytes = STANDARD
            .decode(data)
            .map_err(|_| failed("Invalid page image"))?;
        decode(&bytes)
    })
    .await
    .map_err(|_| failed("Page image failed"))??;
    if epoch == s.epoch() && [image.width, image.height] == dimensions {
        s.publish(epoch, Event::Frame(image));
        return Ok(true);
    }
    Ok(false)
}

async fn stream(session: &Session, visible: bool) -> Result<bool, Fault> {
    if !visible {
        let _ = session.send("Page.stopScreencast", json!({})).await;
        return Ok(false);
    }
    Ok(session
        .send(
            "Page.startScreencast",
            json!({"format":"png","everyNthFrame":1}),
        )
        .await
        .is_ok())
}

async fn still(s: &Shared, session: &Session, dimensions: [u32; 2]) -> Result<(), Fault> {
    let epoch = s.epoch();
    let result = session
        .send("Page.captureScreenshot", json!({"format":"png"}))
        .await?;
    let data = result["data"]
        .as_str()
        .ok_or_else(|| failed("Page unavailable"))?;
    show(s, epoch, data.into(), dimensions).await.map(|_| ())
}

async fn run(s: &Arc<Shared>, site: Site, mut dimensions: [u32; 2]) -> Result<(), Fault> {
    let rules = [site.origin];
    let access = Access::new("edge", &rules)
        .or_else(|_| Access::new("chrome", &rules))
        .map_err(|_| failed("Install Microsoft Edge or Google Chrome, then retry."))?;
    let session = Session::start(Arc::new(access)).await?;
    let (frames, mut received) = watch::channel(None);
    session.browser.watch(Viewer {
        shared: s.clone(),
        main_frame: String::new(),
        frames,
    });
    session
        .send(
            "Page.setInterceptFileChooserDialog",
            json!({"enabled":true}),
        )
        .await?;
    let open = super::parse(json!({"url":site.url,"width":dimensions[0],"height":dimensions[1]}))?;
    let info = session.open(open).await?;
    if let Some(blocked) = info["blocked"]["addresses"].as_array() {
        s.publish(
            s.epoch(),
            Event::Blocked(
                blocked
                    .iter()
                    .filter_map(|u| u.as_str().map(str::to_owned))
                    .collect(),
            ),
        )
    }
    let mut visible = true;
    let mut live = stream(&session, true).await?;
    if !live {
        s.publish(s.epoch(), Event::Still);
    }
    still(s, &session, dimensions).await?;
    let mut first_frame = live.then(tokio::time::Instant::now);
    let mut mouse = None;
    let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(2));
    loop {
        let (epoch, action) = tokio::select! {
            command = s.next() => command,
            _ = heartbeat.tick() => {
                if !session.is_running() {
                    return Err(failed("Browser disconnected. Retry to reconnect."))
                }
                if visible && first_frame.is_some_and(|start| start.elapsed().as_secs() >= 3) {
                    live = stream(&session, false).await?;
                    first_frame = None;
                    s.publish(s.epoch(), Event::Still);
                }
                let blocked = session.browser.take_blocked();
                if !blocked.is_empty() {
                    s.publish(s.epoch(), Event::Blocked(blocked));
                }
                continue;
            }
            result = received.changed() => {
                if result.is_err() {
                    return Err(failed("Browser disconnected"))
                }
                let frame = received.borrow_and_update().clone();
                if live && visible && let Some((epoch, data)) = frame
                    && show(s, epoch, data, dimensions).await? && first_frame.take().is_some()
                {
                    s.publish(epoch, Event::Live);
                }
                continue;
            }
        };
        match action {
            Action::Visible(on) if on != visible => {
                visible = on;
                live = stream(&session, on).await?;
                if on {
                    first_frame = live.then(tokio::time::Instant::now);
                    if !live {
                        s.publish(s.epoch(), Event::Still);
                    }
                    still(s, &session, dimensions).await?;
                }
            }
            Action::Visible(_) => {}
            Action::Resize(w, h) => {
                dimensions = [w.clamp(200, 4096), h.clamp(200, 4096)];
                session
                    .send(
                        "Emulation.setDeviceMetricsOverride",
                        json!({
                            "width": dimensions[0], "height": dimensions[1],
                            "deviceScaleFactor": 1, "mobile": false
                        }),
                    )
                    .await?;
                if visible {
                    still(s, &session, dimensions).await?;
                }
            }
            Action::Back | Action::Forward | Action::Reload => {
                let result = match action {
                    Action::Reload => session.send("Page.reload", json!({})).await.map(|_| ()),
                    _ => {
                        session
                            .travel(if matches!(action, Action::Back) {
                                -1
                            } else {
                                1
                            })
                            .await
                    }
                };
                if let Err(e) = result {
                    s.publish(epoch, Event::Error(e.message))
                }
                if !live && visible {
                    session.report().await?;
                    still(s, &session, dimensions).await?;
                }
            }
            _ if epoch != s.epoch() && !matches!(action, Action::Release) => {}
            _ => {
                if let Err(e) = handle(&session, s, epoch, action, &mut mouse).await {
                    let message = if e.message.contains("no longer on the page") {
                        "That element was replaced. Pick it again.".into()
                    } else {
                        e.message
                    };
                    s.publish(epoch, Event::Error(message));
                }
            }
        }
    }
}

async fn handle(
    session: &Session,
    s: &Shared,
    epoch: u64,
    action: Action,
    mouse: &mut Option<[f32; 2]>,
) -> Result<(), Fault> {
    match action {
        Action::Release => {
            if let Some([x, y]) = mouse.take() {
                session
                    .send(
                        "Input.dispatchMouseEvent",
                        json!({"type":"mouseReleased","x":x,"y":y,"button":"left","buttons":0}),
                    )
                    .await?;
            }
        }
        Action::Pointer {
            at: [x, y],
            phase,
            modifiers,
            count,
        } => {
            let ty = match phase {
                Pointer::Down => "mousePressed",
                Pointer::Move => "mouseMoved",
                Pointer::Up => "mouseReleased",
            };
            if phase == Pointer::Down || mouse.is_some() {
                *mouse = Some([x, y]);
            }
            let button = if mouse.is_some() { "left" } else { "none" };
            if phase == Pointer::Up {
                *mouse = None;
            }
            session
                .send(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": ty, "x": x, "y": y, "button": button, "modifiers": modifiers,
                        "buttons": u8::from(mouse.is_some()), "clickCount": count
                    }),
                )
                .await?;
        }
        Action::Wheel {
            at: [x, y],
            delta: [dx, dy],
            modifiers,
        } => {
            session
                .send(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mouseWheel", "x": x, "y": y, "deltaX": dx,
                        "deltaY": dy, "modifiers": modifiers
                    }),
                )
                .await?;
        }
        Action::Text(_) | Action::Key { .. } => {
            let page = session.enter().await?;
            if !session
                .run(&page, "ink.canType()")
                .await?
                .as_bool()
                .unwrap_or(false)
            {
                return Err(failed(
                    "Use an external browser for private fields or embedded pages.",
                ));
            }
            if let Action::Text(text) = action {
                session
                    .send("Input.insertText", json!({"text":text}))
                    .await?;
            } else if let Action::Key {
                key,
                code,
                modifiers,
            } = action
            {
                let mut event = json!({
                    "type":"keyDown", "key":key, "windowsVirtualKeyCode":code, "modifiers":modifiers
                });
                if key == "Enter" {
                    event["text"] = json!("\r")
                }
                session
                    .send("Input.dispatchKeyEvent", event.clone())
                    .await?;
                event["type"] = json!("keyUp");
                event.as_object_mut().unwrap().remove("text");
                session.send("Input.dispatchKeyEvent", event).await?;
            }
        }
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
            let edit = request.run_in(session, &target, viewport).await?;
            if let Some(id) = element {
                session.node_of(&target, &id).await?;
            }
            let mut commands = edit.commands;
            if !layers {
                for command in &mut commands {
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
            let preview = if ask {
                let data = commands
                    .iter()
                    .find_map(|c| match c {
                        ink_model::Command::PutAsset { asset, .. } => Some(&asset.data),
                        _ => None,
                    })
                    .ok_or_else(|| failed("Missing image"))?;
                Some(decode(data)?)
            } else {
                None
            };
            let root = edit.report["root_id"]
                .as_str()
                .ok_or_else(|| failed("Missing imported frame"))?
                .to_owned();
            let count = |key: &str| edit.report[key].as_array().map_or(0, Vec::len);
            s.publish(
                epoch,
                Event::Imported(Edit {
                    ticket,
                    layers,
                    commands,
                    root,
                    base,
                    page,
                    preview,
                    pictures: count("pictures"),
                    omitted: count("left_out"),
                }),
            );
        }
        _ => {}
    }
    Ok(())
}
