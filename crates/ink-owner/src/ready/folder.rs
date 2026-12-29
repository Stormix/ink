//! The developer folder contains just the frozen selection and its allowed media.
//! Neither document IDs nor manifest values name files on disk.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use ink_model::Document;
use ink_review::handoff::Target;
use ink_scene::screenshot::Shot;
use serde::{Deserialize, Serialize};

use super::{
    Entry, MAX_REFERENCE,
    storage::{Blob, Pending, read},
};
use crate::storage::write_own;

const MAX_TARGET: u64 = 32 << 20;
const MAX_MEDIA: u64 = 128 << 20;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct AssetFile {
    id: String,
    mime: String,
    data: Blob,
}

fn extension(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        _ => return None,
    })
}

pub(super) fn freeze(
    target: &Target,
    document: &Document,
    files: &mut Pending,
) -> Result<Vec<AssetFile>> {
    let mut assets = Vec::new();
    for id in target.content.assets().collect::<BTreeSet<_>>() {
        let Some(asset) = document.assets.get(id) else {
            continue;
        };
        if extension(&asset.mime).is_some() {
            assets.push(AssetFile {
                id: id.into(),
                mime: asset.mime.clone(),
                data: files.write(&asset.data, MAX_MEDIA)?,
            });
        }
    }
    Ok(assets)
}

pub(super) fn export(entry: &Entry, root: Option<&Path>, folder: &Path) -> Result<()> {
    ensure!(
        !folder.try_exists()?,
        "Choose a new folder for the handoff."
    );
    let parent = folder
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::Builder::new()
        .prefix(".ink-")
        .tempdir_in(parent)?;
    let dir = stage.path();
    let target = serde_json::to_vec_pretty(&entry.target)?;
    ensure!(
        target.len() as u64 <= MAX_TARGET,
        "The handoff exceeds 32 MiB. Choose a smaller frame."
    );
    write_own(&dir.join("handoff.json"), &target)?;
    write_own(
        &dir.join("reference.png"),
        &entry.reference.read(root, MAX_REFERENCE)?,
    )?;
    let mut assets = BTreeMap::new();
    let mut remaining = MAX_MEDIA;
    let allowed: BTreeSet<_> = entry.target.content.assets().collect();
    for (number, asset) in entry.assets.iter().enumerate() {
        ensure!(
            allowed.contains(asset.id.as_str()),
            "The asset is outside this handoff. Mark the frame ready again."
        );
        let ext =
            extension(&asset.mime).context("The saved handoff contains unsupported media.")?;
        let name = format!("asset-{number}.{ext}");
        let bytes = asset.data.read(root, remaining)?;
        remaining -= bytes.len() as u64;
        write_own(&dir.join(&name), &bytes)?;
        assets.insert(&asset.id, name);
    }
    write_own(
        &dir.join("assets.json"),
        &serde_json::to_vec_pretty(&assets)?,
    )?;
    fs::rename(dir, folder).context("Choose a new folder for the handoff.")?;
    let _ = stage.keep();
    Ok(())
}

pub fn read_folder(folder: &Path) -> Result<(Target, Vec<u8>)> {
    let manifest = read(&folder.join("handoff.json"), MAX_TARGET)
        .context("Choose a handoff folder containing handoff.json.")?;
    let target: Target =
        serde_json::from_slice(&manifest).context("Ink couldn’t read handoff.json.")?;
    target.validate().map_err(anyhow::Error::msg)?;
    let png = read(&folder.join("reference.png"), MAX_REFERENCE)
        .context("Choose the folder with the original reference.png.")?;
    ensure!(
        png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "The reference must be a PNG."
    );
    let image = Shot::read(&png).map_err(anyhow::Error::msg)?;
    ensure!(
        image.width == target.reference.width && image.height == target.reference.height,
        "The reference size differs from the handoff. Choose the original reference.png."
    );
    Ok((target, png))
}
