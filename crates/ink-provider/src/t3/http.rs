use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::{Method, Response, StatusCode, Url, header::HeaderValue, redirect::Policy};
use serde_json::{Value, json};

use super::{Login, current, endpoint, forget};
use crate::picture::Encoded;

const CONNECT: &str = "Connect Ink to T3 Code again in Chat providers.";
const OFFLINE: &str = "Couldn’t reach T3 Code. Check that it’s running.";
const INVALID: &str = "Unexpected reply from T3 Code. Check your T3 Code version.";

pub(super) fn build() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .build()?)
}

pub(super) struct Client {
    http: reqwest::Client,
    login: Arc<Login>,
    session: Option<HeaderValue>,
    version: Option<String>,
    id: u64,
}

impl Client {
    pub(super) async fn connect() -> Result<Self> {
        let login = current().context(CONNECT)?;
        if endpoint().await?.as_str() != login.endpoint {
            forget(&login);
            bail!("The T3 Code address changed. Connect to T3 Code again.");
        }
        let mut client = Self {
            http: build()?,
            login,
            session: None,
            version: None,
            id: 0,
        };
        let init = client
            .request(
                "initialize",
                json!({
                    "protocolVersion":"2025-06-18", "capabilities":{},
                    "clientInfo":{"name":"Ink", "version":env!("CARGO_PKG_VERSION")}
                }),
            )
            .await?;
        client.version = Some(init["protocolVersion"].as_str().context(INVALID)?.into());
        client
            .post(json!({"jsonrpc":"2.0", "method":"notifications/initialized"}))
            .await?;
        Ok(client)
    }

    fn headers(&self, method: Method) -> reqwest::RequestBuilder {
        let mut request = self
            .http
            .request(method, &self.login.endpoint)
            .bearer_auth(&self.login.grant.access_token)
            .header("Accept", "application/json, text/event-stream");
        if let Some(id) = &self.session {
            request = request.header("Mcp-Session-Id", id);
        }
        if let Some(version) = &self.version {
            request = request.header("Mcp-Protocol-Version", version);
        }
        request
    }

    async fn post(&mut self, message: Value) -> Result<Response> {
        ensure!(
            current().is_some_and(|l| Arc::ptr_eq(&l, &self.login)),
            CONNECT
        );
        let response = self
            .headers(Method::POST)
            .json(&message)
            .send()
            .await
            .context(OFFLINE)?;
        if matches!(
            response.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            forget(&self.login);
            bail!(CONNECT);
        }
        ensure!(
            response.status().is_success(),
            "T3 Code returned HTTP {}.",
            response.status()
        );
        if let Some(id) = response.headers().get("mcp-session-id") {
            self.session = Some(id.clone());
        }
        Ok(response)
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        let response = self
            .post(json!({
                "jsonrpc":"2.0", "id":self.id, "method":method, "params":params
            }))
            .await?;
        let mut message = envelope(response, self.id).await?;
        ensure!(
            message["id"] == self.id && message["result"].is_object(),
            INVALID
        );
        Ok(message["result"].take())
    }

    pub(super) async fn call(&mut self, name: &str, args: Value) -> Result<Value> {
        self.try_call(name, args).await?.with_context(|| {
            format!("T3 Code declined {name}. Check the model, sign-in and Supervised access in T3 Code.")
        })
    }

    pub(super) async fn try_call(&mut self, name: &str, args: Value) -> Result<Option<Value>> {
        let mut result = self
            .request("tools/call", json!({"name": name, "arguments": args}))
            .await?;
        if result["isError"] == true {
            return Ok(None);
        }
        ensure!(result["structuredContent"].is_object(), INVALID);
        Ok(Some(result["structuredContent"].take()))
    }

    /// Stores an image with T3 and returns the attachment to send with a message.
    pub(super) async fn upload(&mut self, image: Encoded) -> Result<Value> {
        const FAILED: &str = "T3 Code didn’t accept the image. Try again.";
        let mut attachment = json!({
            "type": "image",
            "name": format!("image.{}", image.extension),
            "mimeType": image.mime,
            "sizeBytes": image.data.len(),
        });
        let slot = self
            .call(
                "t3_attachment_prepare_upload",
                json!({"upload": attachment}),
            )
            .await?;
        let path = slot["relativeUrl"].as_str().context(INVALID)?;
        let home = Url::parse(&self.login.endpoint)?;
        let url = home.join(path)?;
        // The address is signed. It needs no token, and the image goes nowhere else.
        ensure!(url.origin() == home.origin(), INVALID);
        let stored = self
            .http
            .post(url)
            .header("Content-Type", image.mime)
            .body(image.data)
            .send()
            .await
            .context(OFFLINE)?;
        ensure!(stored.status().is_success(), FAILED);
        attachment["id"] = slot["attachmentId"].clone();
        ensure!(attachment["id"].is_string(), INVALID);
        Ok(attachment)
    }

    pub(super) async fn close(&self) {
        if self.session.is_some() {
            let _ = self
                .headers(Method::DELETE)
                .timeout(Duration::from_secs(2))
                .send()
                .await;
        }
    }
}

// T3 can reply with a JSON body or an event stream containing notifications
// before the response. A matching envelope ends the wait even on an open stream.
async fn envelope(mut response: Response, id: u64) -> Result<Value> {
    let events = response
        .headers()
        .get("content-type")
        .is_some_and(|v| v.as_bytes().starts_with(b"text/event-stream"));
    let mut buffer = Vec::new();
    let mut data = Vec::new();
    let mut bytes = 0;
    while let Some(chunk) = response.chunk().await.context(OFFLINE)? {
        bytes += chunk.len();
        ensure!(
            bytes <= 16 * 1024 * 1024,
            "T3 Code response exceeded 16 MiB."
        );
        buffer.extend_from_slice(&chunk);
        if events {
            let mut used = 0;
            for line in buffer.split_inclusive(|&c| c == b'\n') {
                let Some(line) = line.strip_suffix(b"\n") else {
                    break;
                };
                used += line.len() + 1;
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                if let Some(value) = line.strip_prefix(b"data:") {
                    data.extend_from_slice(value);
                    data.push(b'\n');
                } else if line.is_empty() && !data.is_empty() {
                    let message: Value = serde_json::from_slice(&data).context(INVALID)?;
                    if message["id"] == id && message["method"].is_null() {
                        return Ok(message);
                    }
                    data.clear();
                }
            }
            buffer.drain(..used);
        }
    }
    serde_json::from_slice(&buffer).context(INVALID)
}
