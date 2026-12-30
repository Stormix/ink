//! What the Blender add-on may ask of an open window: to be paired with a design, and to hand over
//! a model for it. It can't read a design or make any other edit.
//!
//! Each connection carries one line of JSON each way. The model itself goes through a private
//! folder, and a message only names the transfer.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use ink_model::MODEL_BYTES;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::oneshot,
    time::timeout,
};

use crate::{pipe, wire};

const PROTOCOL: u32 = 1;
const LONGEST_LINE: u64 = 16 * 1024;
const LONGEST_NAME: usize = 200;
const HELLO: Duration = Duration::from_secs(5);
/// How long someone has to answer before Blender gives up.
const ANSWER: Duration = Duration::from_secs(120);

/// What a window answers with. The text of an error is shown in Blender.
pub type Answer = Result<Value, String>;

pub enum Ask {
    /// The name of the Blender file that wants to send models.
    Pair {
        file: String,
    },
    Send(Model),
}

pub struct Model {
    pub token: String,
    /// Stays the same when the model is renamed or edited in Blender.
    pub source: String,
    pub name: String,
    pub data: Vec<u8>,
}

/// Answers one request. Dropping it tells Blender that Ink couldn't.
pub struct Reply(oneshot::Sender<Answer>);

impl Reply {
    pub fn send(self, answer: Answer) {
        let _ = self.0.send(answer);
    }

    /// Whether Blender stopped waiting.
    pub fn is_closed(&self) -> bool {
        self.0.is_closed()
    }
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum Message {
    Pair {
        protocol: u32,
        file: String,
    },
    Send {
        token: String,
        transfer: String,
        source: String,
        name: String,
    },
}

/// Listens for as long as it is held.
pub struct Endpoint {
    folder: PathBuf,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(1));
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

type Handler = dyn Fn(Ask, Reply) + Send + Sync;

/// `logical` is the group of the window's agent pipes. `root` holds the folder for transfers.
pub fn listen(
    logical: &str,
    root: &Path,
    ask: impl Fn(Ask, Reply) + Send + Sync + 'static,
) -> Result<Endpoint> {
    let group = format!("{logical}-blender");
    let name = pipe::unique(&group)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("ink-blender")
        .enable_all()
        .build()?;
    let mut listener = {
        let _guard = runtime.enter();
        pipe::Listener::bind(&name).context("could not create the Blender pipe")?
    };
    // This window is listed from here on, so another one that starts leaves its folder alone.
    sweep(root, &group);
    let folder = root.join(folder_of(&name, &group));
    create_private(&folder).context("could not create the folder for models from Blender")?;
    let ask: Arc<Handler> = Arc::new(ask);
    let shared: Arc<Path> = folder.as_path().into();
    runtime.spawn(async move {
        loop {
            let pipe = listener.accept().await;
            tokio::spawn(converse(pipe, shared.clone(), ask.clone()));
        }
    });
    Ok(Endpoint {
        folder,
        runtime: Some(runtime),
    })
}

async fn converse(pipe: pipe::Incoming, folder: Arc<Path>, ask: Arc<Handler>) {
    let (reader, mut writer) = tokio::io::split(pipe);
    let mut reader = BufReader::new(reader.take(LONGEST_LINE));
    let mut line = String::new();
    let Ok(Ok(1..)) = timeout(HELLO, reader.read_line(&mut line)).await else {
        return;
    };
    let mut rest = [0];
    let answer = tokio::select! {
        answer = answer(&line, &folder, &*ask) => answer,
        // Blender says nothing more, so this ends when it hangs up.
        _ = reader.read(&mut rest) => return,
    };
    let answer = match answer {
        Ok(result) => json!({ "result": result }),
        Err(error) => json!({ "error": error }),
    };
    if writer.write_all(&wire::encode(&answer)).await.is_ok() {
        let _ = writer.flush().await;
        // Closing a pipe discards unread bytes, so let Blender read this and leave first.
        let _ = timeout(HELLO, reader.read(&mut rest)).await;
    }
}

async fn answer(line: &str, folder: &Arc<Path>, ask: &Handler) -> Answer {
    let message = serde_json::from_str(line)
        .map_err(|_| "Ink didn’t understand the add-on. Update both and try again.")?;
    let (request, transfers) = match message {
        Message::Pair { protocol, .. } if protocol != PROTOCOL => {
            return Err("This add-on is for another version of Ink. Update both.".into());
        }
        Message::Pair { file, .. } => (Ask::Pair { file: short(&file) }, true),
        Message::Send {
            token,
            transfer,
            source,
            name,
        } => {
            const UNKNOWN: &str = "The add-on sent a model without a valid ID";
            if !is_id(&transfer) {
                return Err(UNKNOWN.into());
            }
            let file = folder.join(format!("{transfer}.glb"));
            let data = tokio::task::spawn_blocking(move || collect(&file))
                .await
                .map_err(|_| "Ink couldn’t read the model")??;
            if !is_id(&source) {
                return Err(UNKNOWN.into());
            }
            let model = Model {
                token,
                source,
                name: short(&name),
                data,
            };
            (Ask::Send(model), false)
        }
    };
    let (reply, answered) = oneshot::channel();
    ask(request, Reply(reply));
    let mut result = match timeout(ANSWER, answered).await {
        Ok(Ok(answer)) => answer?,
        Ok(Err(_)) => return Err("Ink couldn’t finish this. Try again.".into()),
        Err(_) => return Err("Nobody answered in Ink".into()),
    };
    if transfers && let Some(fields) = result.as_object_mut() {
        fields.insert("folder".into(), json!(folder.to_string_lossy()));
    }
    Ok(result)
}

/// Reads a transfer and removes it, whether or not it can be used.
fn collect(file: &Path) -> Result<Vec<u8>, String> {
    let read = || -> io::Result<Option<Vec<u8>>> {
        let meta = fs::symlink_metadata(file)?;
        if !meta.is_file() || meta.len() > MODEL_BYTES {
            return Ok(None);
        }
        fs::read(file).map(Some)
    };
    let data = read();
    let _ = fs::remove_file(file);
    data.map_err(|error| format!("Ink couldn’t read the model: {error}"))?
        .ok_or_else(|| "The model is larger than 64 MB".into())
}

/// Lowercase hex, so an ID can't lead out of the folder.
fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn short(name: &str) -> String {
    let name = name.chars().filter(|c| !c.is_control());
    name.take(LONGEST_NAME)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn create_private(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(target_os = "macos")]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// The part of a pipe's name that no other window has names its folder.
fn folder_of(pipe: &str, group: &str) -> String {
    let id = pipe.rsplit('.').next().unwrap_or_default();
    format!("{group}.{id}")
}

/// Removes the folders of windows that crashed.
fn sweep(root: &Path, group: &str) {
    let Ok(open) = pipe::prefix(group).and_then(|prefix| Ok(pipe::list(&prefix)?)) else {
        return;
    };
    let open: Vec<_> = open.iter().map(|pipe| folder_of(pipe, group)).collect();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let is_left = entry.file_name().to_str().is_some_and(|name| {
            name.strip_prefix(group)
                .is_some_and(|id| id.starts_with('.'))
                && !open.iter().any(|open| open == name)
        });
        if is_left {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}
