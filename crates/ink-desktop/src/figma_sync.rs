//! Keeps designs in step with the Ink plugin in Figma, without a file in between.
//!
//! Ink listens only on this computer, and until someone turns it off. A plugin may send a design
//! after someone presses Allow in Ink, and Ink remembers it from then on. Any program or web page
//! here can reach the port and ask, so both sides show a number to compare, and nothing else about
//! a request is trusted.

pub mod design;
pub mod review;

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use crate::widgets::Button;
use ink_pen::figma::live;
use rune::{El, Tx, col, text};
use rune_kit::{ButtonVariant, ControlSize};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    interchange,
    link::Link,
    settings::{self, t, tf, tn},
    state::{Ink, Notice, Offer},
    theme::kit,
    widgets::section,
};

/// The plugin's manifest names this port too.
const PORT: u16 = 47615;
const MAX_HEAD: u64 = 16 * 1024;
const MAX_ASK: u64 = 4096;
/// A file can have many pages, and each has a name of up to 256 bytes.
const MAX_GIVE: u64 = 1024 * 1024;
const MAX_DESIGN: u64 = 256 * 1024 * 1024;
const MAX_VISITORS: usize = 8;
/// How long the question in Ink stays.
pub const ASKS_FOR: Duration = Duration::from_secs(120);
/// A plugin that asked and then stopped looking for the answer was closed.
const GONE_AFTER: Duration = Duration::from_secs(5);
/// Nobody can ask again this soon after a no.
const QUIET: Duration = Duration::from_secs(30);
const PATIENCE: Duration = Duration::from_secs(20);

/// Who made the edits that come from Figma by themselves.
pub const FIGMA: &str = "figma";

/// Names another port, so that a trial window leaves the plugin of the installed Ink alone.
const OTHER_PORT: &str = "INK_FIGMA_PORT";

pub fn has_own_port() -> bool {
    std::env::var_os(OTHER_PORT).is_some()
}

fn port() -> u16 {
    let other = std::env::var(OTHER_PORT).ok();
    other.and_then(|port| port.parse().ok()).unwrap_or(PORT)
}

/// Listens until it is dropped.
pub struct Server {
    shared: Arc<Shared>,
}

struct Shared {
    pairing: Mutex<Pairing>,
    stopped: AtomicBool,
    visitors: AtomicUsize,
    link: Arc<Link>,
}

#[derive(Default)]
struct Pairing {
    /// The secret that the plugin sends with every design.
    token: Option<String>,
    asking: Option<Asking>,
    refused: Option<Instant>,
}

/// A plugin that wants to connect.
struct Asking {
    /// Only the plugin that asked can collect the answer.
    secret: uuid::Uuid,
    /// Shown on both sides, so that people can tell that it is theirs.
    number: u8,
    file: String,
    since: Instant,
    seen: Instant,
    allowed: bool,
}

enum Answer {
    Waiting,
    Token(String),
    No,
}

impl Asking {
    fn active(&self) -> bool {
        self.since.elapsed() < ASKS_FOR && self.seen.elapsed() < GONE_AFTER
    }
}

impl Pairing {
    /// The question that someone still has to answer.
    fn question(&self) -> Option<&Asking> {
        let asking = self.asking.as_ref()?;
        (!asking.allowed && asking.active()).then_some(asking)
    }

    fn ask(&mut self, file: String) -> Result<&Asking, Refusal> {
        if self.refused.is_some_and(|at| at.elapsed() < QUIET) {
            return refuse(429, "Someone said no in Ink. Try again in half a minute");
        }
        if self.asking.as_ref().is_some_and(Asking::active) {
            return refuse(409, "Ink is already asking about another Figma window");
        }
        let random = uuid::Uuid::new_v4();
        let now = Instant::now();
        Ok(self.asking.insert(Asking {
            secret: random,
            number: 10 + u8::try_from(random.as_u128() % 90).unwrap_or_default(),
            file,
            since: now,
            seen: now,
            allowed: false,
        }))
    }

    /// What became of a question. The token is given out once.
    fn collect(&mut self, secret: &str) -> Answer {
        let Some(asking) = self
            .asking
            .as_mut()
            .filter(|a| a.active() && uuid::Uuid::try_parse(secret).ok() == Some(a.secret))
        else {
            return Answer::No;
        };
        if asking.allowed {
            self.asking = None;
            let token = uuid::Uuid::new_v4().simple().to_string();
            self.token = Some(token.clone());
            return Answer::Token(token);
        }
        asking.seen = Instant::now();
        Answer::Waiting
    }

    fn admits(&self, given: &str) -> bool {
        self.token.as_deref() == Some(given)
    }
}

