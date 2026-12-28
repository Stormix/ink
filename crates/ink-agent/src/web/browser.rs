//! A separate, headless Chromium process with an empty profile, controlled over private pipes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use uuid::Uuid;

use super::access::Access;
use crate::wire::Fault;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

const REPLY: Duration = Duration::from_secs(30);
const PROFILE: &str = "ink-web-";
/// Device pixels for each pixel of a page in the panel.
pub const SHARP: u32 = 2;
const MAX_BLOCKED: usize = 50;

/// One tab. The browser it runs in ends with its last tab.
pub struct Browser {
    host: Arc<Host>,
    session: String,
    target: String,
    activity: Arc<Mutex<Activity>>,
}

/// A running browser with one private context, which its tabs share.
pub struct Host {
    process: Option<Process>,
    link: Arc<Link>,
    context: String,
    tabs: Tabs,
}

/// Tabs by DevTools session. Embedded frames from other sites have sessions of their own and
/// follow the rules of the tab they are in.
type Tabs = Arc<Mutex<HashMap<String, Rules>>>;

#[derive(Clone)]
struct Rules {
    tab: String,
    access: Arc<Access>,
    activity: Arc<Mutex<Activity>>,
}

/// What the page has been doing, as reported by browser events.
#[derive(Default)]
struct Activity {
    blocked: VecDeque<String>,
    loading: HashSet<String>,
    viewer: Option<super::canvas::Viewer>,
}

impl Host {
    /// `sharp` streams pages at [`SHARP`] times their size.
    pub async fn launch(access: Arc<Access>, sharp: bool) -> Result<Arc<Self>, Fault> {
        let browsing = access.is_browsing();
        let started = tokio::task::spawn_blocking(move || start(&access, sharp))
            .await
            .map_err(|_| failed("the browser could not be started"))?;
        let (process, link, events) = started
            .map_err(|error| failed(format!("the browser could not be started: {error}")))?;
        let mut host = Self {
            process: Some(process),
            link,
            context: String::new(),
            tabs: Tabs::default(),
        };
        // Tabs can live on different runtimes, so this belongs to none of them.
        let (link, tabs) = (Arc::downgrade(&host.link), host.tabs.clone());
        std::thread::Builder::new()
            .name("ink-web-events".into())
            .spawn(move || supervise(link, tabs, events))
            .map_err(|error| failed(error.to_string()))?;
        let context = host
            .link
            .send(
                "",
                "Target.createBrowserContext",
                json!({ "disposeOnDetach": true }),
            )
            .await?;
        context["browserContextId"]
            .as_str()
            .unwrap_or_default()
            .clone_into(&mut host.context);
        if browsing {
            // Chromium checks the resolved peer, including WebSockets that bypass Fetch.
            for name in ["local-network-access", "local-network", "loopback-network"] {
                host.link
                    .send(
                        "",
                        "Browser.setPermission",
                        json!({
                            "browserContextId": host.context,
                            "permission": { "name": name },
                            "setting": "denied"
                        }),
                    )
                    .await
                    .map_err(|error| {
                        failed(format!(
                            "Update Chrome or Edge to use local network protection: {}",
                            error.message
                        ))
                    })?;
            }
        }
        host.link
            .send(
                "",
                "Browser.setDownloadBehavior",
                json!({ "behavior": "deny", "browserContextId": host.context }),
            )
            .await?;
        host.link
            .send("", "Target.setDiscoverTargets", json!({ "discover": true }))
            .await?;
        Ok(Arc::new(host))
    }

    pub fn is_running(&self) -> bool {
        self.link.pending().is_some()
    }

    fn end(&mut self) -> Option<JoinHandle<()>> {
        let process = self.process.take()?;
        // Windows can take many seconds to tear down a browser, so nobody waits for it here.
        std::thread::Builder::new()
            .name("ink-web-close".into())
            .spawn(move || drop(process))
            .ok()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.end();
    }
}

impl Browser {
    pub async fn launch(access: Arc<Access>) -> Result<Self, Fault> {
        Self::open(Host::launch(access.clone(), false).await?, access).await
    }

