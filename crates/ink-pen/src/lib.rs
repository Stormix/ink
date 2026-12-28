//! Interchange with Pen, Figma and SVG.
//!
//! Ink reads the published Pen JSON format with comments, and nothing else that a `.pen` file may
//! hold. The optional bridge talks to Pen's local MCP server.

pub mod bridge;
mod export;
pub mod figma;
mod files;
pub mod fonts;
mod icons;
mod import;
mod jsonc;
mod paint;
mod patch;
mod place;
mod report;
mod shader_variables;
mod source;
mod stack;
pub mod svg;

pub use import::{is_placeholder, poster_id};
use ink_model::Document;
use std::path::Path;

/// The published schema that Ink writes.
pub const SCHEMA: &str = "2.28";
/// The schema of the Pen version that the bridge was made for, 2.0.6.
pub const BRIDGE_SCHEMA: &str = "2.28";

const MAX_FILE: u64 = 256 * 1024 * 1024;

/// Reads a `.pen`, `.json`, `.svg` or `.fig` file as a new document. The strings describe
/// everything Ink could not keep.
///
/// A Figma file with several pages is refused here. Use `figma::File` to choose from them.
pub fn import(path: &Path) -> Result<(Document, Vec<String>), String> {
    let name = path
        .file_stem()
        .map_or("Untitled".into(), |stem| stem.to_string_lossy());
    let kind = extension(path);
    if kind == "fig" {
        let file = figma::File::open(path)?;
        let pages = file.pages()?;
        let [page] = pages.as_slice() else {
            return Err("This Figma file has several pages. Open it in Ink to choose".into());
        };
        return file.import(&[page.index], &name);
    }
    if !matches!(kind.as_str(), "pen" | "json" | "svg") {
        return Err("Ink imports .fig, .svg, .pen and Pen schema .json files".into());
    }
    let failed = |error| format!("Cannot read {}: {error}", path.display());
    let size = std::fs::metadata(path).map_err(failed)?.len();
    if size > MAX_FILE {
        return Err(format!("{} is larger than 256 MB", path.display()));
    }
    let bytes = std::fs::read(path).map_err(failed)?;
    if kind == "svg" {
        let text = String::from_utf8(bytes).map_err(|_| "The SVG is not UTF-8 text")?;
        return svg::import(&text, &name, path.parent());
    }
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    read(&bytes, &name, path.parent(), file.to_lowercase().ends_with(".lib.pen"))
}

/// Reads the contents of a Pen file. `base` is the folder that images, scripts and linked
/// libraries may come from.
pub fn read_pen(
    bytes: &[u8],
    name: &str,
    base: Option<&Path>,
) -> Result<(Document, Vec<String>), String> {
    read(bytes, name, base, false)
}

fn read(
    bytes: &[u8],
    name: &str,
    base: Option<&Path>,
    is_library: bool,
) -> Result<(Document, Vec<String>), String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err("The file is empty".into());
    }
    let text = std::str::from_utf8(bytes)
        .ok()
        .map(|text| text.trim_start_matches('\u{feff}'))
        .filter(|text| matches!(text.trim_start().chars().next(), Some('{' | '/')))
        .ok_or(
            "Ink reads the JSON format that Pen publishes, and this file holds something else. It \
             may be encrypted or damaged. Nothing was changed",
        )?;
    let value = serde_json::from_str(&jsonc::strip(text))
        .map_err(|error| format!("The Pen file is not valid JSON: {error}"))?;
    import::document(value, name, base, is_library)
}

/// Lists what an export would lose or change, without writing anything.
pub fn preflight(document: &Document) -> Vec<String> {
    match export::document(document, export::Target::File, |id, _| format!("./{id}")) {
        Ok(output) => output.reports,
        Err(error) => vec![format!("Cannot export: {error}")],
    }
}

/// Writes a new `.pen` or schema `.json` file, with images in a new folder beside it. Existing
/// files are kept.
pub fn export(document: &Document, path: &Path) -> Result<Vec<String>, String> {
    if !matches!(extension(path).as_str(), "pen" | "json") {
        return Err("Save for Pen as a .pen or .json file".into());
    }
    let stem = path
        .file_stem()
        .ok_or("The export needs a file name")?
        .to_string_lossy();
    let folder = files::fresh_folder(path, &stem);
    let mut output = export::document(document, export::Target::File, |id, asset| {
        files::asset_url(&folder, id, asset)
    })?;
    let text = serde_json::to_string_pretty(&output.value).map_err(|error| error.to_string())?;
    files::write_fresh(path, text.as_bytes(), &folder, &output.assets)?;
    if !output.assets.is_empty() {
        output.reports.push(format!(
            "The assets are in {folder}. Keep that folder beside the file"
        ));
    }
    Ok(output.reports)
}

/// A name in the same folder that no file has, for offering another choice after `export` refused
/// one. It only looks, so the name can still be taken by the time it is used.
pub fn unused_name(path: &Path) -> std::path::PathBuf {
    files::fresh_name(path)
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|value| value.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}
