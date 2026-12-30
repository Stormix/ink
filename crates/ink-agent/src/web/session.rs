//! One open page: loading, reading, pressing and capturing it.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use super::access::{self, Access};
use super::browser::{Browser, Host, failed};
use crate::wire::Fault;

const LOAD: Duration = Duration::from_secs(20);
const SCRIPT: &str = include_str!("page.js");
/// Pixels a capture may produce.
const MAX_PIXELS: f64 = 16_000_000.;
const MAX_SIDE: f64 = 16_000.;

pub struct Session {
    pub(super) browser: Browser,
    access: Arc<Access>,
}

/// The page an operation started on.
#[derive(Clone)]
pub struct Page {
    pub frame: String,
    pub(super) context: i64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub fn center(self) -> (f64, f64) {
        (self.x + self.width / 2., self.y + self.height / 2.)
    }

    pub fn meet(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        (width > 0. && height > 0.).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    /// The largest of the wanted scale and what fits the capture limits.
    pub fn scale(self, wanted: f64) -> f64 {
        wanted
            .min((MAX_PIXELS / (self.width * self.height)).sqrt())
            .min(MAX_SIDE / self.width.max(self.height))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    url: String,
    #[serde(default = "default_width")]
    width: u32,
    #[serde(default = "default_height")]
    height: u32,
    #[serde(default)]
    dark: bool,
}

fn default_width() -> u32 {
    1280
}

fn default_height() -> u32 {
    800
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Act {
    Click {
        element: String,
    },
    Type {
        element: String,
        text: String,
        #[serde(default)]
        submit: bool,
    },
    Press {
        key: Key,
    },
    ScrollTo {
        element: Option<String>,
        y: Option<f64>,
    },
    Back,
    Forward,
    Reload,
    Wait {
        seconds: f64,
    },
}

#[derive(Clone, Copy, Deserialize)]
pub enum Key {
    Enter,
    Escape,
    Tab,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    PageUp,
    PageDown,
    Delete,
}

impl Key {
    fn code(self) -> (&'static str, u32) {
        match self {
            Self::Enter => ("Enter", 13),
            Self::Escape => ("Escape", 27),
            Self::Tab => ("Tab", 9),
            Self::ArrowUp => ("ArrowUp", 38),
            Self::ArrowDown => ("ArrowDown", 40),
            Self::ArrowLeft => ("ArrowLeft", 37),
            Self::ArrowRight => ("ArrowRight", 39),
            Self::PageUp => ("PageUp", 33),
            Self::PageDown => ("PageDown", 34),
            Self::Delete => ("Delete", 46),
        }
    }
}

impl Session {
    pub async fn start(access: Arc<Access>) -> Result<Self, Fault> {
        Ok(Self {
            browser: Browser::launch(access.clone()).await?,
            access,
        })
    }

    /// A tab in a browser that is running already.
    pub(super) async fn join(host: Arc<Host>, access: Arc<Access>) -> Result<Self, Fault> {
        Ok(Self {
            browser: Browser::open(host, access.clone()).await?,
            access,
        })
    }

    pub fn is_running(&self) -> bool {
        self.browser.is_running()
    }

    /// Ends the browser. The thread finishes once its profile is deleted.
    pub fn close(self) -> Option<JoinHandle<()>> {
        self.browser.close()
    }

    pub async fn open(&self, open: Open) -> Result<Value, Fault> {
        if !(200..=4096).contains(&open.width) || !(200..=4096).contains(&open.height) {
            return Err(Fault::invalid(
                "width and height must be between 200 and 4096",
            ));
        }
        let url = access::address(&open.url);
        let scheme = url.split(':').next().unwrap_or_default();
        // Browser pages such as edge://settings do not go through the request check.
        if !["http", "https", "file"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known))
        {
            return Err(Fault::invalid(
                "url must be an http, https or file address, or the full path of a local file",
            ));
        }
        self.browser.take_blocked();
        self.send(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": open.width, "height": open.height, "deviceScaleFactor": 1, "mobile": false }),
        )
        .await?;
        let scheme = if open.dark { "dark" } else { "light" };
        self.send(
            "Emulation.setEmulatedMedia",
            json!({ "features": [
                { "name": "prefers-color-scheme", "value": scheme },
                { "name": "prefers-reduced-motion", "value": "reduce" },
            ] }),
        )
        .await?;
        let result = self.send("Page.navigate", json!({ "url": url })).await?;
        if let Some(error) = result["errorText"].as_str() {
            return Err(self.refusal(error));
        }
        self.report().await
    }

    pub async fn act(&self, act: Act) -> Result<Value, Fault> {
        let page = self.enter().await?;
        match act {
            Act::Click { element } => {
                let at = self
                    .run(&page, &format!("ink.aim({})", json!(element)))
                    .await?;
                for (kind, buttons) in
                    [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)]
                {
                    let button = if kind == "mouseMoved" { "none" } else { "left" };
                    self.send(
                        "Input.dispatchMouseEvent",
                        json!({ "type": kind, "x": at["x"], "y": at["y"], "button": button, "buttons": buttons, "clickCount": 1 }),
                    )
                    .await?;
                }
            }
            Act::Type {
                element,
                text,
                submit,
            } => {
                if text.len() > 10_000 {
                    return Err(Fault::invalid("text is limited to 10000 characters"));
                }
                self.run(&page, &format!("ink.edit({})", json!(element)))
                    .await?;
                self.press(Key::Delete).await?;
                self.send("Input.insertText", json!({ "text": text }))
                    .await?;
                if submit {
                    self.press(Key::Enter).await?;
                }
            }
            Act::Press { key } => self.press(key).await?,
            Act::ScrollTo { element, y } => {
                let script = match (element, y) {
                    (Some(element), None) => format!(
                        "ink.find({}).scrollIntoView({{ block: 'start', behavior: 'instant' }})",
                        json!(element)
                    ),
                    (None, Some(y)) if y.is_finite() => {
                        format!("scrollTo({{ top: {y}, behavior: 'instant' }})")
                    }
                    _ => return Err(Fault::invalid("scroll_to needs either element or y")),
                };
                self.run(&page, &format!("{{ {script}; true }}")).await?;
            }
            Act::Back => self.travel(-1).await?,
            Act::Forward => self.travel(1).await?,
            Act::Reload => {
                self.send("Page.reload", json!({})).await?;
            }
            Act::Wait { seconds } => {
                if !(0.0..=30.0).contains(&seconds) {
                    return Err(Fault::invalid("seconds must be between 0 and 30"));
                }
                sleep(Duration::from_secs_f64(seconds)).await;
            }
        }
        // Gives a press the time to start a navigation before looking for its end.
        sleep(Duration::from_millis(200)).await;
        self.report().await
    }

    pub(super) async fn travel(&self, steps: i64) -> Result<(), Fault> {
        let history = self.send("Page.getNavigationHistory", json!({})).await?;
        let index = history["currentIndex"].as_i64().unwrap_or_default() + steps;
        let entry = usize::try_from(index)
            .ok()
            .and_then(|index| history["entries"].get(index))
            // The tab starts on a blank page that is of no use to anyone.
            .filter(|entry| entry["url"] != "about:blank")
            .ok_or_else(|| Fault::invalid("there is no page in that direction"))?;
        self.access
            .type_address(entry["url"].as_str().unwrap_or_default());
        self.send(
            "Page.navigateToHistoryEntry",
            json!({ "entryId": entry["id"] }),
        )
        .await?;
        Ok(())
    }

    async fn press(&self, key: Key) -> Result<(), Fault> {
        let (name, code) = key.code();
        let mut event =
            json!({ "type": "keyDown", "key": name, "code": name, "windowsVirtualKeyCode": code });
        if matches!(key, Key::Enter) {
            event["text"] = json!("\r");
        }
        self.send("Input.dispatchKeyEvent", event).await?;
        self.send(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyUp", "key": name, "code": name, "windowsVirtualKeyCode": code }),
        )
        .await?;
        Ok(())
    }

    /// Waits for the page to finish loading and describes where it ended up.
    pub(super) async fn report(&self) -> Result<Value, Fault> {
        let deadline = Instant::now() + LOAD;
        let mut loaded = false;
        while !loaded && Instant::now() < deadline {
            if !self.browser.is_running() {
                return Err(failed(
                    "the browser closed; call web_open to start it again",
                ));
            }
            let state = self
                .send(
                    "Runtime.evaluate",
                    json!({ "expression": "document.readyState", "returnByValue": true }),
                )
                .await;
            // A page that is being replaced cannot answer for a moment.
            loaded = !self.browser.is_loading()
                && state.is_ok_and(|state| state["result"]["value"] == "complete");
            if !loaded {
                sleep(Duration::from_millis(100)).await;
            }
        }
        let page = self.enter().await?;
        self.run(&page, "ink.settle()").await?;
        let mut info = self.run(&page, "ink.page()").await?;
        if !loaded {
            info["still_loading"] = json!(true);
        }
        self.add_blocked(&mut info);
        Ok(info)
    }

    pub fn add_blocked(&self, info: &mut Value) {
        if self.access.is_browsing() {
            return;
        }
        let blocked = self.browser.take_blocked();
        if !blocked.is_empty() {
            info["blocked"] = json!({
                "addresses": blocked,
                "note": "The user did not allow these, so parts of the page may be missing. Only the user can add them with --web-allow.",
            });
        }
    }

    pub async fn inspect(
        &self,
        element: Option<&str>,
        limit: usize,
        styles: bool,
    ) -> Result<Value, Fault> {
        let page = self.enter().await?;
        let options = json!({ "target": element, "limit": limit, "styles": styles });
        let mut info = self.run(&page, "ink.page()").await?;
        let found = self.run(&page, &format!("ink.inspect({options})")).await?;
        for (key, value) in found.as_object().into_iter().flatten() {
            info[key] = value.clone();
        }
        self.add_blocked(&mut info);
        Ok(info)
    }

    pub async fn capture(
        &self,
        element: Option<&str>,
        full_page: bool,
        scale: f64,
    ) -> Result<Value, Fault> {
        if element.is_some() && full_page {
            return Err(Fault::invalid("choose either element or full_page"));
        }
        if !(0.1..=4.0).contains(&scale) {
            return Err(Fault::invalid("scale must be between 0.1 and 4"));
        }
        let page = self.enter().await?;
        let mut info = self.run(&page, "ink.page()").await?;
        let whole = self.extent().await?;
        let area = match element {
            Some(element) => self.area_of(&page, element).await?.meet(whole),
            None if full_page => Some(whole),
            None => {
                let view = &info["viewport"];
                let number = |key: &str| view[key].as_f64().unwrap_or_default();
                Some(Area {
                    x: number("scroll_x"),
                    y: number("scroll_y"),
                    width: number("width"),
                    height: number("height"),
                })
            }
        }
        .ok_or_else(|| Fault::invalid("that element has nothing to capture"))?;
        let used = area.scale(scale);
        let density = if self.access.is_browsing() {
            f64::from(super::browser::SHARP)
        } else {
            1.
        };
        info["png"] = json!(self.shoot(area, used / density).await?);
        info["area"] =
            json!({ "x": area.x, "y": area.y, "width": area.width, "height": area.height });
        info["scale"] = json!(used);
        self.add_blocked(&mut info);
        Ok(info)
    }

    /// A PNG of part of the page as base64.
    pub async fn shoot(&self, area: Area, scale: f64) -> Result<String, Fault> {
        let mut image = self
            .send(
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "captureBeyondViewport": true,
                    "clip": { "x": area.x, "y": area.y, "width": area.width, "height": area.height, "scale": scale },
                }),
            )
            .await?;
        match image["data"].take() {
            Value::String(data) => Ok(data),
            _ => Err(failed("the browser returned no image")),
        }
    }

    /// The whole document in page coordinates.
    pub async fn extent(&self) -> Result<Area, Fault> {
        let metrics = self.send("Page.getLayoutMetrics", json!({})).await?;
        serde_json::from_value(metrics["cssContentSize"].clone())
            .map_err(|_| failed("the browser did not report the page size"))
    }

    pub async fn area_of(&self, page: &Page, element: &str) -> Result<Area, Fault> {
        let area = self
            .run(page, &format!("ink.place(ink.find({}))", json!(element)))
            .await?;
        serde_json::from_value(area).map_err(|_| failed("the element has no position"))
    }

    /// Checks that the open page is one the user allows, and prepares it for scripts.
    pub async fn enter(&self) -> Result<Page, Fault> {
        let tree = self.send("Page.getFrameTree", json!({})).await?;
        let frame = &tree["frameTree"]["frame"];
        if let Some(url) = frame["unreachableUrl"]
            .as_str()
            .filter(|url| !url.is_empty())
        {
            return Err(self.refusal(&format!("could not load {url}")));
        }
        let url = frame["url"].as_str().unwrap_or_default();
        if url == "about:blank" {
            return Err(Fault::new(
                "no_page",
                "no page is open; call web_open first",
            ));
        }
        if !self.access.allows(url) {
            return Err(self.refusal("the page moved to an address that is not allowed"));
        }
        let id = frame["id"].as_str().unwrap_or_default().to_owned();
        let world = self
            .send(
                "Page.createIsolatedWorld",
                json!({ "frameId": id, "worldName": "ink" }),
            )
            .await?;
        let page = Page {
            frame: id,
            context: world["executionContextId"].as_i64().unwrap_or_default(),
        };
        // A cancelled import can leave its isolation and its preparation behind.
        self.run(
            &page,
            &format!("{SCRIPT}\nink.restore(); globalThis.inkImport?.tidy(); true"),
        )
        .await?;
        self.send("Emulation.setDefaultBackgroundColorOverride", json!({}))
            .await?;
        Ok(page)
    }

    fn refusal(&self, reason: &str) -> Fault {
        let blocked = self.browser.take_blocked();
        if blocked.is_empty() {
            return failed(format!("the page did not load: {reason}"));
        }
        Fault::new(
            "web_blocked",
            format!(
                "the user did not allow {}. Allowed: {}. Only the user can change this, by starting ink-mcp with another --web-allow.",
                blocked.join(", "),
                self.access.describe().join(", ")
            ),
        )
    }

    pub async fn send(&self, method: &str, params: Value) -> Result<Value, Fault> {
        self.browser.send(method, params).await
    }

    /// Sends a command right away. The answer can wait, or be ignored.
    pub(super) fn begin(
        &self,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Result<Value, Fault>> + use<> {
        self.browser.begin(method, params)
    }

    /// Evaluates an expression in Ink's own script world.
    pub async fn run(&self, page: &Page, expression: &str) -> Result<Value, Fault> {
        let result = self
            .send(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "contextId": page.context,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
            )
            .await?;
        returned(result)
    }

    /// The browser's id for an element, which outlives script handles.
    pub async fn node_of(&self, page: &Page, element: &str) -> Result<i64, Fault> {
        let result = self
            .send(
                "Runtime.evaluate",
                json!({ "expression": format!("ink.find({})", json!(element)), "contextId": page.context }),
            )
            .await?;
        let object = result["result"]["objectId"].clone();
        returned(result)?;
        let node = self
            .send("DOM.describeNode", json!({ "objectId": object }))
            .await?;
        node["node"]["backendNodeId"]
            .as_i64()
            .ok_or_else(|| failed("the browser lost track of the element"))
    }

    /// Calls a function with an element as `this`.
    pub async fn call_on(
        &self,
        page: &Page,
        node: i64,
        function: &str,
        argument: Value,
    ) -> Result<Value, Fault> {
        let object = self
            .send(
                "DOM.resolveNode",
                json!({ "backendNodeId": node, "executionContextId": page.context }),
            )
            .await?;
        let result = self
            .send(
                "Runtime.callFunctionOn",
                json!({
                    "functionDeclaration": function,
                    "objectId": object["object"]["objectId"],
                    "arguments": [{ "value": argument }],
                    "returnByValue": true,
                }),
            )
            .await?;
        returned(result)
    }

    /// Captures one element by itself on a transparent background. Without `contents` this is
    /// only its background.
    pub async fn isolate(
        &self,
        page: &Page,
        node: i64,
        contents: bool,
        area: Area,
    ) -> Result<Vec<u8>, Fault> {
        self.call_on(
            page,
            node,
            "function (contents) { return ink.isolate(this, contents); }",
            json!(contents),
        )
        .await?;
        self.send(
            "Emulation.setDefaultBackgroundColorOverride",
            json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } }),
        )
        .await?;
        let image = self.shoot(area, area.scale(2.)).await;
        self.run(page, "ink.restore(); true").await?;
        self.send("Emulation.setDefaultBackgroundColorOverride", json!({}))
            .await?;
        STANDARD
            .decode(image?)
            .map_err(|_| failed("the browser returned a damaged image"))
    }

    /// The bytes of an image the page has already loaded.
    pub async fn image(&self, page: &Page, url: &str) -> Option<Vec<u8>> {
        if let Some(data) = url.strip_prefix("data:") {
            let (kind, data) = data.split_once(',')?;
            return kind
                .ends_with(";base64")
                .then(|| STANDARD.decode(data).ok())?;
        }
        let resource = self
            .send(
                "Page.getResourceContent",
                json!({ "frameId": page.frame, "url": url }),
            )
            .await
            .ok()?;
        if resource["base64Encoded"] != true {
            return None;
        }
        STANDARD.decode(resource["content"].as_str()?).ok()
    }
}

fn returned(mut result: Value) -> Result<Value, Fault> {
    let error = &result["exceptionDetails"];
    if error.is_null() {
        return Ok(result["result"]["value"].take());
    }
    let message = error["exception"]["description"]
        .as_str()
        .or_else(|| error["text"].as_str())
        .unwrap_or("the page script failed");
    let message = message.lines().next().unwrap_or_default();
    Err(Fault::invalid(
        message.strip_prefix("Error: ").unwrap_or(message),
    ))
}
