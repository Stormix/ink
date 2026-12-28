use std::{path::Path, time::Duration};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{CodexModel, Model, claude_model};
use crate::{Connection, Driver, Process, Provider, acp, cli};

/// Runs only after an explicit request to start the selected program.
pub fn query(provider: &Provider) -> Result<Vec<Model>> {
    let dir = tempfile::Builder::new().prefix("ink-models-").tempdir()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), list(provider, dir.path()))
            .await
            .context("Model discovery timed out.")?
    })
}

async fn list(provider: &Provider, cwd: &Path) -> Result<Vec<Model>> {
    let connection = Connection::load(provider)?;
    let start = |args: &[String]| {
        Process::start_with(&provider.executable, args, cwd, None, &connection)
    };
    let mut models = match provider.driver {
        Driver::Claude => {
            let mut args = cli::claude_args();
            args.extend([
                "--no-session-persistence".into(),
                "--input-format".into(),
                "stream-json".into(),
            ]);
            claude(start(&args)?).await?
        }
        Driver::Codex => {
            let spawned = std::time::SystemTime::now();
            codex(
                start(&["app-server".into(), "--listen".into(), "stdio://".into()])?,
                spawned,
                super::codex_cache(provider.home.as_ref()),
            )
            .await?
        }
        Driver::Acp => acp::models(start(&provider.args)?, cwd).await?,
        Driver::T3 => anyhow::bail!("T3 Code manages its own model catalog."),
    };
    let mut seen = std::collections::HashSet::new();
    models.retain(|m| !m.slug.trim().is_empty() && seen.insert(m.slug.clone()));
    ensure!(!models.is_empty(), "No models reported.");
    Ok(models)
}

async fn claude(mut io: Process) -> Result<Vec<Model>> {
    io.write_json(&json!({"type":"control_request","request_id":"ink-models","request":{"subtype":"initialize"}})).await?;
    loop {
        let message = io
            .read_json()
            .await?
            .context("Claude Code closed before initialization.")?;
        let response = &message["response"];
        if message["type"] != "control_response" || response["request_id"] != "ink-models" {
            continue;
        }
        let entries = response["response"]["models"]
            .as_array()
            .context("Claude Code did not report models.")?;
        return Ok(entries
            .iter()
            .filter_map(|m| {
                let route = m["value"].as_str()?;
                if route == "default" {
                    return None;
                }
                // Third-party gateways can require the CLI route instead of the resolved backend ID.
                let slug = m["resolvedModel"]
                    .as_str()
                    .filter(|s| s.starts_with("claude-"))
                    .unwrap_or(route);
                claude_model(
                    slug,
                    m["displayName"].as_str().unwrap_or(slug),
                    &m["supportedEffortLevels"],
                    &Value::Null,
                )
            })
            .collect());
    }
}

async fn request(io: &mut Process, id: u64, method: &str, params: Value) -> Result<Value> {
    io.write_json(&json!({"id":id,"method":method,"params":params}))
        .await?;
    loop {
        let mut frame = io
            .read_json()
            .await?
            .context("Codex closed before returning models.")?;
        if frame["id"] == id && frame.get("method").is_none() {
            ensure!(frame["result"].is_object(), "Codex rejected {method}.");
            return Ok(frame["result"].take());
        }
    }
}

async fn codex(
    mut io: Process,
    spawned: std::time::SystemTime,
    cache: Option<std::path::PathBuf>,
) -> Result<Vec<Model>> {
    request(
        &mut io,
        0,
        "initialize",
        json!({
            "clientInfo":{"name":"ink","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":true}
        }),
    )
    .await?;
    io.write_json(&json!({"method":"initialized","params":{}}))
        .await?;
    // App-server refreshes the shared catalog asynchronously, after initialization.
    if let Some(path) = cache {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < deadline
            && path
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < spawned)
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    let mut models = Vec::new();
    let mut params = json!({});
    for page in 1..=64 {
        let response = request(&mut io, page, "model/list", params).await?;
        let entries = response["data"]
            .as_array()
            .context("Codex did not report models.")?;
        models.extend(
            entries
                .iter()
                .filter_map(|entry| CodexModel::deserialize(entry).ok()?.visible()),
        );
        let Some(next) = response["nextCursor"].as_str().filter(|c| !c.is_empty()) else {
            return Ok(models);
        };
        params = json!({"cursor":next});
    }
    anyhow::bail!("Codex model list did not finish.")
}
