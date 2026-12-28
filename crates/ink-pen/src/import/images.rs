//! The images of an imported design, and stand-ins for the ones that could not be read.

use crate::files;
use ink_model::{Asset, Link, is_video_mime};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

const PLACEHOLDER: &[u8] = include_bytes!("placeholder.png");
/// Ink refuses documents with more, so later images become placeholders.
const MAX_BYTES: usize = 120 * 1024 * 1024;

/// Whether an image only stands in for one that was never loaded.
pub fn is_placeholder(asset: &Asset) -> bool {
    *asset.data == *PLACEHOLDER
}

/// The asset that holds the poster of an imported video. It starts as a placeholder when the file
/// names none, since reading a frame needs the system's decoders.
pub fn poster_id(video: &str) -> String {
    format!("{video}-poster")
}

#[derive(Clone)]
pub struct Loaded {
    pub asset: String,
    /// Where the real image is, when a placeholder was used.
    pub link: Option<Link>,
    pub problem: Option<String>,
}

/// Loads each image once.
pub struct Images<'a> {
    base: Option<&'a Path>,
    pub assets: BTreeMap<String, Asset>,
    known: HashMap<String, Result<Loaded, String>>,
    shaders: HashMap<String, Result<Arc<str>, String>>,
    scripts: HashMap<String, Result<String, String>>,
    placements: HashMap<String, usize>,
    source_bytes: usize,
    bytes: usize,
}

impl<'a> Images<'a> {
    pub fn new(base: Option<&'a Path>, roots: &[Value]) -> Self {
        // Instance comparison converts the same layer many times. Charge each
        // authored placement once, independently of how often it is resolved.
        let mut placements = HashMap::new();
        let mut pending: Vec<_> = roots.iter().collect();
        while let Some(value) = pending.pop() {
            match value {
                Value::Object(object) => {
                    if object.get("type").and_then(Value::as_str) == Some("shader")
                        && let Some(url) = object.get("url").and_then(Value::as_str)
                    {
                        *placements.entry(url.to_owned()).or_default() += 1;
                    }
                    pending.extend(object.values());
                }
                Value::Array(values) => pending.extend(values),
                _ => {}
            }
        }
        Self {
            base,
            assets: BTreeMap::new(),
            known: HashMap::new(),
            shaders: HashMap::new(),
            scripts: HashMap::new(),
            placements,
            source_bytes: 0,
            bytes: 0,
        }
    }

    pub fn shader(&mut self, url: &str) -> Result<Arc<str>, String> {
        const LIMIT: usize = 8 * 1024 * 1024;
        if let Some(result) = self.shaders.get(url) {
            return result.clone();
        }
        if self.shaders.len() >= 1024 {
            return Err("The design exceeds the linked shader limit".into());
        }
        let result = files::load_shader(self.base, url).and_then(|code| {
            let count = self.placements.get(url).copied().unwrap_or(1);
            let bytes = code.len().saturating_mul(count);
            if bytes > LIMIT - self.source_bytes {
                return Err("The design exceeds 8 MiB of linked shaders".into());
            }
            self.source_bytes += bytes;
            Ok(Arc::from(code))
        });
        self.shaders.insert(url.to_owned(), result.clone());
        result
    }

    /// The source of a Pen script, read once however often its layer is resolved.
    pub fn script(&mut self, url: &str) -> Result<String, String> {
        if let Some(result) = self.scripts.get(url) {
            return result.clone();
        }
        let result = if self.scripts.len() >= 256 {
            Err("The design has more than 256 scripts".to_owned())
        } else {
            files::load_script(self.base, url)
        };
        self.scripts.insert(url.to_owned(), result.clone());
        result
    }

    /// An image, or a placeholder with a link to it. Fails when there is nothing to link to.
    pub fn load(&mut self, url: &str) -> Result<Loaded, String> {
        if let Some(known) = self.known.get(url) {
            return known.clone();
        }
        let read = files::load_image(self.base, url).and_then(|asset| {
            if self.bytes + asset.data.len() > MAX_BYTES {
                return Err("The design holds more than 120 MB of images".into());
            }
            Ok(asset)
        });
        let result = match read {
            Ok(asset) => Ok(self.keep(asset, None, None)),
            Err(problem) => match link(url) {
                Some(link) => {
                    let asset = Asset {
                        mime: "image/png".into(),
                        data: PLACEHOLDER.into(),
                    };
                    Ok(self.keep(asset, Some(link), Some(problem)))
                }
                None => Err(problem),
            },
        };
        self.known.insert(url.to_owned(), result.clone());
        result
    }

    pub fn is_video(&self, id: &str) -> bool {
        let asset = self.assets.get(id);
        asset.is_some_and(|asset| is_video_mime(&asset.mime))
    }

    /// Reserves the poster of a video for whoever can decode it.
    pub fn stand_in(&mut self, video: &str) -> String {
        let id = poster_id(video);
        self.assets.entry(id.clone()).or_insert_with(|| Asset {
            mime: "image/png".into(),
            data: PLACEHOLDER.into(),
        });
        id
    }

    /// Every address has an asset of its own, because loading a link swaps the asset it is on.
    fn keep(&mut self, asset: Asset, link: Option<Link>, problem: Option<String>) -> Loaded {
        self.bytes += asset.data.len();
        let id = format!("image-{}", self.assets.len() + 1);
        self.assets.insert(id.clone(), asset);
        Loaded {
            asset: id,
            link,
            problem,
        }
    }
}

fn link(url: &str) -> Option<Link> {
    let web = Link::Web { url: url.into() };
    let file = Link::File {
        path: url.replace('\\', "/"),
    };
    [web, file].into_iter().find(|link| link.validate().is_ok())
}
