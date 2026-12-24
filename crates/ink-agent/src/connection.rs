//! A blocking client for programs that are not MCP harnesses, such as the command line.

use std::sync::Arc;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

use crate::mcp::{Bridge, Options};

/// Reaches every open document of one group, with the same tools and arguments as `ink-mcp`.
///
/// It is one participant in each document. Use and drop it outside async code.
pub struct Connection {
    /// `None` only while dropping.
    runtime: Option<Runtime>,
    bridge: Arc<Bridge>,
}

impl Connection {
    pub fn open(group: &str, name: &str) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("ink-connection")
            .enable_all()
            .build()
            .context("could not start the connection")?;
        let (notices, mut incoming) = mpsc::channel(256);
        let (output, mut queue) = mpsc::channel(256);
        let options = Options {
            group: group.into(),
            name: Some(name.into()),
            ..Options::default()
        };
        let bridge = Arc::new(Bridge::new(options, notices, output)?);
        // Nobody listens for live changes here, but the owners must not wait for a reader.
        runtime.spawn(async move { while incoming.recv().await.is_some() {} });
        runtime.spawn(async move { while queue.recv().await.is_some() {} });
        runtime.block_on(bridge.discover());
        Ok(Self {
            runtime: Some(runtime),
            bridge,
        })
    }

    /// Looks for open documents again and lists them.
    pub fn documents(&self) -> Result<Vec<Value>> {
        let runtime = self.runtime()?;
        Ok(runtime.block_on(async {
            self.bridge.discover().await;
            self.bridge.documents().await
        }))
    }

    /// Calls a tool. An error has a `code` and `message`, and `conflicts` when others got there
    /// first.
    pub fn call(&self, tool: &str, arguments: Value) -> Result<Value, Value> {
        let runtime = self
            .runtime()
            .map_err(|error| json!({ "code": "internal", "message": error.to_string() }))?;
        runtime
            .block_on(self.bridge.call(tool, arguments))
            .map_err(|fault| json!(fault))
    }

    fn runtime(&self) -> Result<&Runtime> {
        self.runtime.as_ref().context("the connection is closed")
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.bridge.disconnect();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
