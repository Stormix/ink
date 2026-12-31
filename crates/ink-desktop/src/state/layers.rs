//! Layer tree state shared by the editor, search and drag handlers.

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::{Arc, Weak},
};

use ink_model::Document;
use rune::{Image, ImageCache, ImageLimits, SurfaceFit, TextEdit};

use super::Ink;

/// A layer dragged in the tree.
pub struct Layer(pub String);
/// A component dragged onto the canvas.
pub struct Component(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Above,
    Inside,
    Below,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drop {
    pub id: String,
    pub place: Place,
}

/// A search of the layer tree.
#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub edit: TextEdit,
    /// The match last stepped to.
    pub at: Option<String>,
    pub cache: RefCell<Option<Found>>,
}

/// The matches for one query in one version of the document, in the order rows are listed.
#[derive(Clone)]
pub struct Found {
    pub query: String,
    pub document: Arc<Document>,
    pub order: Rc<Vec<String>>,
    pub hits: Rc<HashMap<String, Hit>>,
}

pub enum Hit {
    /// Where in the name.
    Name(Range<usize>),
    /// The part of the layer’s text around the match.
    Text(String),
    Id,
}

pub struct Line {
    pub id: String,
    pub depth: usize,
    pub open: Option<bool>,
}

/// What the layer list remembers between frames.
#[derive(Default)]
pub struct Listed {
    images: OnceCell<ImageCache>,
    thumbnails: RefCell<Thumbnails>,
    pub focused: Option<String>,
    /// The rows last listed. A large page has too many to list again each time the window changes.
    pub rows: RefCell<Option<Rows>>,
    /// The tab and selection the list last scrolled to. `None` asks for it again.
    pub followed: Option<(u64, Vec<String>)>,
    /// The closed layer a dragged one rests on, and when it opens.
    pub resting: Option<(String, f64)>,
    /// The part of the context menu that is open.
    pub submenu: Option<&'static str>,
    pub quick_action: Option<&'static str>,
    pub question: TextEdit,
    /// First visible sibling and pointer height while ordering layers in the menu.
    pub pile_drag: Option<(usize, f32)>,
}

#[derive(Default)]
struct Thumbnails {
    document: Weak<Document>,
    scale: f32,
    images: HashMap<String, Image>,
}

impl Ink {
    pub fn layer_thumbnail(&self, id: &str) -> Option<Image> {
        let asset = self.full.assets.get(id)?;
        if !asset.mime.starts_with("image/") {
            return None;
        }
        let list = &self.ext.settings.listed;
        let mut cache = list.thumbnails.borrow_mut();
        let scale = self.view.density.clamp(1., 4.);
        // Rune hashes the encoded bytes on every load. Reuse the handle while panning and hovering.
        if !std::ptr::eq(cache.document.as_ptr(), Arc::as_ptr(&self.full)) || cache.scale != scale {
            cache.images.clear();
            cache.document = Arc::downgrade(&self.full);
            cache.scale = scale;
        }
        if let Some(image) = cache.images.get(id) {
            return Some(image.clone());
        }
        let images = list.images.get_or_init(|| {
            let link = self.link.clone();
            ImageCache::new(Arc::new(move || link.wake()))
                .with_default_limits(ImageLimits::new().with_first_frame_only(true))
        });
        let image = images.load_resized(asset.data.clone(), [16.; 2], scale, SurfaceFit::Fill);
        if cache.images.len() >= 128 {
            cache.images.clear();
        }
        cache.images.insert(id.to_owned(), image.clone());
        Some(image)
    }
}

/// Rows, and what they were made from.
pub struct Rows {
    pub document: Weak<Document>,
    pub expanded_layers: HashSet<String>,
    pub query: String,
    pub lines: Rc<Vec<Line>>,
}