    /// Opens a tab and puts its requests under the user's rules.
    pub async fn open(host: Arc<Host>, access: Arc<Access>) -> Result<Self, Fault> {
        let link = host.link.clone();
        let target = link
            .send(
                "",
                "Target.createTarget",
                json!({ "url": "about:blank", "browserContextId": host.context }),
            )
            .await?;
        let mut tab = Self {
            host,
            session: String::new(),
            target: target["targetId"].as_str().unwrap_or_default().to_owned(),
            activity: Arc::default(),
        };
        let attached = link
            .send(
                "",
                "Target.attachToTarget",
                json!({ "targetId": tab.target, "flatten": true }),
            )
            .await?;
        attached["sessionId"]
            .as_str()
            .ok_or_else(|| failed("the browser did not open a tab"))?
            .clone_into(&mut tab.session);
        lock(&tab.host.tabs).insert(
            tab.session.clone(),
            Rules {
                tab: tab.session.clone(),
                access,
                activity: tab.activity.clone(),
            },
        );
        tab.send("Page.enable", json!({})).await?;
        tab.send("Fetch.enable", intercept()).await?;
        // Frames from other sites wait until their requests are checked too.
        tab.send("Target.setAutoAttach", attach()).await?;
        Ok(tab)
    }

    pub async fn send(&self, method: &str, params: Value) -> Result<Value, Fault> {
        self.begin(method, params).await
    }

    /// Sends a command right away. The answer can wait, or be ignored.
    pub fn begin(
        &self,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Result<Value, Fault>> + use<> {
        self.host.link.begin(&self.session, method, params)
    }

    pub(super) fn watch(&self, viewer: super::canvas::Viewer) {
        lock(&self.activity).viewer = Some(viewer);
    }

    pub fn is_running(&self) -> bool {
        self.host.is_running() && lock(&self.host.tabs).contains_key(&self.session)
    }

    /// Addresses refused since the last call.
    pub fn take_blocked(&self) -> Vec<String> {
        lock(&self.activity).blocked.drain(..).collect()
    }

    pub fn is_loading(&self) -> bool {
        !lock(&self.activity).loading.is_empty()
    }

    /// Ends the tab, and the browser if this was its last one. The thread finishes once the
    /// profile is deleted.
    pub fn close(self) -> Option<JoinHandle<()>> {
        let host = self.host.clone();
        drop(self);
        Arc::into_inner(host)?.end()
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        lock(&self.host.tabs).retain(|_, rules| rules.tab != self.session);
        let target = json!({ "targetId": self.target });
        self.host.link.post("", "Target.closeTarget", target, None);
    }
}

fn intercept() -> Value {
    json!({ "patterns": [{ "urlPattern": "*" }], "handleAuthRequests": true })
}

fn attach() -> Value {
    json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true })
}

struct Process {
    child: Child,
    /// Closing it ends every process the browser started.
    job: Option<platform::Job>,
    profile: Profile,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        self.job.take();
        let _ = self.child.wait();
        self.profile.remove();
    }
}

type Pending = HashMap<u64, oneshot::Sender<Result<Value, String>>>;

/// The DevTools connection. `None` in `pending` means the browser is gone.
struct Link {
    state: Mutex<(u64, Option<Pending>)>,
    outbox: std::sync::mpsc::Sender<Vec<u8>>,
}

impl Link {
    fn pending(&self) -> Option<MutexGuard<'_, (u64, Option<Pending>)>> {
        let state = lock(&self.state);
        state.1.is_some().then_some(state)
    }

    async fn send(&self, session: &str, method: &str, params: Value) -> Result<Value, Fault> {
        self.begin(session, method, params).await
    }

    fn begin(
        &self,
        session: &str,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Result<Value, Fault>> + use<> {
        let (reply, answer) = oneshot::channel();
        self.post(session, method, params, Some(reply));
        async {
            match timeout(REPLY, answer).await {
                Ok(Ok(Ok(value))) => Ok(value),
                Ok(Ok(Err(message))) => Err(failed(message)),
                Ok(Err(_)) => Err(failed(
                    "the browser closed; call web_open to start it again",
                )),
                Err(_) => Err(Fault::new(
                    "web_timeout",
                    "the page did not answer; call web_open to load it again, or web_close",
                )),
            }
        }
    }

    fn post(
        &self,
        session: &str,
        method: &str,
        params: Value,
        reply: Option<oneshot::Sender<Result<Value, String>>>,
    ) {
        let id = {
            let mut state = lock(&self.state);
            state.0 += 1;
            let id = state.0;
            let Some(pending) = &mut state.1 else { return };
            pending.retain(|_, waiting| !waiting.is_closed());
            if let Some(reply) = reply {
                pending.insert(id, reply);
            }
            id
        };
        let mut message = json!({ "id": id, "method": method, "params": params });
        if !session.is_empty() {
            message["sessionId"] = json!(session);
        }
        let _ = self.outbox.send(message.to_string().into_bytes());
    }

    fn deliver(&self, mut message: Value) -> Option<Value> {
        let Some(id) = message["id"].as_u64() else {
            return Some(message);
        };
        let waiting = lock(&self.state)
            .1
            .as_mut()
            .and_then(|pending| pending.remove(&id));
        if let Some(waiting) = waiting {
            let _ = waiting.send(match message["error"]["message"].as_str() {
                Some(error) => Err(error.to_owned()),
                None => Ok(message["result"].take()),
            });
        }
        None
    }
}

