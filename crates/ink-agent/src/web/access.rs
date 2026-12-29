//! What the user allowed the browser to reach.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail, ensure};

/// The browser and the addresses the user chose when they started `ink-mcp`. Agents cannot
/// change either.
#[derive(Clone, Debug)]
pub struct Access {
    pub(super) browser: PathBuf,
    rules: Vec<Rule>,
    local: Option<Arc<Local>>,
}

/// Whether a tab the user browses in may reach servers on this computer. Only pages that come from
/// this computer may, so a website can't look for them.
#[derive(Debug, Default)]
struct Local {
    on: AtomicBool,
    /// The address the user entered, as an origin. It may be opened from any page.
    typed: Mutex<Option<(String, u16)>>,
}

#[derive(Clone, Debug)]
enum Rule {
    /// Any public host over http or https.
    Web,
    Site {
        scheme: String,
        host: String,
        /// Whether `host` also stands for everything below it.
        below: bool,
        port: u16,
    },
    /// A folder of local files, in canonical form.
    Folder(PathBuf),
}

impl Access {
    /// A disposable paste has no user-entered address, allowed site or file root.
    pub(super) fn offline(browser: PathBuf) -> Self {
        Self {
            browser,
            rules: Vec::new(),
            local: None,
        }
    }

    /// `browser` is `edge`, `chrome` or the path of a Chromium-based browser. Each rule is an
    /// origin such as `http://localhost:3000` or `https://*.example.com`, a folder, or `*` for
    /// every public website.
    pub fn new(browser: &str, rules: &[String]) -> Result<Self> {
        ensure!(
            !rules.is_empty(),
            "--browser needs at least one --web-allow, such as http://localhost:3000 or a folder"
        );
        Ok(Self {
            browser: locate(browser)?,
            rules: rules
                .iter()
                .map(|rule| {
                    Rule::parse(rule).with_context(|| format!("invalid --web-allow '{rule}'"))
                })
                .collect::<Result<_>>()?,
            local: None,
        })
    }

    /// For a tab the user browses in: every public website, and this computer when they ask for it.
    pub(super) fn browsing(browser: PathBuf) -> Self {
        Self {
            browser,
            rules: vec![Rule::Web],
            local: Some(Arc::default()),
        }
    }

    /// Lets the user open an address on this computer.
    pub(super) fn type_address(&self, url: &str) {
        if let Some(local) = &self.local {
            *local.typed.lock().unwrap() = loopback(url);
        }
    }

    pub(super) fn is_browsing(&self) -> bool {
        self.local.is_some()
    }

    pub(super) fn is_typed(&self, url: &str) -> bool {
        self.local.as_ref().is_some_and(|local| {
            let typed = local.typed.lock().unwrap();
            typed.is_some() && *typed == loopback(url)
        })
    }

    /// Follows the tab to another page.
    pub(super) fn moved(&self, url: &str) {
        if let Some(local) = &self.local {
            local.on.store(loopback(url).is_some(), Relaxed);
            local.typed.lock().unwrap().take();
        }
    }

    pub(super) fn describe(&self) -> Vec<String> {
        self.rules
            .iter()
            .map(|rule| match rule {
                Rule::Web => "any public website".into(),
                Rule::Site {
                    scheme,
                    host,
                    below,
                    port,
                } => format!("{scheme}://{}{host}:{port}", if *below { "*." } else { "" }),
                Rule::Folder(path) => plain(path),
            })
            .collect()
    }

    /// Checks an address the browser is about to request, written the way Chromium normalizes it.
    pub(super) fn allows(&self, url: &str) -> bool {
        let Some((scheme, rest)) = url.split_once(':') else {
            return false;
        };
        match scheme {
            // These carry their own content or refer to something already loaded.
            "data" | "blob" => true,
            "about" => matches!(rest, "blank" | "srcdoc"),
            "http" | "https" => {
                let local = |local: &Arc<Local>| local.on.load(Relaxed);
                self.allows_site(scheme, rest)
                    || (self.local.as_ref().is_some_and(local) && loopback(url).is_some())
            }
            "file" => self.allows_file(rest),
            _ => false,
        }
    }

