//! Screenshots of running apps in the one folder the user shared for them.

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::compare::{MAX_BYTES, too_large};
use crate::wire::Fault;

pub struct Screenshots(Option<PathBuf>);

impl Screenshots {
    pub fn new(folder: Option<&Path>) -> Result<Self> {
        let Some(folder) = folder else {
            return Ok(Self(None));
        };
        let path = folder
            .canonicalize()
            .with_context(|| format!("{} is not available", folder.display()))?;
        ensure!(path.is_dir(), "{} is not a folder", folder.display());
        Ok(Self(Some(path)))
    }

    /// A picture directly in the folder, as base64. Links that lead out of it are refused.
    pub fn read(&self, name: &str) -> Result<String, Fault> {
        let Some(folder) = &self.0 else {
            return Err(Fault::new(
                "not_allowed",
                "no screenshot folder is shared with this harness; run ink-cli with .compare instead, or ask the user to add --screenshots DIR to the ink-mcp command",
            ));
        };
        let is_plain = !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "..";
        let is_picture = Path::new(name).extension().is_some_and(|ending| {
            let ending = ending.to_string_lossy().to_lowercase();
            matches!(ending.as_str(), "png" | "jpg" | "jpeg" | "webp")
        });
        if !is_plain || !is_picture {
            return Err(Fault::invalid(
                "file must be the name of a .png, .jpg or .webp file directly in the shared screenshot folder",
            ));
        }
        let missing = || {
            Fault::new(
                "not_found",
                format!("'{name}' is not in the shared screenshot folder"),
            )
        };
        let path = folder.join(name).canonicalize().map_err(|_| missing())?;
        if path.parent() != Some(folder.as_path()) || !path.is_file() {
            return Err(missing());
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| Fault::new("unreadable", format!("'{name}' could not be read")))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(too_large());
        }
        Ok(STANDARD.encode(bytes))
    }
}