/// Answers the browser's own questions: whether a request may go out, and what to do about
/// sign-in prompts, dialogs and extra windows.
fn supervise(link: std::sync::Weak<Link>, tabs: Tabs, mut events: mpsc::UnboundedReceiver<Value>) {
    while let Some(event) = events.blocking_recv() {
        let Some(link) = link.upgrade() else { return };
        let session = event["sessionId"].as_str().unwrap_or_default();
        let params = &event["params"];
        let method = event["method"].as_str().unwrap_or_default();
        if method == "Target.targetCreated" && params["targetInfo"]["openerId"].is_string() {
            let target = json!({ "targetId": params["targetInfo"]["targetId"] });
            link.post("", "Target.closeTarget", target, None);
            continue;
        }
        let Some(Rules {
            tab,
            access,
            activity,
        }) = lock(&tabs).get(session).cloned()
        else {
            continue;
        };
        let main = tab == session;
        if main && let Some(viewer) = &mut lock(&activity).viewer {
            viewer.event(method, params);
        }
        match method {
            "Page.screencastFrame" => link.post(
                session,
                "Page.screencastFrameAck",
                json!({"sessionId": params["sessionId"]}),
                None,
            ),
            "Fetch.requestPaused" => {
                let url = params["request"]["url"].as_str().unwrap_or_default();
                let id = &params["requestId"];
                if access.allows(url)
                    || (params["resourceType"] == "Document" && access.is_typed(url))
                {
                    link.post(
                        session,
                        "Fetch.continueRequest",
                        json!({ "requestId": id }),
                        None,
                    );
                } else {
                    let blocked = &mut lock(&activity).blocked;
                    let url: String = url.chars().take(300).collect();
                    if blocked.len() < MAX_BLOCKED && !blocked.contains(&url) {
                        blocked.push_back(url);
                    }
                    link.post(
                        session,
                        "Fetch.failRequest",
                        json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                        None,
                    );
                }
            }
            "Fetch.authRequired" => link.post(
                session,
                "Fetch.continueWithAuth",
                json!({ "requestId": params["requestId"], "authChallengeResponse": { "response": "CancelAuth" } }),
                None,
            ),
            "Page.javascriptDialogOpening" => link.post(
                session,
                "Page.handleJavaScriptDialog",
                json!({ "accept": params["type"] == "beforeunload" }),
                None,
            ),
            "Target.attachedToTarget" => {
                let child = params["sessionId"].as_str().unwrap_or_default();
                lock(&tabs).insert(
                    child.to_owned(),
                    Rules {
                        tab,
                        access,
                        activity,
                    },
                );
                link.post(child, "Fetch.enable", intercept(), None);
                link.post(child, "Target.setAutoAttach", attach(), None);
                link.post(child, "Runtime.runIfWaitingForDebugger", json!({}), None);
            }
            "Target.detachedFromTarget" => {
                let child = params["sessionId"].as_str().unwrap_or_default();
                lock(&tabs).remove(child);
            }
            "Page.frameStartedLoading" if main => {
                let frame = params["frameId"].as_str().unwrap_or_default();
                lock(&activity).loading.insert(frame.to_owned());
            }
            "Page.frameStoppedLoading" | "Page.frameDetached" if main => {
                let frame = params["frameId"].as_str().unwrap_or_default();
                lock(&activity).loading.remove(frame);
            }
            _ => {}
        }
    }
}

type Started = (Process, Arc<Link>, mpsc::UnboundedReceiver<Value>);