    fn allows_site(&self, scheme: &str, rest: &str) -> bool {
        let Some((asked, asked_port)) = authority(scheme, rest) else {
            return false;
        };
        self.rules.iter().any(|rule| match rule {
            Rule::Web => is_public(&asked),
            Rule::Site {
                scheme: allowed,
                host,
                below,
                port,
            } => {
                let same = if *below {
                    asked
                        .strip_suffix(host.as_str())
                        .is_some_and(|sub| sub.ends_with('.'))
                } else {
                    asked == *host
                };
                same && allowed == scheme && *port == asked_port
            }
            Rule::Folder(_) => false,
        })
    }

    fn allows_file(&self, rest: &str) -> bool {
        // A host here would be a network share, which Windows signs in to by itself.
        let Some(path) = rest.strip_prefix("///") else {
            return false;
        };
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let Some(path) = decode(path) else {
            return false;
        };
        #[cfg(windows)]
        let path = PathBuf::from(path.replace('/', "\\"));
        #[cfg(target_os = "macos")]
        let path = PathBuf::from(format!("/{path}"));
        if !is_local(&path) {
            return false;
        }
        let Ok(path) = path.canonicalize() else {
            return false;
        };
        self.rules
            .iter()
            .any(|rule| matches!(rule, Rule::Folder(folder) if path.starts_with(folder)))
    }

    /// Host rules for Chromium's resolver. They cover connections that request checks do not see,
    /// such as WebSockets and workers. `None` when every public host is allowed.
    pub(super) fn resolver(&self) -> Option<String> {
        let mut rules = vec!["MAP * ~NOTFOUND".to_owned()];
        for rule in &self.rules {
            match rule {
                Rule::Web => return None,
                Rule::Site { host, below, .. } => {
                    let below = if *below { "*." } else { "" };
                    rules.push(format!("EXCLUDE {below}{host}"));
                }
                Rule::Folder(_) => {}
            }
        }
        Some(rules.join(" , "))
    }
}

pub(super) fn canvas_url(raw: &str) -> Result<(String, String)> {
    let raw = raw.trim();
    ensure!(
        !raw.is_empty() && !raw.contains('\\') && !raw.chars().any(char::is_control),
        "Enter a website address"
    );
    let url = if raw.contains("://") {
        raw.to_owned()
    } else {
        let local = matches!(
            raw.split([':', '/', '?', '#']).next(),
            Some("localhost" | "127.0.0.1")
        ) || raw.starts_with("[::1]");
        format!("{}://{raw}", if local { "http" } else { "https" })
    };
    let (scheme, rest) = url.split_once("://").unwrap();
    let origin = format!("{scheme}://{}", rest.split(['/', '?', '#']).next().unwrap());
    let Rule::Site {
        host,
        port,
        below: false,
        ..
    } = Rule::parse(&origin)?
    else {
        bail!("Enter one site address")
    };
    ensure!(
        port != 0
            && (matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
                || (scheme == "https" && is_public(&host))),
        "Use localhost or a public HTTPS address"
    );
    Ok((url, origin))
}

impl Rule {
    fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        if text == "*" {
            return Ok(Self::Web);
        }
        if let Some((scheme, rest)) = text.split_once("://") {
            let scheme = scheme.to_ascii_lowercase();
            ensure!(
                matches!(scheme.as_str(), "http" | "https"),
                "only http and https addresses are supported"
            );
            let rest = rest.strip_suffix('/').unwrap_or(rest).to_ascii_lowercase();
            ensure!(
                !rest.contains(['/', '?', '#', '@']),
                "use only the scheme, host and port"
            );
            let (host, port) =
                authority(&scheme, &format!("//{rest}")).context("the host is not valid")?;
            let (host, below) = match host.strip_prefix("*.") {
                Some(host) => (host.to_owned(), true),
                None => (host, false),
            };
            ensure!(
                !host.is_empty()
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.:[]".contains(&b)),
                "write the host in plain ASCII, such as xn--bcher-kva.example"
            );
            ensure!(
                !below || host.contains('.'),
                "a wildcard needs a domain such as *.example.com"
            );
            return Ok(Self::Site {
                scheme,
                host,
                below,
                port,
            });
        }
        let path = Path::new(text);
        ensure!(
            is_local(path),
            "expected an origin such as http://localhost:3000, a folder on this computer, or *"
        );
        let folder = path.canonicalize().context("the folder does not exist")?;
        ensure!(folder.is_dir(), "that is not a folder");
        ensure!(
            folder.parent().is_some(),
            "a whole drive is too broad; choose a folder"
        );
        ensure!(is_local(&folder), "network folders are not supported");
        Ok(Self::Folder(folder))
    }
}

