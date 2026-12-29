//! What a file from disk becomes in a message.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use ink_model::{Document, Fill};
use ink_provider::Picture;

use super::sources;
use crate::{
    files,
    settings::{t, tf},
    typography,
};

const LARGEST: u64 = 100 * 1024 * 1024;
/// The longest side of the picture of an SVG.
const DRAWN: f32 = 1024.;
/// Formats that macOS turns into PNG.
const SYSTEM: &[&str] = &["heic", "heif", "avif", "tif", "tiff", "psd", "icns"];
/// Documents that open in Ink instead.
const DESIGNS: &[&str] = &["ink", "fig", "pen"];

/// An SVG has both.
pub(super) struct Contents {
    pub picture: Option<Arc<[u8]>>,
    pub source: Option<Arc<str>>,
}

impl Contents {
    pub fn picture(data: impl Into<Arc<[u8]>>) -> Self {
        Self {
            picture: Some(data.into()),
            source: None,
        }
    }
}

/// Whether the picture of this file is no longer in the format of its name.
pub(super) fn is_converted(ending: &str) -> bool {
    SYSTEM.contains(&ending) || ["svg", "gif", "bmp", "ico"].contains(&ending)
}

/// Blocking.
pub(super) fn read(path: &Path) -> Result<Contents, String> {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = name.to_string_lossy();
    let kind = files::extension(path);
    if path.is_dir() {
        return Err(t("Add the files in the folder instead").into());
    }
    if DESIGNS.contains(&kind.as_str()) || files::is_video(path) || typography::is_font(path) {
        return Err(tf("Drop {0} on the canvas instead", &[&name]));
    }
    if files::is_image(path) {
        return files::read_image(path).map(Contents::picture);
    }
    let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !about.is_file() || about.len() > LARGEST {
        return Err(t("Choose a file up to 100 MB").into());
    }
    let system = SYSTEM.contains(&kind.as_str());
    if system && cfg!(target_os = "macos") {
        return convert(path).map(Contents::picture);
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let Some(source) = sources::read(&bytes).filter(|_| !system) else {
        if let Some(png) = Picture::to_png(&bytes) {
            return png
                .map(Contents::picture)
                .map_err(|error| error.to_string());
        }
        return Err(match kind.as_str() {
            _ if system => tf("Save {0} as a PNG first", &[&name]),
            "pdf" => t("Chat can’t read PDF files. Save the pages you need as PNG").into(),
            _ => tf("Chat can’t read {0}", &[&name]),
        });
    };
    let picture = (kind == "svg")
        .then(|| draw(&String::from_utf8_lossy(&bytes)).ok())
        .flatten();
    Ok(Contents {
        picture: picture.map(Into::into),
        source: Some(source.into()),
    })
}

/// A picture of an SVG on a plain background that its colors stand out from.
fn draw(markup: &str) -> Result<Vec<u8>, String> {
    // Without a folder it can't load other files.
    let (mut document, _) = ink_pen::svg::import(markup, "SVG", None)?;
    let root = document.roots.first().cloned().unwrap_or_default();
    let light = is_light(&document, &root)?;
    if let Some(node) = document.nodes.get_mut(&root) {
        let color = if light { "#1B1B1F" } else { "#FFFFFF" };
        node.fill = Some(Fill::Solid {
            color: color.into(),
        });
    }
    let scene = ink_scene::resolve(&document);
    let size = scene.items.first().map(|item| item.bounds);
    let size = size.ok_or("The SVG is empty")?;
    let scale = DRAWN / size.width.max(size.height).max(1.);
    ink_scene::png(&document, &scene, Some(&root), scale)
}

/// Whether what shows of a drawing would disappear on white.
fn is_light(document: &Document, root: &str) -> Result<bool, String> {
    let scene = ink_scene::resolve(document);
    let small = ink_scene::thumbnail(&scene, root, [64., 64.], 1.)?;
    let (mut light, mut shown) = (0., 0.);
    for pixel in small.rgba.chunks_exact(4) {
        let [r, g, b, a] = [0, 1, 2, 3].map(|at| f32::from(pixel[at]) / 255.);
        light += (0.2126 * r + 0.7152 * g + 0.0722 * b) * a;
        shown += a;
    }
    Ok(shown > 0. && light / shown > 0.75)
}

/// Lets macOS read a format that Ink can't.
fn convert(path: &Path) -> Result<Vec<u8>, String> {
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).ok();
        }
    }
    let name = format!("ink-chat-{}.png", uuid::Uuid::new_v4().simple());
    let out = Scratch(std::env::temp_dir().join(name));
    let done = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "png"])
        .arg(path)
        .arg("--out")
        .arg(&out.0)
        .output()
        .map_err(|error| error.to_string())?;
    // It can report success without writing anything.
    std::fs::read(&out.0)
        .ok()
        .filter(|_| done.status.success())
        .ok_or_else(|| t("The image is damaged").into())
}
