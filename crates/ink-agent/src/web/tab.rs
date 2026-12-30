//! A tab of the editor's browser, in its panel or on the canvas. Tabs share one browser, which ends
//! with the last of them.

use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Cursor;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Weak};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageFormat, RgbaImage, imageops};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

use super::access::{Access, canvas_url};
use super::browser::{Host, SHARP, failed};
use super::canvas::{
    Action, Event, Image, PageRead, Pointer, Shared, Viewer, decode, handle, read,
};
use super::input::{Input, is_input};
use super::session::{Area, Page, Session};
use crate::wire::Fault;

const SCRIPT: &str = include_str!("capture.js");
/// The longest a capture waits for each thing before it goes ahead.
const LOAD: Duration = Duration::from_secs(10);
/// How many screens a full page may have. Some pages grow for as long as someone scrolls.
const MOST_SCREENS: f64 = 128.;
/// The longest it scrolls down a page. A feed can go on forever.
const SCROLL: Duration = Duration::from_secs(30);
/// How much of a screen each step down the page takes.
const OF_SCREEN: f64 = 0.7;
/// How many parts that hide again are pictured one by one.
const MOST_PATCHES: usize = 12;
/// How much of a page one picture holds. It takes four bytes for each pixel in memory.
const MOST_PIXELS: f64 = 32_000_000.;
/// A full page comes from the browser in parts this high, which its graphics memory has room for.
const BAND: f64 = 4000.;
/// How many pictures are read at once. A large one takes longer than the next needs to arrive.
const READERS: usize = 2;
/// A page that loads for less than this doesn't show it.
const BRIEF: Duration = Duration::from_millis(100);
/// How long to wait between two looks at the pointer's shape, and before the last one.
const POINTING: Duration = Duration::from_millis(80);
const REST: Duration = Duration::from_millis(300);
/// How often a page that was opened again is asked to scroll back while it still grows.
const RETURNS: usize = 10;

/// The browser that a window's tabs share.
#[derive(Clone, Default)]
pub struct Engine(Arc<Mutex<Weak<Host>>>);

impl Engine {
    async fn host(&self, access: &Arc<Access>) -> Result<Arc<Host>, Fault> {
        let mut shared = self.0.lock().await;
        if let Some(host) = shared.upgrade().filter(|host| host.is_running()) {
            return Ok(host);
        }
        let host = Host::launch(access.clone(), true).await?;
        *shared = Arc::downgrade(&host);
        Ok(host)
    }
}

/// What to start a tab with.
pub struct Setup {
    pub engine: Engine,
    /// The browser to run.
    pub program: PathBuf,
    pub url: String,
    /// The page's size in its own pixels, and how many pixels of the screen each of them gets.
    pub size: [u32; 2],
    pub scale: f32,
    pub dark: bool,
}

/// What a picture shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    Visible,
    Full,
    Element(String),
}

pub struct Picture {
    pub ticket: u64,
    /// A PNG file.
    pub file: Vec<u8>,
    /// How wide it is on the page, in the page's own pixels.
    pub width: f32,
    /// The page was still moving or loading.
    pub unsettled: bool,
}

/// The address to open for what someone typed, or a search for it.
pub fn destination(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    if let Some(rest) = typed.strip_prefix("http://")
        && let Ok((url, _)) = canvas_url(&format!("https://{rest}"))
        && canvas_url(typed).is_err()
    {
        return Ok(url);
    }
    let words = typed.contains(char::is_whitespace);
    let named = typed.contains("://") || typed.contains(['.', ':', '/', '[']);
    let local = typed == "localhost";
    if typed.is_empty() {
        return Err("Enter a website address".into());
    }
    if !words && (named || local) {
        return canvas_url(typed)
            .map(|(url, _)| url)
            .map_err(|error| error.to_string());
    }
    let mut url = String::from("https://duckduckgo.com/?q=");
    for byte in typed.bytes() {
        match byte {
            b' ' => url.push('+'),
            _ if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) => url.push(byte as char),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    Ok(url)
}

type Opening<'a> = Pin<Box<dyn Future<Output = Result<Value, Fault>> + 'a>>;

struct Tab<'a> {
    s: &'a Arc<Shared>,
    session: &'a Session,
    access: &'a Arc<Access>,
    size: Cell<[u32; 2]>,
    scale: Cell<f32>,
    visible: Cell<bool>,
    /// An address is being opened, so the page is still the one before it.
    opening: Cell<bool>,
    /// What the panel shows. It turns this on by itself when it opens an address.
    loading: Cell<bool>,
    /// The element to look for next. Only the latest matters.
    wanted: watch::Sender<Option<(u64, Action)>>,
    /// Where the pointer was last without the button held down.
    pointer: watch::Sender<Option<[f32; 2]>>,
    held: Cell<bool>,
    /// Its scripts are paused, so it answers nothing that asks the page itself.
    frozen: Cell<bool>,
    /// The document that the visit being opened takes the place of. Once the next one has loaded,
    /// the browser forgets the way back.
    forget: Cell<Option<u64>>,
}