/// Host and port of `//host:port/...`.
fn authority(scheme: &str, rest: &str) -> Option<(String, u16)> {
    let authority = rest
        .strip_prefix("//")?
        .split(['/', '?', '#', '\\'])
        .next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let split = match authority.rfind(']') {
        Some(end) => authority[end + 1..].find(':').map(|at| end + 1 + at),
        None => authority.find(':'),
    };
    let (host, port) = match split {
        Some(at) => (&authority[..at], authority[at + 1..].parse().ok()?),
        None => (authority, if scheme == "https" { 443 } else { 80 }),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some((host, port))
}

/// Host and port of an address on this computer.
fn loopback(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once(':')?;
    let site = matches!(scheme, "http" | "https").then(|| authority(scheme, rest))??;
    let host = site.0.trim_start_matches('[').trim_end_matches(']');
    (host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
    .then_some(site)
}

fn is_public(host: &str) -> bool {
    let address = host.trim_start_matches('[').trim_end_matches(']');
    match address.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => public_v4(ip),
        Ok(IpAddr::V6(ip)) => ip.to_ipv4().map_or_else(|| public_v6(ip), public_v4),
        Err(_) => {
            host.contains('.')
                && ![".localhost", ".local", ".internal", ".lan", ".home.arpa"]
                    .iter()
                    .any(|suffix| host.ends_with(suffix))
        }
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || a == 0
        || (a == 100 && (64..128).contains(&b)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    // Global unicast addresses.
    ip.segments()[0] & 0xe000 == 0x2000
}

/// Whether a path is absolute and on a drive of this computer.
#[cfg(windows)]
fn is_local(path: &Path) -> bool {
    use std::path::Prefix;
    path.is_absolute()
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
}

/// Whether a path is absolute and outside the folders where macOS connects to a server as soon as
/// something looks inside. `..` could lead there, so it is refused.
#[cfg(target_os = "macos")]
fn is_local(path: &Path) -> bool {
    let mut parts = path.components();
    let shares = |part| matches!(part, Component::Normal(name) if name.eq_ignore_ascii_case("net") || name.eq_ignore_ascii_case("Network"));
    parts.next() == Some(Component::RootDir)
        && !parts.clone().any(|part| part == Component::ParentDir)
        && !parts.next().is_some_and(shares)
}

fn decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

/// The address of a page given as a URL or as a path on this computer.
pub(super) fn address(text: &str) -> String {
    let text = text.trim();
    if !is_local(Path::new(text)) {
        return text.to_owned();
    }
    #[cfg(windows)]
    let path = format!("/{}", text.replace('\\', "/"));
    #[cfg(target_os = "macos")]
    let path = text;
    let mut url = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:-_.~!$&'()*+,;=@".contains(&byte) {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// A canonical path without the `\\?\` prefix.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

#[cfg(windows)]
const EDGE: &str = r"Microsoft\Edge\Application\msedge.exe";
#[cfg(windows)]
const CHROME: &str = r"Google\Chrome\Application\chrome.exe";
#[cfg(target_os = "macos")]
const EDGE: &str = "Microsoft Edge.app/Contents/MacOS/Microsoft Edge";
#[cfg(target_os = "macos")]
const CHROME: &str = "Google Chrome.app/Contents/MacOS/Google Chrome";

/// Edge or Chrome, if either is installed.
pub fn installed() -> Option<PathBuf> {
    ["chrome", "edge"]
        .into_iter()
        .find_map(|name| locate(name).ok())
}

fn locate(browser: &str) -> Result<PathBuf> {
    let program = match browser.to_ascii_lowercase().as_str() {
        "edge" => EDGE,
        "chrome" => CHROME,
        _ => {
            let path = Path::new(browser);
            ensure!(
                path.is_absolute() && path.is_file(),
                "--browser must be edge, chrome or the full path of a Chromium-based browser"
            );
            return Ok(path.to_owned());
        }
    };
    #[cfg(windows)]
    let roots = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let roots = [
        Some(PathBuf::from("/Applications")),
        std::env::home_dir().map(|home| home.join("Applications")),
    ]
    .into_iter()
    .flatten();
    for root in roots {
        let path = root.join(program);
        if path.is_file() {
            return Ok(path);
        }
    }
    bail!("could not find {browser}; pass the full path of a Chromium-based browser")
}
