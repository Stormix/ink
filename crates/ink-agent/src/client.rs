//! One bridge connection to one document owner.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;
use tokio::time::timeout;

use crate::pipe;
use crate::wire::{self, Fault, Hello, PROTOCOL, Request, Response, Welcome};

pub const LOST: &str = "connection_lost";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// Something the owner sent without being asked. `body` is `None` once the pipe closes.
pub struct Notice {
    pub pipe: String,
    pub body: Option<Value>,
}

type Waiter = oneshot::Sender<Result<Value, Fault>>;

/// `None` once the connection has closed.
#[derive(Clone)]
struct Pending(Arc<Mutex<Option<HashMap<u64, Waiter>>>>);

impl Pending {
    fn lock(&self) -> MutexGuard<'_, Option<HashMap<u64, Waiter>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self) {
        for waiter in self.lock().take().into_iter().flatten().map(|(_, w)| w) {
            let _ = waiter.send(Err(lost()));
        }
    }
}

pub struct Client {
    pub welcome: Welcome,
    output: mpsc::Sender<Vec<u8>>,
    pending: Pending,
    next: AtomicU64,
    tasks: [AbortHandle; 2],
}

impl Client {
    pub async fn connect(
        pipe: &str,
        secret: &str,
        name: &str,
        fixed: Option<&str>,
        notices: mpsc::Sender<Notice>,
    ) -> Result<Self, Fault> {
        timeout(
            CONNECT_TIMEOUT,
            Self::open(pipe, secret, name, fixed, notices),
        )
        .await
        .unwrap_or_else(|_| Err(Fault::new(LOST, "the document owner did not answer")))
    }

    async fn open(
        name: &str,
        secret: &str,
        agent: &str,
        fixed: Option<&str>,
        notices: mpsc::Sender<Notice>,
    ) -> Result<Self, Fault> {
        let pipe = pipe::connect(name)
            .await
            .map_err(|error| Fault::new(LOST, error.to_string()))?;
        let (reader, mut writer) = tokio::io::split(pipe);
        let (output, mut queue) = mpsc::channel::<Vec<u8>>(64);
        let pending = Pending(Arc::new(Mutex::new(Some(HashMap::new()))));

        let writing = tokio::spawn({
            let pending = pending.clone();
            async move {
                while let Some(frame) = queue.recv().await {
                    if writer.write_all(&frame).await.is_err() || writer.flush().await.is_err() {
                        break;
                    }
                }
                pending.close();
            }
        });
        let reading = tokio::spawn({
            let (pending, name) = (pending.clone(), name.to_owned());
            async move {
                let mut reader = BufReader::new(reader);
                let mut line = Vec::new();
                while let Ok(Some(())) = wire::read_line(&mut reader, &mut line).await {
                    let Ok(body) = serde_json::from_slice::<Value>(&line) else {
                        break;
                    };
                    if body.get("event").is_some() {
                        let pipe = name.clone();
                        let body = Some(body);
                        if notices.send(Notice { pipe, body }).await.is_err() {
                            break;
                        }
                    } else if let Ok(response) = serde_json::from_value::<Response>(body) {
                        let waiter = pending.lock().as_mut().and_then(|p| p.remove(&response.id));
                        if let Some(waiter) = waiter {
                            let _ = waiter.send(match response.outcome {
                                wire::Outcome::Result(value) => Ok(value),
                                wire::Outcome::Error(fault) => Err(fault),
                            });
                        }
                    }
                }
                pending.close();
                let _ = notices
                    .send(Notice {
                        pipe: name,
                        body: None,
                    })
                    .await;
            }
        });

        let mut client = Self {
            welcome: Welcome {
                host: String::new(),
                session: String::new(),
                document_id: String::new(),
                revision: 0,
            },
            output,
            pending,
            next: AtomicU64::new(1),
            tasks: [writing.abort_handle(), reading.abort_handle()],
        };
        let hello = Hello {
            protocol: PROTOCOL,
            secret: secret.into(),
            name: fixed.unwrap_or(agent).into(),
            client: fixed.map(|_| agent.to_owned()),
        };
        let welcome = client.request("hello", json!(hello)).await?;
        client.welcome = serde_json::from_value(welcome)
            .map_err(|_| Fault::new(LOST, "the document owner sent an unreadable greeting"))?;
        Ok(client)
    }

    pub fn is_open(&self) -> bool {
        self.pending.lock().is_some()
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, Fault> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let frame = wire::encode(&Request {
            id,
            method: method.into(),
            params,
        });
        if frame.len() > wire::MAX_FRAME {
            return Err(Fault::new("too_large", "the request is larger than 64 MiB"));
        }
        let (sender, receiver) = oneshot::channel();
        match self.pending.lock().as_mut() {
            Some(pending) => pending.insert(id, sender),
            None => return Err(lost()),
        };
        if self.output.send(frame).await.is_err() {
            return Err(lost());
        }
        receiver.await.unwrap_or_else(|_| Err(lost()))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.tasks.iter().for_each(AbortHandle::abort);
    }
}

fn lost() -> Fault {
    Fault::new(LOST, "the document owner closed the connection")
}