type Frames = watch::Receiver<Option<(u64, String)>>;

fn too_tall() -> Fault {
    failed("This page is too tall for one picture. Capture the visible part or pick an element.")
}

fn closed() -> Fault {
    failed("The browser closed. Reload to start it again.")
}

fn scheme(dark: bool) -> Value {
    let value = if dark { "dark" } else { "light" };
    json!({ "features": [{ "name": "prefers-color-scheme", "value": value }] })
}

pub(super) async fn run(
    s: &Arc<Shared>,
    setup: Setup,
    reads: mpsc::Receiver<PageRead>,
) -> Result<(), Fault> {
    let access = &Arc::new(Access::browsing(setup.program));
    let host = setup.engine.host(access).await?;
    let session = &Session::join(host, access.clone()).await?;
    let (frames, received) = watch::channel(None);
    let (loading, loads) = watch::channel(false);
    session
        .browser
        .watch(Viewer::new(s.clone(), access.clone(), frames, loading));
    session
        .send(
            "Page.setInterceptFileChooserDialog",
            json!({ "enabled": true }),
        )
        .await?;
    // Requests a page's worker makes don't go through the checks.
    session.send("Network.enable", json!({})).await?;
    session
        .send("Network.setBypassServiceWorker", json!({ "bypass": true }))
        .await?;
    session
        .send("Emulation.setEmulatedMedia", scheme(setup.dark))
        .await?;
    // Several pages are on screen at once, and each takes typing as if it were the one in front.
    session
        .send(
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": true }),
        )
        .await?;
    let tab = Tab {
        s,
        session,
        access,
        size: Cell::new(setup.size),
        scale: Cell::new(setup.scale),
        visible: Cell::new(true),
        opening: Cell::new(true),
        loading: Cell::new(true),
        wanted: watch::Sender::new(None),
        pointer: watch::Sender::new(None),
        held: Cell::new(false),
        frozen: Cell::new(false),
        forget: Cell::new(None),
    };
    tab.resize(setup.size).await?;
    tab.stream().await?;
    let input = Input::default();
    // None of these waits for another, so a slow page can't hold up its own picture.
    tokio::select! {
        result = tab.serve(&input, setup.url) => result,
        _ = tab.reads(reads) => Ok(()),
        result = tab.show(received) => result,
        result = tab.keep_up() => result,
        _ = tab.pick() => Ok(()),
        _ = tab.load(loads) => Ok(()),
        _ = tab.point(&input) => Ok(()),
        _ = input.run(s, session) => Ok(()),
    }
}

/// An element can be gone by the time it is asked for.
fn lost(error: Fault) -> Event {
    Event::Error(match error.message.contains("no longer on the page") {
        true => "That element was replaced. Pick it again.".into(),
        false => error.message,
    })
}

async fn url_of(session: &Session) -> Option<String> {
    let history = session
        .send("Page.getNavigationHistory", json!({}))
        .await
        .ok()?;
    let index = history["currentIndex"].as_u64()? as usize;
    Some(history["entries"][index]["url"].as_str()?.to_owned())
}

/// Says what went wrong in words that help.
fn explain(error: &str, url: &str) -> String {
    let site = url.split("://").nth(1).unwrap_or(url);
    let site = site.split(['/', '?', '#']).next().unwrap_or(site);
    let has = |code: &str| error.contains(code);
    if has("CONNECTION_REFUSED") {
        format!("Nothing is answering at {site}. Start your server, then try again.")
    } else if has("NAME_NOT_RESOLVED") {
        format!("{site} couldn’t be found. Check the address.")
    } else if has("INTERNET_DISCONNECTED") {
        "This computer is offline.".into()
    } else if has("CERT_") || has("SSL_") {
        format!("A secure connection to {site} couldn’t be made.")
    } else if has("BLOCKED_BY_CLIENT") {
        format!("Ink doesn’t open {site} from another page. Enter the address yourself.")
    } else if has("TIMED_OUT") || has("did not answer") {
        format!("{site} took too long to answer.")
    } else {
        format!("{site} couldn’t be opened.")
    }
}

