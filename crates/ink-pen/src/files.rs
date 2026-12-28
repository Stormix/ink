use base64::{Engine, engine::general_purpose::STANDARD};
use ink_model::Asset;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_IMAGE: u64 = 64 * 1024 * 1024;

pub fn load_shader(base: Option<&Path>, url: &str) -> Result<String, String> {
    let relative = Path::new(url);
    let glsl = |path: &Path| {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("glsl"))
    };
    if !glsl(relative)
        || url.contains(':')
        || relative.has_root()
        || relative
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err("Only relative GLSL files can be loaded".into());
    }
    let base = base.ok_or("Shader folder is unknown")?;
    let base = if base.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base
    };
    let missing = |_| "Linked GLSL file is missing".to_string();
    let root = base.canonicalize().map_err(missing)?;
    let path = root
        .join(relative)
        .canonicalize()
        .or_else(|err| {
            let Some(decoded) =
                unescape(url).filter(|s| !s.contains(':') && !Path::new(s).has_root())
            else {
                return Err(err);
            };
            root.join(decoded).canonicalize()
        })
        .map_err(missing)?;
    if !path.starts_with(&root) || !glsl(&path) || !path.is_file() {
        return Err("Shader must be a GLSL file inside the design folder".into());
    }
    let mut source = String::new();
    File::open(path)
        .map_err(missing)?
        .take(ink_model::MAX_SHADER_BYTES as u64 + 1)
        .read_to_string(&mut source)
        .map_err(|_| "Cannot read shader as UTF-8")?;
    if source.len() > ink_model::MAX_SHADER_BYTES {
        return Err("Shader source exceeds 64 KiB".into());
    }
    Ok(source)
}

/// The largest Pen script that Ink keeps with a frame.
const MAX_SCRIPT: usize = 256 * 1024;

/// Reads the JavaScript of a Pen script layer from the document's folder.
pub fn load_script(base: Option<&Path>, url: &str) -> Result<String, String> {
    let outside = "Ink reads .js scripts in the folder of the file only";
    let relative = Path::new(url);
    let is_script = |path: &Path| {
        let extension = path.extension();
        extension.is_some_and(|extension| extension.eq_ignore_ascii_case("js"))
    };
    let inside = relative.components().all(|part| {
        matches!(
            part,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    });
    if url.is_empty() {
        return Err("The layer names no script file".into());
    }
    if url.contains(':') || !inside || !is_script(relative) {
        return Err(outside.into());
    }
    let base = base.ok_or("The folder of the file is unknown")?;
    let base = if base.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base
    };
    let missing = |_| "The script file is missing".to_owned();
    let root = base.canonicalize().map_err(missing)?;
    let path = root.join(relative).canonicalize().map_err(missing)?;
    if !path.starts_with(&root) || !is_script(&path) || !path.is_file() {
        return Err(outside.into());
    }
    if fs::metadata(&path).map_err(missing)?.len() > MAX_SCRIPT as u64 {
        return Err("The script is larger than 256 KiB".into());
    }
    fs::read_to_string(&path).map_err(|_| "The script is not UTF-8 text".into())
}

pub fn mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[255, 216, 255]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        ink_model::video_mime(bytes)
    }
}

/// Loads an image that lives in the document's folder. Nothing outside it is read.
pub fn load_image(base: Option<&Path>, url: &str) -> Result<Asset, String> {
    let decoded = match unescape(url) {
        Some(decoded) if !url.starts_with("data:") => decoded,
        _ => return read_image(base, url),
    };
    // An address may escape the spaces in a file name, and a file name may hold a percent sign.
    read_image(base, url).or_else(|error| read_image(base, &decoded).map_err(|_| error))
}

