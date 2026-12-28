//! The images of an imported design, and stand-ins for the ones that could not be read.

use crate::files;
use ink_model::{Asset, Link};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const PLACEHOLDER: &[u8] = include_bytes!("placeholder.png");
/// Ink refuses documents with more, so later images become placeholders.
const MAX_BYTES: usize = 120 * 1024 * 1024;

/// Whether an image only stands in for one that was never loaded.
pub fn is_placeholder(asset: &Asset) -> bool {
    *asset.data == *PLACEHOLDER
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
    scripts: HashMap<String, Result<String, String>>,
    bytes: usize,
}

impl<'a> Images<'a> {
    pub fn new(base: Option<&'a Path>) -> Self {
        Self {
            base,
            assets: BTreeMap::new(),
            known: HashMap::new(),
            scripts: HashMap::new(),
            bytes: 0,
        }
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