impl<'a> Tab<'a> {
    async fn reads(&self, mut reads: mpsc::Receiver<PageRead>) {
        while let Some(request) = reads.recv().await {
            let _guard = self.s.script.lock().await;
            if request.reply.is_closed() || request.epoch != self.s.epoch() {
                continue;
            }
            let result = if request.tool == "web_open" {
                match self.session.enter().await {
                    Ok(page) => self.session.run(&page, "ink.page()").await,
                    Err(error) => Err(error),
                }
            } else {
                super::read(self.session, &request.tool, request.arguments).await
            };
            if request.epoch == self.s.epoch() {
                let _ = request.reply.send(result);
            }
        }
    }

    /// Does what the panel asks for, one thing after the other.
    async fn serve(&self, input: &Input, mut url: String) -> Result<(), Fault> {
        let (s, session) = (self.s, self.session);
        let mut opening: Option<Opening> = Some(self.open(&url));
        loop {
            self.opening.set(opening.is_some());
            let (epoch, action) = tokio::select! {
                command = s.next() => command,
                result = async { opening.as_mut().expect("checked").await }, if opening.is_some() => {
                    opening = None;
                    let aborted = result.as_ref().is_ok_and(|value| {
                        let error = value["errorText"].as_str();
                        error.is_some_and(|error| error.contains("ERR_ABORTED"))
                    });
                    let error = match &result {
                        // Stopping, or going elsewhere, also ends here.
                        Ok(value) => value["errorText"].as_str().filter(|e| !e.contains("ERR_ABORTED")),
                        Err(error) => Some(error.message.as_str()),
                    };
                    if let Some(error) = error {
                        self.forget.set(None);
                        s.publish(s.epoch(), Event::Unavailable(explain(error, &url)));
                    } else {
                        let same = result.is_ok_and(|value| value["loaderId"].is_null());
                        // No visit took the place of another.
                        if aborted || same {
                            self.forget.set(None);
                        }
                        if same {
                            // It is a place on the page that is already open.
                            self.loading.set(false);
                            s.publish(s.epoch(), Event::Loading(false));
                        }
                    }
                    continue;
                }
            };
            let stays = matches!(
                action,
                Action::Rest { .. } | Action::Visible(false) | Action::Fit(..) | Action::Dark(_)
            );
            if !stays {
                self.thaw().await?;
            }
            let replaces = matches!(action, Action::Return(_));
            match action {
                _ if is_input(&action) => {
                    self.follow(&action);
                    input.push(epoch, action);
                }
                Action::Rest { freeze } => {
                    let event = self.rest(freeze).await?;
                    s.publish(s.epoch(), event);
                }
                Action::Wake { place } => {
                    let returned = match place {
                        Some(place) => Some(self.go_back(&place).await),
                        None => None,
                    };
                    s.publish(s.epoch(), Event::Woke { returned });
                }
                Action::Navigate(next) | Action::Return(next) => {
                    self.forget.set(replaces.then(|| s.document()));
                    url = next;
                    self.loading.set(true);
                    opening = Some(self.open(&url));
                }
                Action::Stop => {
                    opening = None;
                    // The visit that was to take another's place never got there.
                    if self.forget.get() == Some(s.document()) {
                        self.forget.set(None);
                    }
                    session.send("Page.stopLoading", json!({})).await?;
                }
                Action::Reload => {
                    self.loading.set(true);
                    self.access
                        .type_address(&url_of(session).await.unwrap_or_default());
                    session.send("Page.reload", json!({})).await?;
                }
                Action::Back | Action::Forward => {
                    let by = if matches!(action, Action::Back) {
                        -1
                    } else {
                        1
                    };
                    if let Err(error) = session.travel(by).await {
                        s.publish(epoch, Event::Error(error.message));
                    }
                }
                Action::Dark(dark) => {
                    session
                        .send("Emulation.setEmulatedMedia", scheme(dark))
                        .await?;
                }
                Action::Visible(on) => {
                    if self.visible.replace(on) != on {
                        self.stream().await?;
                    }
                }
                Action::Fit(size, scale) => {
                    let resized = self.size.replace(size) != size;
                    if resized {
                        self.resize(size).await?;
                    }
                    if self.scale.replace(scale) != scale || resized {
                        self.stream().await?;
                    }
                }
                Action::Capture { ticket, shot, size } => {
                    s.cancelled.store(false, Relaxed);
                    let turn = s.script.lock().await;
                    let result = self.capture(ticket, shot, size).await;
                    drop(turn);
                    match result {
                        Ok(picture) => s.publish(s.epoch(), Event::Captured(picture)),
                        Err(error) => {
                            let error = match s.cancelled.load(Relaxed) {
                                true => String::new(),
                                false => error.message,
                            };
                            s.publish(s.epoch(), Event::NotCaptured(ticket, error));
                        }
                    }
                }
                Action::Pick { .. } => drop(self.wanted.send_replace(Some((epoch, action)))),
                _ if epoch != s.epoch() => {}
                _ => {
                    if let Err(error) = handle(session, s, epoch, action).await {
                        s.publish(epoch, lost(error));
                    }
                }
            }
        }
    }

