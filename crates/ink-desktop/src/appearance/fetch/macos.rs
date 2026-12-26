//! Uses the curl that comes with macOS, which trusts the same certificates as the system.

use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use super::{
    ADDRESS, INSECURE, LIMIT, REDIRECTED, REDIRECTS, SLOW, STEP, UNKNOWN, UNREACHABLE, too_large,
};
use crate::settings::tf;

const CURL: &str = "/usr/bin/curl";

#[derive(Clone)]
pub struct Address {
    secure: bool,
    url: String,
}

impl Address {
    pub fn parse(url: &str) -> Result<Self, String> {
        // The part after # is for browsers and is never sent.
        let url = url.trim().split('#').next().unwrap_or_default();
        let (scheme, rest) = url.split_once("://").ok_or(ADDRESS)?;
        let secure = scheme.eq_ignore_ascii_case("https");
        let host = rest.split(['/', '?']).next().unwrap_or_default();
        if !(secure || scheme.eq_ignore_ascii_case("http"))
            || host.is_empty()
            // A name and password.
            || host.contains('@')
            || url.contains(|c: char| c.is_control() || c.is_whitespace())
        {
            return Err(ADDRESS.into());
        }
        Ok(Self {
            secure,
            url: url.to_owned(),
        })
    }
}

enum Answer {
    File(Vec<u8>),
    Moved(String),
}

pub fn download(
    address: &Address,
    accept: &[&str],
    deadline: Instant,
    take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let mut address = address.clone();
    // Followed here because curl would also go from https to http.
    for _ in 0..=REDIRECTS {
        match request(&address, accept, deadline)? {
            Answer::File(body) => return take(&body),
            Answer::Moved(url) => {
                let next = Address::parse(&url).map_err(|_| REDIRECTED)?;
                if address.secure && !next.secure {
                    return Err(REDIRECTED.into());
                }
                address = next;
            }
        }
    }
    Err(REDIRECTED.into())
}

struct Curl(Child);

/// These URLs are public. Let curl follow GitHub's HTTPS redirects without
/// sending intermediate response bodies to the checksum or the installer.
pub fn file(
    address: &Address,
    from: u64,
    time: Duration,
    take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<bool, String> {
    let failed = |error: std::io::Error| error.to_string();
    let mut curl = Curl(
        Command::new(CURL)
            .args(["-q", "--silent", "--fail", "--globoff", "--location"])
            .args(["--proto-redir", "=https", "--user-agent", "Ink"])
            .arg("--continue-at")
            .arg(from.to_string())
            .arg("--max-redirs")
            .arg(REDIRECTS.to_string())
            .arg("--connect-timeout")
            .arg(STEP.as_secs().to_string())
            .arg("--speed-time")
            .arg(STEP.as_secs().to_string())
            .args(["--speed-limit", "1"])
            .arg("--max-time")
            .arg(time.as_secs().to_string())
            .arg("--url")
            .arg(&address.url)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(failed)?,
    );
    let mut output = curl.0.stdout.take().ok_or(UNREACHABLE)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = output.read(&mut buffer).map_err(failed)?;
        if count == 0 {
            break;
        }
        take(&buffer[..count])?;
    }
    match curl.0.wait().map_err(failed)?.code() {
        Some(0) => Ok(true),
        // The server doesn't support ranges.
        Some(33) => Ok(false),
        code => Err(failure(code.unwrap_or_default())),
    }
}

impl Drop for Curl {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn request(address: &Address, accept: &[&str], deadline: Instant) -> Result<Answer, String> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(SLOW.into());
    }
    let url = address.url.replace('\\', r"\\").replace('"', r#"\""#);
    let step = STEP.as_secs();
    let accept = accept.join(", ");
    let config = format!(
        r#"url = "{url}"
globoff
silent
proto = "=http,https"
user-agent = "Ink"
header = "Accept: {accept}"
connect-timeout = {step}
speed-time = {step}
speed-limit = 1
max-time = {:.3}
max-filesize = {LIMIT}
write-out = "%{{stderr}}%{{http_code}} %{{redirect_url}}"
"#,
        left.as_secs_f64()
    );

    let failed = |error: std::io::Error| error.to_string();
    let mut curl = Curl(
        // Without -q, curl would read the user's own settings. The address goes through stdin
        // because every account can read a process's arguments.
        Command::new(CURL)
            .args(["-q", "--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(failed)?,
    );
    let pipes = (
        curl.0.stdin.take(),
        curl.0.stdout.take(),
        curl.0.stderr.take(),
    );
    let (Some(mut input), Some(output), Some(mut report)) = pipes else {
        return Err(UNREACHABLE.into());
    };
    input.write_all(config.as_bytes()).map_err(failed)?;
    drop(input);

    let mut body = Vec::new();
    output
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut body)
        .map_err(failed)?;
    if body.len() > LIMIT {
        return Err(too_large());
    }
    let mut answer = String::new();
    report.read_to_string(&mut answer).map_err(failed)?;
    match curl.0.wait().map_err(failed)?.code() {
        Some(0) => {}
        code => return Err(failure(code.unwrap_or_default())),
    }
    match answer.split_once(' ').unwrap_or_default() {
        ("200", _) => Ok(Answer::File(body)),
        ("301" | "302" | "303" | "307" | "308", url) if !url.is_empty() => {
            Ok(Answer::Moved(url.to_owned()))
        }
        (code, _) => Err(tf("The server answered {0}", &[code])),
    }
}

/// Explains curl's exit code.
fn failure(code: i32) -> String {
    match code {
        3 => ADDRESS.into(),
        6 => UNKNOWN.into(),
        7 | 52 | 55 | 56 => UNREACHABLE.into(),
        28 => SLOW.into(),
        35 | 51 | 53 | 54 | 58 | 59 | 60 | 77 | 83 | 90 | 91 => INSECURE.into(),
        63 => too_large(),
        code => tf("The download failed (error {0})", &[&code.to_string()]),
    }
}