fn unescape(url: &str) -> Option<String> {
    let (first, rest) = url.split_once('%')?;
    let mut out = first.as_bytes().to_vec();
    for part in rest.split('%') {
        out.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        out.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(out).ok()
}

fn read_image(base: Option<&Path>, url: &str) -> Result<Asset, String> {
    let bytes = if let Some(data) = url.strip_prefix("data:") {
        let (kind, data) = data
            .split_once(',')
            .ok_or("Image has an invalid data URL")?;
        if !kind.ends_with(";base64") {
            return Err("Image data URL is not base64".into());
        }
        STANDARD
            .decode(data)
            .map_err(|_| "Image has an invalid data URL")?
    } else if url.contains("://") || url.starts_with("pencil:") {
        return Err("Images on the web are not downloaded".into());
    } else {
        let base = base.ok_or("Image folder is unknown")?;
        let base = if base.as_os_str().is_empty() {
            Path::new(".")
        } else {
            base
        };
        if url.contains(':') || Path::new(url).has_root() {
            return Err("Only image paths relative to the file are read".into());
        }
        let missing = |_| "The image file is missing".to_owned();
        let root = base.canonicalize().map_err(missing)?;
        let path = root.join(url).canonicalize().map_err(missing)?;
        if !path.starts_with(&root) {
            return Err("The image is outside the folder of the file and was not read".into());
        }
        if !path.is_file()
            || path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pen"))
        {
            return Err("The image is not a file that Ink may read".into());
        }
        if fs::metadata(&path).map_err(missing)?.len() > MAX_IMAGE {
            return Err("The image is larger than 64 MB".into());
        }
        fs::read(&path).map_err(missing)?
    };
    let mime = mime(&bytes).ok_or("The file is not a PNG, JPEG or WebP image or a video Ink knows")?;
    Ok(Asset {
        mime: mime.into(),
        data: bytes.into(),
    })
}

fn file_name(id: &str, asset: &Asset) -> String {
    let extension = match asset.mime.as_str() {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "text/x-glsl" => "glsl",
        "text/javascript" => "js",
        _ => "png",
    };
    // Escaping keeps distinct ids distinct and safe as Windows file names.
    let mut name = String::from("image-");
    for byte in id.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' {
            name.push(byte as char);
        } else {
            name.push_str(&format!("_{byte:02x}"));
        }
    }
    if name.len() > 100 {
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        name = format!("image-long-{:016x}", hasher.finish());
    }
    format!("{name}.{extension}")
}

pub fn asset_url(folder: &str, id: &str, asset: &Asset) -> String {
    format!("./{folder}/{}", file_name(id, asset))
}

/// Removes only files this export created, unless the export finished.
struct Cleanup {
    files: Vec<PathBuf>,
    folder: Option<PathBuf>,
}

impl Cleanup {
    fn keep(mut self) {
        self.files.clear();
        self.folder = None;
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
        if let Some(folder) = &self.folder {
            let _ = fs::remove_dir(folder);
        }
    }
}

fn create(path: &Path, bytes: &[u8], cleanup: &mut Cleanup) -> Result<(), String> {
    let fail = |error| format!("Cannot create {}: {error}", path.display());
    let mut file: File = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(fail)?;
    cleanup.files.push(path.to_owned());
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(fail)
}

fn write_images(
    folder: &Path,
    assets: &BTreeMap<String, Asset>,
    cleanup: &mut Cleanup,
) -> Result<(), String> {
    if assets.is_empty() {
        return Ok(());
    }
    fs::create_dir(folder)
        .map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    cleanup.folder = Some(folder.to_owned());
    for (id, asset) in assets {
        create(&folder.join(file_name(id, asset)), &asset.data, cleanup)?;
    }
    Ok(())
}

pub fn write_fresh(
    path: &Path,
    bytes: &[u8],
    folder: &str,
    assets: &BTreeMap<String, Asset>,
) -> Result<(), String> {
    if path.symlink_metadata().is_ok() {
        return Err(format!(
            "{} already exists. Choose a new file name.",
            path.display()
        ));
    }
    let mut cleanup = Cleanup {
        files: vec![],
        folder: None,
    };
    write_images(&path.with_file_name(folder), assets, &mut cleanup)?;
    let staged = path.with_file_name(format!(".{}.tmp", Uuid::new_v4()));
    create(&staged, bytes, &mut cleanup)?;
    // A hard link appears complete and fails when the name is taken. FAT volumes lack links.
    if fs::hard_link(&staged, path).is_err() {
        create(path, bytes, &mut cleanup)?;
    }
    let _ = fs::remove_file(&staged);
    cleanup.keep();
    Ok(())
}

/// A folder for images that does not exist yet, named after the file.
pub fn fresh_folder(path: &Path, stem: &str) -> String {
    let taken = |name: &str| path.with_file_name(name).symlink_metadata().is_ok();
    let first = format!("{stem}-assets");
    std::iter::once(first.clone())
        .chain((2..1000).map(|count| format!("{first}-{count}")))
        .find(|name| !taken(name))
        .unwrap_or(first)
}

/// The path itself, or one with a number when a file has that name.
pub fn fresh_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    std::iter::once(path.to_owned())
        .chain((2..1000).map(|count| path.with_file_name(format!("{stem} {count}.{extension}"))))
        .find(|path| path.symlink_metadata().is_err())
        .unwrap_or_else(|| path.to_owned())
}

/// Images written for a bridge transfer. Dropping it without `keep` removes them.
pub struct Images(Cleanup);

impl Images {
    pub fn write(folder: &Path, assets: &BTreeMap<String, Asset>) -> Result<Self, String> {
        let mut cleanup = Cleanup {
            files: vec![],
            folder: None,
        };
        write_images(folder, assets, &mut cleanup)?;
        Ok(Self(cleanup))
    }

    pub fn keep(self) {
        self.0.keep();
    }
}