    /// Shows the newest picture. Those that come while there are enough to read are skipped.
    async fn show(&self, mut frames: Frames) -> Result<(), Fault> {
        let mut reading: VecDeque<(u64, JoinHandle<Result<Image, Fault>>)> = VecDeque::new();
        loop {
            tokio::select! {
                changed = frames.changed(), if reading.len() < READERS => {
                    changed.map_err(|_| closed())?;
                    let frame = frames.borrow_and_update().clone();
                    if let Some((document, data)) = frame.filter(|_| self.visible.get()) {
                        reading.push_back((document, read(data)));
                    }
                }
                image = async { (&mut reading.front_mut().expect("checked").1).await }, if !reading.is_empty() => {
                    let (document, _) = reading.pop_front().expect("checked");
                    let image = image.map_err(|_| failed("Page image failed"))??;
                    // Not one from before the panel changed its shape.
                    let size = self.size.get();
                    let [width, height] = size.map(|side| side as f32);
                    let shape = image.height as f32 / image.width as f32;
                    if document == self.s.document() && (shape / (height / width) - 1.).abs() < 0.02 {
                        self.s.publish(self.s.epoch(), Event::Frame(image, size));
                    }
                }
            }
        }
    }

    /// Tells the panel when the page loads. A page that only changes its address also starts and
    /// stops, in no time, and some do that with every turn of the wheel.
    async fn load(&self, mut loads: watch::Receiver<bool>) {
        let mut loaded = 0;
        while loads.changed().await.is_ok() {
            let mut on = *loads.borrow_and_update();
            if on && !self.loading.get() {
                on = timeout(BRIEF, loads.wait_for(|on| !on)).await.is_err();
            }
            let document = self.s.document();
            if self.loading.replace(on) != on || (!on && loaded != document) {
                self.s.publish(self.s.epoch(), Event::Loading(on));
            }
            if !on {
                loaded = document;
                self.prune().await;
            }
        }
    }

    /// Forgets the way back from a visit that took another's place, once it is there.
    async fn prune(&self) {
        let arrived = |before| before != self.s.document();
        if self.forget.get().is_some_and(arrived) {
            self.forget.set(None);
            let _ = self
                .session
                .send("Page.resetNavigationHistory", json!({}))
                .await;
        }
    }

    async fn pick(&self) {
        let mut wanted = self.wanted.subscribe();
        while wanted.changed().await.is_ok() {
            let Some((epoch, action)) = self.wanted.send_replace(None) else {
                continue;
            };
            if epoch == self.s.epoch()
                && let Err(error) = handle(self.session, self.s, epoch, action).await
            {
                self.s.publish(epoch, lost(error));
            }
        }
    }

    fn follow(&self, action: &Action) {
        let at = match action {
            // The shape stays as it is while something is dragged.
            Action::Pointer { phase, at, .. } => {
                self.held
                    .set(*phase == Pointer::Down || self.held.get() && *phase != Pointer::Up);
                at
            }
            Action::Wheel { at, .. } => at,
            Action::Release => return self.held.set(false),
            _ => return,
        };
        if !self.held.get() {
            self.pointer.send_replace(Some(*at));
        }
    }

