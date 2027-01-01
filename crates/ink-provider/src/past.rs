use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use uuid::Uuid;

use crate::{Driver, Kind, Provider};

/// A conversation that the same program can continue, with everything said in it.
#[derive(Clone)]
pub struct Past {
    provider: Provider,
    project: Option<PathBuf>,
    scratch: Arc<Scratch>,
    pub(super) id: Option<Uuid>,
    /// What the user allowed for the rest of the conversation.
    pub(super) allowed: HashSet<Kind>,
}

/// Files of one conversation alone. They go away with it.
struct Scratch(PathBuf);

impl Drop for Scratch {
    /// Windows keeps the folder while a program that is being stopped still works in it, and the
    /// editor can't wait for that.
    fn drop(&mut self) {
        let folder = std::mem::take(&mut self.0);
        let remove = move || {
            for _ in 0..20 {
                if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        };
        let _ = std::thread::Builder::new().spawn(remove);
    }
}

impl Past {
    pub(super) fn new(provider: Provider, project: Option<PathBuf>) -> Result<Self> {
        Ok(Self {
            provider,
            project,
            scratch: Arc::new(Scratch(
                tempfile::Builder::new()
                    .prefix("ink-chat-")
                    .tempdir()?
                    .keep(),
            )),
            id: None,
            allowed: HashSet::new(),
        })
    }

    /// Whether `provider` is the program that had this conversation. Its model can differ.
    pub fn fits(&self, provider: &Provider) -> bool {
        self.provider.same_connection(provider)
    }

    pub(super) fn started(&self) -> bool {
        self.id.is_some() && matches!(self.provider.driver, Driver::Claude | Driver::Codex)
    }

    pub(super) fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    pub(super) fn scratch(&self) -> &Path {
        &self.scratch.0
    }
}