impl Server {
    fn start(link: Arc<Link>, token: Option<String>) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port()))?;
        let shared = Arc::new(Shared {
            pairing: Mutex::new(Pairing {
                token,
                ..Pairing::default()
            }),
            stopped: AtomicBool::new(false),
            visitors: AtomicUsize::new(0),
            link,
        });
        let server = shared.clone();
        std::thread::Builder::new()
            .name("figma-sync".into())
            .spawn(move || serve(&listener, &server))?;
        Ok(Self { shared })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        // The thread waits for a visitor, so this is one.
        let port = SocketAddr::from((Ipv4Addr::LOCALHOST, port()));
        TcpStream::connect_timeout(&port, Duration::from_millis(200)).ok();
    }
}

impl Shared {
    fn pairing(&self) -> std::sync::MutexGuard<'_, Pairing> {
        self.pairing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn serve(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped.load(Ordering::Acquire) {
            return;
        }
        let Ok(stream) = stream else {
            continue;
        };
        if shared.visitors.fetch_add(1, Ordering::AcqRel) >= MAX_VISITORS {
            shared.visitors.fetch_sub(1, Ordering::AcqRel);
            continue;
        }
        let visited = Visit(shared.clone());
        // A failed spawn drops the visit, which closes the connection.
        std::thread::Builder::new()
            .name("figma-sync-visit".into())
            .spawn(move || visit(stream, &visited.0))
            .ok();
    }
}

/// Counts one connection for as long as it lasts, even if handling it panics.
struct Visit(Arc<Shared>);

impl Drop for Visit {
    fn drop(&mut self) {
        self.0.visitors.fetch_sub(1, Ordering::AcqRel);
    }
}

/// What went wrong, as an HTTP status and a sentence for the plugin to show.
type Refusal = (u16, String);

fn refuse<T>(status: u16, message: &str) -> Result<T, Refusal> {
    Err((status, message.into()))
}

fn visit(stream: TcpStream, shared: &Shared) {
    if stream.set_read_timeout(Some(PATIENCE)).is_err()
        || stream.set_write_timeout(Some(PATIENCE)).is_err()
    {
        return;
    }
    let mut reader = BufReader::new(&stream);
    let (status, body) = match answer(&mut reader, shared) {
        Ok(body) => (200, body),
        Err((status, message)) => (status, json!({ "error": message })),
    };
    let body = body.to_string();
    let head = format!(
        "HTTP/1.1 {status} Ink\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST\r\n\
         Access-Control-Allow-Headers: Authorization, Content-Type\r\n\
         Access-Control-Allow-Private-Network: true\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    // Someone who left before the answer needs none.
    let mut out = &stream;
    if out
        .write_all(head.as_bytes())
        .and_then(|()| out.write_all(body.as_bytes()))
        .is_ok()
    {
        out.flush().ok();
    }
    // Closing on someone who is still sending would cost them the answer.
    if stream.shutdown(Shutdown::Write).is_ok()
        && stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .is_ok()
    {
        std::io::copy(&mut reader.take(MAX_DESIGN), &mut std::io::sink()).ok();
    }
}

struct Head {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    token: Option<String>,
    length: Option<u64>,
}

fn read_head(reader: &mut impl BufRead) -> Result<Head, Refusal> {
    let mut reader = reader.take(MAX_HEAD);
    let mut line = || {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(_) if line.ends_with('\n') => Ok(line.trim_end().to_owned()),
            _ => refuse(400, "The request is incomplete"),
        }
    };
    let first = line()?;
    let mut words = first.split(' ');
    let (Some(method), Some(path)) = (words.next(), words.next()) else {
        return refuse(400, "The request is incomplete");
    };
    let mut head = Head {
        method: method.into(),
        path: path.into(),
        host: None,
        origin: None,
        token: None,
        length: None,
    };
    loop {
        let line = line()?;
        if line.is_empty() {
            return Ok(head);
        }
        let Some((name, value)) = line.split_once(':') else {
            return refuse(400, "The request is incomplete");
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => head.host = Some(value.into()),
            "origin" => head.origin = Some(value.into()),
            "authorization" => head.token = value.strip_prefix("Bearer ").map(str::to_owned),
            "content-length" => head.length = value.parse().ok(),
            _ => {}
        }
    }
}

fn read_body(reader: &mut impl BufRead, head: &Head, most: u64) -> Result<Vec<u8>, Refusal> {
    let Some(length) = head.length else {
        return refuse(411, "The request has no length");
    };
    if length > most {
        return refuse(
            413,
            "The selection is too large. Send fewer layers at a time",
        );
    }
    let mut body = Vec::new();
    match reader.take(length).read_to_end(&mut body) {
        Ok(read) if read as u64 == length => Ok(body),
        _ => refuse(400, "The request is incomplete"),
    }
}