    /// Finds the pointer's shape a few times a second, apart from the input itself.
    async fn point(&self, input: &Input) {
        let mut pointer = self.pointer.subscribe();
        let mut shape = String::new();
        let mut rests = true;
        loop {
            // Asks once more when it rests, because the page can still move under it.
            let moved = pointer.changed();
            rests = match rests {
                true => moved.await.is_err(),
                false => timeout(REST, moved).await.is_err(),
            };
            let Some([x, y]) = *pointer.borrow_and_update() else {
                continue;
            };
            let script = format!("ink.cursor({x},{y})");
            if let Ok(Value::String(now)) = input.ask(self.s, self.session, &script).await
                && now != shape
            {
                shape.clone_from(&now);
                self.s.publish(self.s.epoch(), Event::Cursor(now));
            }
            sleep(POINTING).await;
        }
    }

    /// Keeps the title, the arrows and the icon as they are on the page.
    async fn keep_up(&self) -> Result<(), Fault> {
        let mut described = String::new();
        let mut icon_of = 0;
        let mut tick = tokio::time::interval(Duration::from_millis(700));
        loop {
            tick.tick().await;
            if !self.session.is_running() {
                return Err(closed());
            }
            let blocked = self.session.browser.take_blocked();
            if !blocked.is_empty() {
                self.s.publish(self.s.epoch(), Event::Blocked(blocked));
            }
            // Before anyone can go on from a page whose loading takes long.
            self.prune().await;
            if !self.visible.get() || self.frozen.get() {
                continue;
            }
            let _ = self.describe(&mut described).await;
            // Not for each new address, which some pages set while they scroll.
            let document = self.s.document();
            if !self.session.browser.is_loading() && icon_of != document && !self.opening.get() {
                icon_of = document;
                if let Ok(icon) = self.icon().await {
                    self.s.publish(self.s.epoch(), Event::Icon(icon));
                }
            }
        }
    }

    /// Sends pictures of the page as it changes, no larger than they are shown.
    async fn stream(&self) -> Result<(), Fault> {
        self.session.send("Page.stopScreencast", json!({})).await?;
        if self.visible.get() {
            let scale = self.scale.get();
            let [width, height] = self
                .size
                .get()
                .map(|side| (side as f32 * scale).ceil() as u32);
            // PNG takes too long for the many pixels of a sharp screen.
            let params = json!({ "format": "jpeg", "quality": 92, "everyNthFrame": 1,
                "maxWidth": width, "maxHeight": height });
            self.session.send("Page.startScreencast", params).await?;
        }
        Ok(())
    }

    /// Says where the page is. A page that can't answer is still paused when asked to.
    async fn rest(&self, freeze: bool) -> Result<Event, Fault> {
        let mut place = Value::Null;
        if !self.frozen.get() {
            let _turn = self.s.script.lock().await;
            if let Ok(page) = self.session.enter().await {
                place = self
                    .session
                    .run(&page, "ink.where()")
                    .await
                    .unwrap_or_default();
            }
        }
        if freeze && !self.frozen.replace(true) {
            self.session.send("Page.stopScreencast", json!({})).await?;
            let state = json!({ "state": "frozen" });
            self.session
                .send("Page.setWebLifecycleState", state)
                .await?;
        }
        Ok(Event::Rested {
            unsaved: place["unsaved"].as_u64().unwrap_or_default() as u32,
            place: if place.is_null() {
                String::new()
            } else {
                place.to_string()
            },
            frozen: self.frozen.get(),
        })
    }

    async fn thaw(&self) -> Result<(), Fault> {
        if self.frozen.replace(false) {
            let state = json!({ "state": "active" });
            self.session
                .send("Page.setWebLifecycleState", state)
                .await?;
            self.stream().await?;
        }
        Ok(())
    }

    /// Scrolls to where the page was, and tries again while a page that just loaded grows.
    async fn go_back(&self, place: &str) -> bool {
        let Ok(place) = serde_json::from_str::<Value>(place) else {
            return false;
        };
        for _ in 0..RETURNS {
            let turn = self.s.script.lock().await;
            let reached = match self.session.enter().await {
                Ok(page) => self.session.run(&page, &format!("ink.back({place})")).await,
                Err(error) => Err(error),
            };
            drop(turn);
            if reached.is_ok_and(|reached| reached == true) {
                return true;
            }
            sleep(Duration::from_millis(150)).await;
        }
        false
    }

