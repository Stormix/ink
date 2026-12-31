//! Providers the user set up in T3 Code. Ink starts the programs it can itself, see [`direct`],
//! and sends messages for the others through T3 Code.
//!
//! On that route T3 owns provider credentials and tool permissions. Ink holds only its own
//! outside-app grant, bound to the exact endpoint that issued it.
mod actions;
mod canvas;
mod catalog;
mod direct;
mod http;
mod oauth;
mod relay;
mod turn;

use std::env;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tokio::time::timeout;

pub use catalog::{Instance, skill_folders};
use http::Client;

/// Starts the ID of every provider from T3 Code. An instance ID follows it.
pub const PREFIX: &str = "t3:";

#[derive(Serialize, Deserialize)]
struct Login {
    endpoint: String,
    grant: oauth::Grant,
}

type Saved = Mutex<Option<Arc<Login>>>;
static LOGIN: OnceLock<Saved> = OnceLock::new();

#[cfg(any(windows, target_os = "macos"))]
fn credential() -> Option<keyring::Entry> {
    use sha2::{Digest, Sha256};

    let home = catalog::home()?;
    let account = Sha256::digest(home.as_os_str().as_encoded_bytes());
    keyring::Entry::new("dev.ink.editor.t3", &format!("{account:x}")).ok()
}

fn saved() -> &'static Saved {
    LOGIN.get_or_init(|| {
        #[cfg(any(windows, target_os = "macos"))]
        let login = credential()
            .and_then(|entry| entry.get_secret().ok())
            .and_then(|bytes| serde_json::from_slice::<Login>(&bytes).ok());
        #[cfg(not(any(windows, target_os = "macos")))]
        let login: Option<Login> = None;
        Mutex::new(login.map(Arc::new))
    })
}

/// Reads the local catalog and restores Ink’s grant off the UI thread.
pub fn discover() -> Vec<Instance> {
    let instances = catalog::discover();
    if instances.iter().any(|instance| instance.direct.is_err()) {
        saved();
    }
    instances
}

fn current() -> Option<Arc<Login>> {
    LOGIN
        .get()?
        .lock()
        .unwrap()
        .clone()
        .filter(|l| !l.grant.expires_soon())
}

pub fn connected() -> bool {
    current().is_some()
}

fn forget(login: &Arc<Login>) {
    let mut slot = saved().lock().unwrap();
    if slot
        .as_ref()
        .is_some_and(|active| Arc::ptr_eq(active, login))
    {
        *slot = None;
        drop(slot);
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(entry) = credential() {
            let _ = entry.delete_credential();
        }
    }
}

async fn sign_in(open: impl FnOnce(String) + Send) -> Result<()> {
    let endpoint = endpoint().await?;
    let grant = oauth::authorize(&http::build()?, &endpoint, open).await?;
    let login = Login {
        endpoint: endpoint.into(),
        grant,
    };
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(entry) = credential() {
        let _ = entry.set_secret(&serde_json::to_vec(&login)?);
    }
    *saved().lock().unwrap() = Some(Arc::new(login));
    Ok(())
}

/// Dropping this handle also closes the temporary browser callback listener.
pub struct SignIn {
    _lifetime: oneshot::Sender<()>,
}

pub fn authorize(
    open: impl FnOnce(String) + Send + 'static,
    done: impl FnOnce(Result<()>) + Send + 'static,
) -> Result<SignIn> {
    let (lifetime, cancelled) = oneshot::channel();
    std::thread::Builder::new()
        .name("ink-t3-login".into())
        .spawn(move || {
            let run = || -> Result<()> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = cancelled => Ok(()),
                        result = timeout(Duration::from_secs(300), sign_in(open)) =>
                            result.context("T3 Code sign-in timed out. Connect again.")?,
                    }
                })
            };
            done(run());
        })?;
    Ok(SignIn {
        _lifetime: lifetime,
    })
}

/// Forget local access even when T3 is offline.
pub fn disconnect() -> Result<()> {
    let Some(login) = current() else {
        return Ok(());
    };
    forget(&login);
    let url = validated_url(&login.endpoint)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async { oauth::revoke(&http::build()?, &url, &login.grant).await })
}

fn validated_url(value: &str) -> Result<Url> {
    let url = Url::parse(value).context("T3 Code returned an invalid address.")?;
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    ensure!(
        (url.scheme() == "https" || (url.scheme() == "http" && loopback))
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/mcp"
            && url.query().is_none()
            && url.fragment().is_none(),
        "T3 Code needs HTTPS or a localhost address. Check Sharing & access in T3 Code."
    );
    Ok(url)
}

async fn endpoint() -> Result<Url> {
    const START: &str = "Start T3 Code and check that its t3 command is installed.";
    let home = catalog::home().context(START)?;
    let launchers: &[&str] = if cfg!(windows) {
        &["t3.cmd", "t3.exe"]
    } else {
        &["t3"]
    };
    let paths = env::var_os("PATH").unwrap_or_default();
    let path = std::iter::once(home.join("bin"))
        .chain(env::split_paths(&paths).filter(|dir| dir.is_absolute()))
        .flat_map(|dir| launchers.iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file())
        .context(START)?;
    let args = ["mcp".into(), "url".into(), "--json".into()];
    let mut process =
        crate::Process::start(path.to_str().context(START)?, &args, &home, None).context(START)?;
    process.close_input();
    let result = timeout(Duration::from_secs(10), async {
        let value = process.read_json().await?.context(START)?;
        process.finish().await?;
        Ok::<_, anyhow::Error>(value)
    })
    .await
    .context(START)?
    .context(START)?;
    validated_url(result["url"].as_str().context(START)?)
}

pub(super) async fn run(
    session: &mut crate::Session,
    cancelled: oneshot::Receiver<()>,
) -> Result<()> {
    turn::run(session, cancelled).await
}