fn answer(reader: &mut impl BufRead, shared: &Shared) -> Result<Value, Refusal> {
    let head = read_head(reader)?;
    // A web page can point its own name at this computer, and its requests then carry that name.
    let port = port();
    let local = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    if !head.host.as_ref().is_some_and(|host| local.contains(host)) {
        return refuse(403, "Ink only answers this computer");
    }
    // Figma runs plugins without an origin. Ordinary web pages always name theirs.
    if head
        .origin
        .as_deref()
        .is_some_and(|origin| origin != "null")
    {
        return refuse(403, "Ink only answers its Figma plugin");
    }
    match (head.method.as_str(), head.path.as_str()) {
        ("OPTIONS", _) => Ok(json!({})),
        ("GET", "/status") => {
            let connected = head
                .token
                .is_some_and(|token| shared.pairing().admits(&token));
            Ok(json!({ "app": "Ink", "version": live::VERSION, "connected": connected }))
        }
        ("POST", "/ask") => {
            #[derive(Deserialize)]
            struct Request {
                file: String,
            }
            let body = read_body(reader, &head, MAX_ASK)?;
            let Ok(request) = serde_json::from_slice::<Request>(&body) else {
                return refuse(400, "The request names no file");
            };
            let file: String = request.file.trim().chars().take(60).collect();
            let mut pairing = shared.pairing();
            let asking = pairing.ask(file.clone())?;
            let number = asking.number;
            let request = asking.secret;
            let answer = json!({ "request": request.simple().to_string(), "number": number });
            shared.link.post(Box::new(move |s, _| {
                let Some(server) = &s.ext.interchange.sync else {
                    return;
                };
                if !server
                    .shared
                    .pairing()
                    .question()
                    .is_some_and(|a| a.secret == request)
                {
                    return;
                }
                s.say(t("Let Figma and Ink sync?"), question(&file, number));
                s.offer(Offer::Figma(request));
            }));
            Ok(answer)
        }
        ("POST", "/connect") => {
            #[derive(Deserialize)]
            struct Request {
                request: String,
            }
            let body = read_body(reader, &head, MAX_ASK)?;
            let Ok(request) = serde_json::from_slice::<Request>(&body) else {
                return refuse(400, "The request is incomplete");
            };
            let answer = shared.pairing().collect(&request.request);
            match answer {
                Answer::Waiting => Ok(json!({ "waiting": true })),
                Answer::Token(token) => {
                    let kept = token.clone();
                    shared.link.post(Box::new(move |s, _| {
                        if connected(s, &kept) {
                            settings::change(|prefs| prefs.figma_token = kept);
                        }
                    }));
                    Ok(json!({ "token": token }))
                }
                Answer::No => refuse(403, "Ink didn’t get a yes. Ask again"),
            }
        }
        ("POST", "/sync") => {
            let Some(token) = head
                .token
                .as_ref()
                .filter(|token| shared.pairing().admits(token))
            else {
                return refuse(401, "Connect to Ink first");
            };
            let token = token.to_owned();
            let body = read_body(reader, &head, MAX_DESIGN)?;
            design::receive(
                &design::Sender {
                    link: &shared.link,
                    token,
                },
                &body,
            )
        }
        ("POST", "/give") => {
            let Some(token) = head
                .token
                .as_ref()
                .filter(|token| shared.pairing().admits(token))
            else {
                return refuse(401, "Connect to Ink first");
            };
            let token = token.to_owned();
            let body = read_body(reader, &head, MAX_GIVE)?;
            design::give(
                &design::Sender {
                    link: &shared.link,
                    token,
                },
                &body,
            )
        }
        ("POST", "/wait") => {
            let Some(token) = head
                .token
                .as_ref()
                .filter(|token| shared.pairing().admits(token))
            else {
                return refuse(401, "Connect to Ink first");
            };
            let token = token.to_owned();
            let body = read_body(reader, &head, MAX_ASK)?;
            design::wait(
                &design::Sender {
                    link: &shared.link,
                    token,
                },
                &body,
            )
        }
        _ => refuse(404, "Ink has nothing here"),
    }
}

fn connected(s: &Ink, token: &str) -> bool {
    s.ext
        .interchange
        .sync
        .as_ref()
        .is_some_and(|server| server.shared.pairing().admits(token))
}

fn question(file: &str, number: u8) -> String {
    tf(
        "“{0}” is asking. Allow it if the Ink plugin in Figma shows {1}. Ink asks only once.",
        &[file, &number.to_string()],
    )
}

/// Lets the plugin find this window, unless someone turned that off.
pub fn resume(s: &mut Ink) {
    let prefs = settings::prefs();
    if prefs.figma_listens {
        let token = Some(prefs.figma_token.clone()).filter(|token| !token.is_empty());
        // Another window may have the port already. Nobody asked for this one, so it says nothing.
        s.ext.interchange.sync = Server::start(s.link.clone(), token).ok();
    }
}