fn start(access: &Access, sharp: bool) -> io::Result<Started> {
    let profile = Profile::create()?;
    let (commands, to_browser) = io::pipe()?;
    let (from_browser, answers) = io::pipe()?;

    let mut command = Command::new(&access.browser);
    command
        .arg("--headless=new")
        .arg("--remote-debugging-pipe")
        .arg(format!("--user-data-dir={}", profile.folder.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--no-service-autorun",
            "--disable-sync",
            "--disable-extensions",
            "--disable-component-extensions-with-background-pages",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-default-apps",
            "--disable-breakpad",
            "--disable-client-side-phishing-detection",
            "--disable-search-engine-choice-screen",
            "--disable-features=msImplicitSignin,Translate,MediaRouter",
            "--metrics-recording-only",
            "--password-store=basic",
            "--mute-audio",
            "--hide-scrollbars",
            "--block-new-web-contents",
            // A proxy would look names up itself and get around the host rules.
            "--no-proxy-server",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            // Keeps Windows from signing in to servers with the user's account.
            "--auth-server-allowlist=none.invalid",
            "--auth-negotiate-delegate-allowlist=none.invalid",
        ]);
    if access.is_browsing() {
        command.arg("--enable-features=LocalNetworkAccessChecks,LocalNetworkAccessChecksWebSockets,LocalNetworkAccessChecksWebTransport,LocalNetworkAccessChecksWebRTC");
    }
    if sharp {
        // Without it frames come at the size of the page, whatever its device scale is.
        command.arg(format!("--force-device-scale-factor={SHARP}"));
        // A headless browser draws on the processor by default, too slow for a wide sharp page.
        #[cfg(target_os = "macos")]
        command.args(["--enable-gpu", "--use-angle=metal"]);
    }
    if let Some(rules) = access.resolver() {
        command.arg(format!("--host-resolver-rules={rules}"));
    }
    platform::prepare(&mut command, &commands, &answers, &profile.folder)?;
    let child = command
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // The browser has its own copies. Keeping these open would hide when it exits.
    drop((commands, answers));
    let mut child = Guard(Some(child));
    let job = platform::Job::contain(child.0.as_ref().expect("set above"))?;

    let (outbox, queue) = std::sync::mpsc::channel::<Vec<u8>>();
    let (events, receiver) = mpsc::unbounded_channel();
    let link = Arc::new(Link {
        state: Mutex::new((0, Some(HashMap::new()))),
        outbox,
    });
    std::thread::Builder::new()
        .name("ink-web-write".into())
        .spawn(move || {
            let mut pipe = to_browser;
            for mut message in queue {
                message.push(0);
                if pipe.write_all(&message).is_err() {
                    break;
                }
            }
        })?;
    std::thread::Builder::new()
        .name("ink-web-read".into())
        .spawn({
            let link = Arc::downgrade(&link);
            move || {
                let mut pipe = BufReader::with_capacity(1 << 16, from_browser);
                let mut message = Vec::new();
                while matches!(pipe.read_until(0, &mut message), Ok(count) if count > 0) {
                    message.pop_if(|last| *last == 0);
                    let Some(link) = link.upgrade() else { return };
                    if let Ok(value) = serde_json::from_slice(&message)
                        && let Some(event) = link.deliver(value)
                    {
                        let _ = events.send(event);
                    }
                    message.clear();
                }
                if let Some(link) = link.upgrade() {
                    lock(&link.state).1 = None;
                }
            }
        })?;
    let process = Process {
        child: child.0.take().expect("set above"),
        job: Some(job),
        profile,
    };
    Ok((process, link, receiver))
}

/// Ends a browser whose setup did not finish.
struct Guard(Option<Child>);

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A temporary browser profile. The lock file beside it shows that it is in use, which lets a
/// later start clean up after a crash.
struct Profile {
    folder: PathBuf,
    lock: Option<File>,
}

impl Profile {
    fn create() -> io::Result<Self> {
        let parent = std::env::temp_dir();
        sweep(&parent);
        let folder = parent.join(format!("{PROFILE}{}", Uuid::new_v4().simple()));
        let lock = platform::create_lock(&folder.with_extension("lock"))?;
        platform::create_private(&folder)?;
        // Chromium's mark for a profile that is set up. Without it Edge looks for other browsers
        // to import from.
        File::create(folder.join("First Run"))?;
        Ok(Self {
            folder,
            lock: Some(lock),
        })
    }

    fn remove(&mut self) {
        let Some(lock) = self.lock.take() else { return };
        // The browser's helper processes can hold files for a while after it has ended itself.
        for _ in 0..240 {
            if discard(&self.folder) {
                drop(lock);
                let _ = std::fs::remove_file(self.folder.with_extension("lock"));
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.remove();
    }
}

fn discard(folder: &Path) -> bool {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => true,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

fn sweep(parent: &Path) {
    for entry in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let ours = name
            .to_str()
            .and_then(|name| name.strip_prefix(PROFILE)?.strip_suffix(".lock"))
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        if !ours {
            continue;
        }
        if let Ok(lock) = platform::take_lock(&path)
            && discard(&path.with_extension(""))
        {
            drop(lock);
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn failed(message: impl Into<String>) -> Fault {
    Fault::new("web_failed", message)
}
