//! Newline-delimited JSON frames shared by the pipe server and its clients.

use std::io;

use ink_model::{Conflict, Failure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

pub const PROTOCOL: u32 = 1;
pub const MAX_FRAME: usize = 64 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub id: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Result(Value),
    Error(Fault),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub protocol: u32,
    /// Known only to one client. The public session id is derived from it, so a
    /// client keeps its identity across reconnects without others being able to take it.
    pub secret: String,
    pub name: String,
    /// When --name pins a display name, keep the actual client for the activity menu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Welcome {
    /// Changes whenever the owner restarts, which also clears its request history.
    pub host: String,
    pub session: String,
    pub document_id: String,
    pub revision: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fault {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<Clash>,
    /// How many more there are than `conflicts` lists.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub conflicts_omitted: usize,
    /// More about the error, such as the line a script stopped at. Never a file path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<Value>>,
}

/// A conflict and the edit that caused it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clash {
    #[serde(flatten)]
    pub conflict: Conflict,
    /// The layer's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_by: Option<String>,
    /// What that edit was called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Whether the agent that asked made that edit itself.
    #[serde(default, skip_serializing_if = "is_false")]
    pub yours: bool,
}

impl From<Conflict> for Clash {
    fn from(conflict: Conflict) -> Self {
        Self {
            conflict,
            name: None,
            changed_by: None,
            label: None,
            yours: false,
        }
    }
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Fault {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            revision: None,
            conflicts: Vec::new(),
            conflicts_omitted: 0,
            details: None,
        }
    }

    pub fn invalid(message: impl std::fmt::Display) -> Self {
        Self::new("invalid_params", message.to_string())
    }
}

impl From<Failure> for Fault {
    fn from(failure: Failure) -> Self {
        let code = if failure.conflicts.is_empty() {
            "rejected"
        } else {
            "conflict"
        };
        Self {
            code: code.into(),
            message: failure.message,
            revision: Some(failure.revision),
            conflicts: failure.conflicts.into_iter().map(Clash::from).collect(),
            conflicts_omitted: 0,
            details: None,
        }
    }
}

pub fn encode(value: &impl Serialize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(value).expect("frames contain only JSON-safe values");
    bytes.push(b'\n');
    bytes
}

/// Reads one line. Returns `None` at a clean end of stream.
pub async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    line: &mut Vec<u8>,
) -> io::Result<Option<()>> {
    line.clear();
    let count = reader
        .take(MAX_FRAME as u64 + 1)
        .read_until(b'\n', line)
        .await?;
    if count == 0 {
        return Ok(None);
    }
    if count > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message is larger than 64 MiB",
        ));
    }
    if line.last() != Some(&b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(()))
}
