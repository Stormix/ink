use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, RequestBuilder, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Grant {
    pub(super) access_token: String,
    expires_at: u64,
}

impl Grant {
    pub(super) fn expires_soon(&self) -> bool {
        self.expires_at <= now() + 60
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn nonce() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow!("Couldn’t start a secure T3 sign-in."))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Deserialize)]
struct Registration {
    client_id: String,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    token_type: String,
    expires_in: u64,
    scope: String,
}

async fn request<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let mut response = request.send().await?;
    ensure!(response.status().is_success(), "T3 refused sign-in.");
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            body.len() + chunk.len() <= 32 * 1024,
            "Oversized T3 response."
        );
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| anyhow!("Invalid T3 sign-in response."))
}

pub(super) async fn authorize(
    http: &Client,
    endpoint: &Url,
    open: impl FnOnce(String) + Send,
) -> Result<Grant> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .context("Couldn’t open a local port for T3 sign-in.")?;
    let host = listener.local_addr()?.to_string();
    let redirect = format!("http://{host}/callback");
    let issuer = endpoint.origin().ascii_serialization();
    let register = http
        .post(endpoint.join("/oauth/mcp/register")?)
        .json(&json!({
            "client_name": "Ink",
            "redirect_uris": [redirect],
            "token_endpoint_auth_method": "none"
        }));
    let client: Registration = request(register)
        .await
        .context("Couldn’t register Ink. Check that T3 Code is running.")?;

    let state = nonce()?;
    let verifier = nonce()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = endpoint.join("/oauth/mcp/authorize")?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client.client_id)
        .append_pair("redirect_uri", &redirect)
        .append_pair("resource", endpoint.as_str())
        .append_pair("scope", "orchestration:read orchestration:operate")
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &challenge)
        .append_pair("state", &state);
    open(url.into());

    let code = loop {
        let (stream, _) = listener.accept().await?;
        // Browsers can open speculative connections before sending the redirect.
        let incoming = callback(stream, &host, &issuer, &state);
        if let Ok(Some(result)) = timeout(Duration::from_secs(2), incoming).await {
            break result?;
        }
    };
    drop(listener);
    let exchange = http.post(endpoint.join("/oauth/mcp/token")?).form(&[
        ("grant_type", "authorization_code"),
        ("client_id", client.client_id.as_str()),
        ("redirect_uri", &redirect),
        ("code", &code),
        ("code_verifier", &verifier),
        ("resource", endpoint.as_str()),
    ]);
    let token: Token = request(exchange)
        .await
        .context("T3 couldn’t complete sign-in. Connect again.")?;
    ensure!(
        token.token_type.eq_ignore_ascii_case("Bearer") && !token.access_token.is_empty(),
        "T3 returned an invalid sign-in."
    );
    let grant = Grant {
        access_token: token.access_token,
        expires_at: now().saturating_add(token.expires_in),
    };
    if !token.scope.split(' ').any(|s| s == "orchestration:operate") {
        let _ = revoke(http, endpoint, &grant).await;
        bail!("Read-only access can’t send messages. Connect again and choose Supervised in T3.");
    }
    ensure!(!grant.expires_soon(), "T3 sign-in expired. Connect again.");
    Ok(grant)
}

async fn callback(
    mut stream: TcpStream,
    host: &str,
    issuer: &str,
    state: &str,
) -> Option<Result<String>> {
    let mut lines = BufReader::new((&mut stream).take(16 * 1024)).lines();
    let request = lines.next_line().await.ok()??;
    let query = request
        .strip_prefix("GET /callback?")?
        .strip_suffix(" HTTP/1.1")?;
    let mut local = false;
    loop {
        let line = lines.next_line().await.ok()??;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("host") {
            if local || value.trim() != host {
                return None;
            }
            local = true;
        }
    }
    let url = Url::parse(&format!("http://{host}/callback?{query}")).ok()?;
    let parameter = |key: &str| {
        let mut values = url.query_pairs().filter(|(k, _)| k == key);
        let value = values.next()?.1.into_owned();
        values.next().is_none().then_some(value)
    };
    if !local
        || parameter("state").as_deref() != Some(state)
        || parameter("iss").as_deref() != Some(issuer)
    {
        return None;
    }
    let response = b"HTTP/1.1 200 OK\r\n\
        Content-Type: text/plain; charset=utf-8\r\n\
        Cache-Control: no-store\r\n\
        Referrer-Policy: no-referrer\r\n\
        Connection: close\r\n\r\n\
        You can close this tab and return to Ink.";
    let _ = stream.write_all(response).await;
    if url.query_pairs().any(|(key, _)| key == "error") {
        return Some(Err(anyhow!(
            "T3 sign-in was declined. Connect again to retry."
        )));
    }
    Some(
        parameter("code")
            .filter(|c| !c.is_empty())
            .context("T3 didn’t return a sign-in code."),
    )
}

pub(super) async fn revoke(http: &Client, endpoint: &Url, grant: &Grant) -> Result<()> {
    const FAILED: &str = "Couldn’t revoke access. Remove Ink in T3 Code under Sharing & access.";
    let response = http
        .post(endpoint.join("/oauth/mcp/revoke")?)
        .form(&[("token", grant.access_token.as_str())])
        .send()
        .await
        .context(FAILED)?;
    ensure!(response.status().is_success(), FAILED);
    Ok(())
}