    fn open(&self, url: &str) -> Opening<'a> {
        self.access.type_address(url);
        let (session, url) = (self.session, url.to_owned());
        Box::pin(async move { session.send("Page.navigate", json!({ "url": url })).await })
    }

    async fn resize(&self, [width, height]: [u32; 2]) -> Result<(), Fault> {
        let metrics = json!({
            "width": width, "height": height,
            "deviceScaleFactor": SHARP, "mobile": false
        });
        self.session
            .send("Emulation.setDeviceMetricsOverride", metrics)
            .await
            .map(drop)
    }

    /// Tells the panel the title, and whether there is somewhere to go back to.
    async fn describe(&self, described: &mut String) -> Result<(), Fault> {
        let history = self
            .session
            .send("Page.getNavigationHistory", json!({}))
            .await?;
        let Some(entries) = history["entries"].as_array() else {
            return Ok(());
        };
        let at = history["currentIndex"].as_u64().unwrap_or_default() as usize;
        let blank = |entry: &Value| entry["url"] == "about:blank";
        let Some(entry) = entries.get(at).filter(|entry| !blank(entry)) else {
            return Ok(());
        };
        let title = entry["title"].as_str().unwrap_or_default();
        // What is behind a visit that takes another's place is about to be forgotten.
        let back = at > 0 && !blank(&entries[at - 1]) && self.forget.get().is_none();
        let forward = at + 1 < entries.len();
        let now = format!("{}\n{title}\n{back}{forward}", self.s.document());
        if now != *described {
            *described = now;
            self.s.publish(
                self.s.epoch(),
                Event::About {
                    title: title.chars().take(200).collect(),
                    back,
                    forward,
                },
            );
        }
        Ok(())
    }

    async fn enter(&self) -> Result<Page, Fault> {
        let page = self.session.enter().await?;
        self.session.run(&page, &format!("{SCRIPT}\ntrue")).await?;
        Ok(page)
    }

    async fn icon(&self) -> Result<Image, Fault> {
        let turn = self.s.script.lock().await;
        let page = self.enter().await?;
        let url = self.session.run(&page, "inkCapture.icon()").await?;
        // The file can take a while.
        drop(turn);
        let url = url.as_str().unwrap_or_default();
        let none = || failed("no icon");
        let data = if url.starts_with("data:image/") {
            url.to_owned()
        } else {
            if !self.access.allows(url) {
                return Err(none());
            }
            let resource = self
                .session
                .send(
                    "Network.loadNetworkResource",
                    json!({ "frameId": page.frame, "url": url,
                        "options": { "disableCache": false, "includeCredentials": false } }),
                )
                .await?;
            let resource = &resource["resource"];
            let status = resource["httpStatusCode"].as_f64().unwrap_or_default();
            let stream = resource["stream"].as_str().ok_or_else(none)?;
            let file = self.read(stream).await;
            let _ = self
                .session
                .send("IO.close", json!({ "handle": stream }))
                .await;
            let file = file.filter(|_| status == 200.).ok_or_else(none)?;
            // The browser recognizes the other kinds by themselves.
            let start = String::from_utf8_lossy(&file[..file.len().min(1000)]).into_owned();
            let kind = match start.contains("<svg") {
                true => "image/svg+xml",
                false => "image/png",
            };
            format!("data:{kind};base64,{}", STANDARD.encode(file))
        };
        let drawn = self
            .session
            .run(&page, &format!("inkCapture.draw({})", json!(data)))
            .await?;
        decode(&bytes(&drawn)?)
    }

    /// A whole file from the browser, unless it is far too large for an icon.
    async fn read(&self, stream: &str) -> Option<Vec<u8>> {
        let mut file = Vec::new();
        while file.len() < 3_000_000 {
            let part = self
                .session
                .send("IO.read", json!({ "handle": stream }))
                .await
                .ok()?;
            let data = part["data"].as_str()?;
            if part["base64Encoded"] == true {
                file.extend(STANDARD.decode(data).ok()?);
            } else {
                file.extend(data.as_bytes());
            }
            if part["eof"] == true {
                return (!file.is_empty()).then_some(file);
            }
        }
        None
    }

    fn check(&self) -> Result<(), Fault> {
        match self.s.cancelled.load(Relaxed) {
            true => Err(failed("cancelled")),
            false => Ok(()),
        }
    }

    fn progress(&self, part: f32) {
        self.s.publish(self.s.epoch(), Event::Progress(part));
    }

    async fn call(&self, page: &Page, script: &str) -> Result<Value, Fault> {
        self.check()?;
        self.session
            .run(page, &format!("inkCapture.{script}"))
            .await
    }

    /// `size` is the page's size for the picture, or `None` for the one it has on screen.
    async fn capture(
        &self,
        ticket: u64,
        shot: Shot,
        size: Option<[u32; 2]>,
    ) -> Result<Picture, Fault> {
        self.progress(0.02);
        let deadline = Instant::now() + LOAD;
        while self.session.browser.is_loading() && Instant::now() < deadline {
            self.check()?;
            sleep(Duration::from_millis(80)).await;
        }
        let mut unsettled = self.session.browser.is_loading();
        let page = self.enter().await?;
        self.call(&page, "mark()").await?;
        let size = size.filter(|size| *size != self.size.get());
        let result = self.take(&page, &shot, size, &mut unsettled).await;
        // The page goes on as it was, also after a cancelled capture. It may be another one now,
        // but the panel still needs its size back.
        let _ = self.session.run(&page, "inkCapture.release()").await;
        if size.is_some() {
            let _ = self.resize(self.size.get()).await;
            let [width, _] = self.size.get();
            let laid_out = format!("inkCapture.laidOut({width})");
            let _ = self.session.run(&page, &laid_out).await;
        }
        let _ = self.session.run(&page, "inkCapture.back()").await;
        self.stream().await?;
        let (image, scale) = result?;
        let width = (f64::from(image.width()) / scale) as f32;
        self.progress(0.97);
        let file = tokio::task::spawn_blocking(move || {
            let mut file = Vec::new();
            image
                .write_to(&mut Cursor::new(&mut file), ImageFormat::Png)
                .map(|_| file)
        })
        .await
        .map_err(|_| failed("the picture could not be saved"))?
        .map_err(|error| failed(error.to_string()))?;
        self.check()?;
        Ok(Picture {
            ticket,
            file,
            width,
            unsettled,
        })
    }

    async fn take(
        &self,
        page: &Page,
        shot: &Shot,
        size: Option<[u32; 2]>,
        unsettled: &mut bool,
    ) -> Result<(RgbaImage, f64), Fault> {
        // The panel keeps the last picture it got while the page changes its size and moves.
        self.session.send("Page.stopScreencast", json!({})).await?;
        if let Some([width, height]) = size {
            self.resize([width, height]).await?;
            self.call(page, &format!("laidOut({width})")).await?;
        }
        if *shot == Shot::Full {
            let size = size.unwrap_or(self.size.get());
            return self.full(page, size, unsettled).await;
        }
        if size.is_some() {
            self.call(page, "bring()").await?;
        }
        self.part(page, shot, unsettled).await
    }

    async fn part(
        &self,
        page: &Page,
        shot: &Shot,
        unsettled: &mut bool,
    ) -> Result<(RgbaImage, f64), Fault> {
        *unsettled |= self.call(page, "ready(4000)").await? != true;
        *unsettled |= self.call(page, "finish(3000)").await? != true;
        self.call(page, "hold()").await?;
        *unsettled |= !self.is_still().await?;
        let view = self.session.run(page, "ink.page().viewport").await?;
        let side = |key: &str| view[key].as_f64().unwrap_or_default();
        let view = Area {
            x: side("scroll_x"),
            y: side("scroll_y"),
            width: side("width"),
            height: side("height"),
        };
        let area = match shot {
            Shot::Element(id) => self
                .session
                .area_of(page, id)
                .await?
                .meet(self.session.extent().await?)
                .ok_or_else(|| failed("That element has nothing to capture"))?,
            _ => view,
        };
        let scale = area.scale(wanted(view.width));
        Ok((self.shoot(area, scale, false).await?, scale))
    }

    async fn full(
        &self,
        page: &Page,
        size: [u32; 2],
        unsettled: &mut bool,
    ) -> Result<(RgbaImage, f64), Fault> {
        let [width, height] = size.map(f64::from);
        // A page can go on for longer than one picture can hold.
        let end = MOST_SCREENS * height;
        *unsettled |= self.call(page, "ready(4000)").await? != true;
        // Sections appear, and images load, when they come on screen.
        let mut top = 0.;
        let deadline = Instant::now() + SCROLL;
        for _ in 0..(MOST_SCREENS / OF_SCREEN) as usize {
            let at = self.call(page, &format!("step({top})")).await?;
            sleep(Duration::from_millis(180)).await;
            *unsettled |= self.call(page, "ready(1500)").await? != true;
            let number = |key: &str| at[key].as_f64().unwrap_or_default();
            let (view, height) = (number("view"), number("height").max(1.));
            if height > end {
                return Err(too_tall());
            }
            self.progress(0.05 + 0.6 * ((number("top") + view) / height).min(1.) as f32);
            if at["end"] == true {
                break;
            }
            if Instant::now() >= deadline {
                *unsettled = true;
                break;
            }
            top = number("top") + view * OF_SCREEN;
        }
        *unsettled |= self.call(page, "finish(3000)").await? != true;
        self.call(page, "step(0)").await?;
        sleep(Duration::from_millis(250)).await;
        *unsettled |= self.call(page, "finish(2000)").await? != true;
        self.call(page, "hold()").await?;
        *unsettled |= !self.is_still().await?;
        self.progress(0.72);
        let mut whole = self.session.extent().await?;
        whole.width = whole.width.min(width);
        if whole.height > end {
            return Err(too_tall());
        }
        let most = (MOST_PIXELS / (whole.width * whole.height)).sqrt();
        // In steps that give every part a whole number of pixels.
        let scale = ((wanted(width).min(most) * 20.).floor() / 20.).max(0.05);
        let [w, h] = [whole.width, whole.height].map(|side| (side * scale).round() as u32);
        let mut image = RgbaImage::new(w, h);
        let mut y = 0.;
        while y < whole.height {
            self.check()?;
            let height = BAND.min(whole.height - y);
            let part = self.shoot(Area { y, height, ..whole }, scale, true).await?;
            imageops::replace(&mut image, &part, 0, (y * scale).round() as i64);
            y += BAND;
        }
        self.progress(0.78);

        // Some sections hide again as soon as they leave the screen.
        let missing = self.call(page, "hidden()").await?.as_u64().unwrap_or(0) as usize;
        let count = missing.min(MOST_PATCHES);
        for index in 0..count {
            let shown = self.call(page, &format!("reveal({index})")).await?;
            if let Some(to) = shown["to"].as_f64()
                && let Ok(area) = serde_json::from_value::<Area>(shown)
                && let moved = to - area.y
                && let Some(area) = area.meet(whole)
            {
                let patch = self.shoot(area, scale, false).await?;
                let at = [area.x, area.y + moved].map(|v| (v * scale).round() as i64);
                imageops::replace(&mut image, &patch, at[0], at[1]);
            }
            self.progress(0.78 + 0.18 * (index + 1) as f32 / count as f32);
        }
        Ok((image, scale))
    }

    /// Waits until two small pictures in a row are the same.
    async fn is_still(&self) -> Result<bool, Fault> {
        let mut before = Value::Null;
        for _ in 0..10 {
            self.check()?;
            let params = json!({ "format": "jpeg", "quality": 40, "optimizeForSpeed": true });
            let now = self.session.send("Page.captureScreenshot", params).await?;
            if now == before {
                return Ok(true);
            }
            before = now;
            sleep(Duration::from_millis(120)).await;
        }
        Ok(false)
    }

    async fn shoot(&self, area: Area, scale: f64, beyond: bool) -> Result<RgbaImage, Fault> {
        self.check()?;
        let clip = json!({ "x": area.x, "y": area.y, "width": area.width, "height": area.height,
            "scale": scale / f64::from(SHARP) });
        let image = self
            .session
            .send(
                "Page.captureScreenshot",
                json!({ "format": "png", "captureBeyondViewport": beyond, "clip": clip,
                    "optimizeForSpeed": true }),
            )
            .await?;
        let data = bytes(&image["data"])?;
        let image = tokio::task::spawn_blocking(move || decode(&data))
            .await
            .map_err(|_| failed("the picture is damaged"))??;
        RgbaImage::from_raw(image.width, image.height, image.rgba)
            .ok_or_else(|| failed("the picture is damaged"))
    }
}

/// Phone and tablet widths are captured at twice their size, so small text stays readable.
fn wanted(width: f64) -> f64 {
    if width <= 1000. { 2. } else { 1.5 }
}

fn bytes(data: &Value) -> Result<Vec<u8>, Fault> {
    data.as_str()
        .and_then(|data| STANDARD.decode(data).ok())
        .ok_or_else(|| failed("the browser returned no picture"))
}
