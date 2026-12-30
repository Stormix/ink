//! Private, opt-in downloads. No shell, package manager or setup script runs here.
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};

use super::catalog::Agent;

// From https://downloads.claude.ai/claude-code-releases/2.1.352/manifest.json.
pub const VERSION: &str = "2.1.352";

#[derive(Clone)]
pub struct Package {
    path: PathBuf,
    url: String,
    bytes: u64,
    checksum: &'static str,
}

pub fn package(agent: &Agent, root: &Path) -> Option<Package> {
    if agent.command != "claude" || !root.is_absolute() {
        return None;
    }
    let (platform, binary, bytes, checksum) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => (
            "win32-x64",
            "claude.exe",
            321_807_008,
            "4302cbd6697cfa9e0d91c268092968c0b1b0b4e4a3865000d87e0d8c8381a7e7",
        ),
        ("macos", "aarch64") => (
            "darwin-arm64",
            "claude",
            332_306_800,
            "366bea1a9845844a54b928f99fb746a1c1924c3eaceac684b9f601e7a65d5148",
        ),
        _ => return None,
    };
    Some(Package {
        path: root.join(format!("claude-{VERSION}")).join(binary),
        url: format!(
            "https://downloads.claude.ai/claude-code-releases/{VERSION}/{platform}/{binary}"
        ),
        bytes,
        checksum,
    })
}

impl Package {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn megabytes(&self) -> u64 {
        self.bytes.div_ceil(1_000_000)
    }

    fn directory(&self) -> &Path {
        self.path.parent().unwrap()
    }

    fn verify(&self, mut file: fs::File) -> Result<()> {
        ensure!(file.metadata()?.len() == self.bytes, "Unexpected file size");
        let mut digest = Sha256::new();
        let mut buffer = [0; 65536];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
        }
        ensure!(
            format!("{:x}", digest.finalize()) == self.checksum,
            "Unexpected SHA-256"
        );
        Ok(())
    }

    pub fn verified_path(&self) -> Option<PathBuf> {
        if !self.directory().symlink_metadata().ok()?.is_dir()
            || !self.path.symlink_metadata().ok()?.is_file()
        {
            return None;
        }
        self.verify(fs::File::open(&self.path).ok()?).ok()?;
        super::launcher(&self.path)
    }

    pub fn install(&self) -> Result<()> {
        fs::create_dir_all(self.directory())?;
        ensure!(
            self.directory().symlink_metadata()?.is_dir(),
            "Invalid install directory"
        );
        ensure!(!self.path.try_exists()?, "File already exists");
        let mut file = tempfile::NamedTempFile::new_in(self.directory())?;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(self.download(file.as_file_mut()))?;
        file.as_file().sync_all()?;
        self.verify(file.reopen()?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        file.persist_noclobber(&self.path)?;
        Ok(())
    }

    async fn download(&self, file: &mut fs::File) -> Result<()> {
        let mut response = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(600))
            .build()?
            .get(&self.url)
            .send()
            .await?;
        ensure!(
            response.status() == reqwest::StatusCode::OK,
            "Download failed"
        );
        let mut received = 0;
        while let Some(chunk) = response.chunk().await? {
            received += chunk.len() as u64;
            ensure!(received <= self.bytes, "Unexpected download size");
            file.write_all(&chunk)?;
        }
        Ok(())
    }

    pub fn remove(&self) -> Result<()> {
        ensure!(self.verified_path().is_some(), "Private copy has changed");
        fs::remove_file(&self.path)?;
        Ok(())
    }
}