fn stop(s: &mut Ink, _: &mut Tx) {
    s.ext.interchange.sync = None;
    settings::change(|prefs| {
        prefs.figma_token.clear();
        prefs.figma_listens = false;
    });
}

/// The two-digit number can repeat, so approve only the original request.
pub fn allow(s: &mut Ink, request: uuid::Uuid) {
    let Some(server) = &s.ext.interchange.sync else {
        return;
    };
    let mut pairing = server.shared.pairing();
    let is_open = pairing.question().is_some_and(|a| a.secret == request);
    match pairing.asking.as_mut().filter(|_| is_open) {
        Some(asking) => asking.allowed = true,
        None => {
            drop(pairing);
            s.fail(
                t("Figma isn’t asking any more"),
                t("Open the Ink plugin in Figma again."),
            );
        }
    }
}

fn answer_no(s: &mut Ink, _: &mut Tx) {
    if let Some(server) = &s.ext.interchange.sync {
        let mut pairing = server.shared.pairing();
        pairing.asking = None;
        pairing.refused = Some(Instant::now());
    }
    let asks = |notice: &mut Notice| matches!(notice.offer, Some(Offer::Figma(_)));
    s.notice.take_if(asks);
}

/// Starts listening, or shows where things stand.
pub fn connect(s: &mut Ink, _: &mut Tx) {
    if s.ext.interchange.sync.is_none() {
        match Server::start(s.link.clone(), None) {
            Ok(server) => {
                s.ext.interchange.sync = Some(server);
                settings::change(|prefs| prefs.figma_listens = true);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                return s.fail(
                    t("Ink couldn’t connect to Figma"),
                    t("Another Ink window is already connected. Close it first."),
                );
            }
            Err(error) => return s.fail(t("Ink couldn’t connect to Figma"), error.to_string()),
        }
    }
    crate::extensions::open_interchange(s);
}

/// What Figma didn't get from the design on screen.
pub fn stays(s: &Ink) -> Option<El> {
    let all = review::stays(s);
    if all.is_empty() {
        return None;
    }
    let k = &*kit();
    let small = |words: &str| {
        text(words)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap_anywhere()
    };
    let mut lines = vec![small(t("Figma didn’t get these. It keeps what it had."))];
    lines.extend(all.iter().take(interchange::LISTED).map(|(name, what)| {
        col()
            .w_full()
            .gap(2.)
            .child(
                text(*name)
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            )
            .child(small(what))
    }));
    if all.len() > interchange::LISTED {
        lines.push(small(&tn(
            all.len() - interchange::LISTED,
            "And {0} more layer",
            "And {0} more layers",
        )));
    }
    Some(section("Only in Ink", vec![], lines))
}

pub fn panel(s: &Ink) -> El {
    let server = s.ext.interchange.sync.as_ref();
    let k = &*kit();
    let button = |key: &'static str, label: &str, press: fn(&mut Ink, &mut Tx)| {
        Button::new(t(label))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Large)
            .on_press(press)
            .build(k)
            .key(key)
            .w_full()
    };
    let note = interchange::note;
    let pairing = server.map(|server| server.shared.pairing());
    let mut lines = match pairing.as_deref() {
        None => vec![
            button("figma-connect", "Connect to Figma", connect),
            note(t(
                "Keeps a design the same here and in Figma, through the Ink plugin there.",
            )),
        ],
        Some(pairing) => {
            if let Some(asking) = pairing.question() {
                let request = asking.secret;
                vec![
                    note(&question(&asking.file, asking.number)),
                    Button::new(t("Allow"))
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Large)
                        .on_press(move |s: &mut Ink| {
                            s.notice = None;
                            allow(s, request);
                        })
                        .build(k)
                        .key("figma-allow")
                        .w_full(),
                    button("figma-refuse", "Don’t allow", answer_no),
                ]
            } else if pairing.token.is_some() {
                vec![
                    note(t(
                        "Figma is connected. In the plugin, press Sync with Ink to open a design here, or Get from Ink to take the page on screen to Figma. Both stay the same while the plugin is open.",
                    )),
                    button("figma-stop", "Disconnect", stop),
                ]
            } else {
                vec![
                    note(t(
                        "Open the Ink plugin in Figma, and Ink asks here whether to allow it.",
                    )),
                    button("figma-stop", "Turn off", stop),
                ]
            }
        }
    };
    let questions = review::count(s);
    if questions > 0 && !s.at_home {
        let label = tn(questions, "Review {0} change", "Review {0} changes");
        lines.push(button("figma-review", &label, |s, _| review::show(s)));
    }
    section("Figma plugin", vec![], lines)
}
