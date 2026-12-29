mod woff2;

use super::{Block, Run, Shaper, on_path};
use ink_model::{Document, DocumentFont, Kind, Node};
use parley::{
    FontContext, FontStyle, GenericFamily,
    fontique::{Blob, FontInfoOverride},
};
use skrifa::{FontRef, MetadataProvider, attribute::Style, raw::FileRef, string::StringId};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
};
use tiny_skia::{Color, FillRule, Paint, Pixmap, Shader, Transform};

/// A document's attached fonts take precedence over installed and bundled families.
#[derive(Clone)]
pub struct Fonts(Arc<Set>);

struct Set {
    files: Vec<File>,
    /// Families that come from the document.
    attached: Vec<String>,
    shaper: Mutex<Shaper>,
}

/// An attached font file.
struct File {
    data: Arc<[u8]>,
    /// `None` keeps the names inside a collection of several families.
    family: Option<String>,
}

impl PartialEq for File {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data) && self.family == other.family
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub weight: u16,
    pub italic: bool,
    /// The face covers a range of weights.
    pub variable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub name: String,
    pub faces: Vec<Face>,
    /// It comes from the document.
    pub attached: bool,
}

/// Rows of straight RGBA.
#[derive(Clone, Debug)]
pub struct Sample {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Documents whose fonts stay loaded.
const SETS: usize = 8;

static INSTALLED: LazyLock<FontContext> = LazyLock::new(FontContext::new);
static SYSTEM: LazyLock<Fonts> = LazyLock::new(|| Fonts::new(vec![]));
static ATTACHED: Mutex<Vec<Fonts>> = Mutex::new(Vec::new());

impl Fonts {
    /// Shared by the scene renderer and the desktop's text fields.
    pub const BUNDLED: [(&'static str, &'static [u8]); 2] = [
        ("Geist", include_bytes!("../../assets/fonts/Geist.ttf")),
        (
            "Geist Mono",
            include_bytes!("../../assets/fonts/GeistMono.ttf"),
        ),
    ];

    fn new(files: Vec<File>) -> Self {
        let mut context = INSTALLED.clone();
        let mut attached = vec![];
        for file in &files {
            let name = FontInfoOverride {
                family_name: file.family.as_deref(),
                ..FontInfoOverride::default()
            };
            let blob = Blob::new(Arc::new(file.data.clone()));
            for (id, _) in context.collection.register_fonts(blob, Some(name)) {
                attached.extend(context.collection.family_name(id).map(str::to_owned));
            }
        }
        // Fontique merges registrations of the same family. Leave a document's
        // own faces and any installed weights and italics intact.
        for (family, data) in Self::BUNDLED {
            if context.collection.family_id(family).is_none() {
                context
                    .collection
                    .register_fonts(Blob::new(Arc::new(data)), None);
            }
        }
        Self(Arc::new(Set {
            files,
            attached,
            shaper: Mutex::new(Shaper::new(context)),
        }))
    }

    /// Installed and bundled fonts, without document attachments.
    pub fn system() -> Self {
        SYSTEM.clone()
    }

    pub fn of(document: &Document) -> Self {
        let mut files: Vec<File> = vec![];
        for font in &document.fonts {
            let Some(asset) = document.assets.get(&font.asset) else {
                continue;
            };
            let known = files
                .iter_mut()
                .find(|file| Arc::ptr_eq(&file.data, &asset.data));
            match known {
                Some(file) if file.family.as_ref() != Some(&font.family) => file.family = None,
                Some(_) => {}
                None => files.push(File {
                    data: asset.data.clone(),
                    family: Some(font.family.clone()),
                }),
            }
        }
        if files.is_empty() {
            return Self::system();
        }
        let mut sets = ATTACHED.lock().unwrap_or_else(PoisonError::into_inner);
        let set = match sets.iter().position(|set| set.0.files == files) {
            Some(at) => sets.remove(at),
            None => Self::new(files),
        };
        if sets.len() >= SETS {
            sets.remove(0);
        }
        sets.push(set.clone());
        set
    }

    /// The same fonts behind their own lock, so slow work elsewhere does not hold up drawing.
    pub fn fork(&self) -> Self {
        let context = self.shaper().fonts.clone();
        Self(Arc::new(Set {
            files: vec![],
            attached: self.0.attached.clone(),
            shaper: Mutex::new(Shaper::new(context)),
        }))
    }

    pub(super) fn shaper(&self) -> MutexGuard<'_, Shaper> {
        self.0.shaper.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lays out a text layer. A width wraps it, and a height places the lines vertically. Text on
    /// a path only has a size here, and [`Self::place`] draws it.
    pub fn shape(&self, node: &Node, width: Option<f32>, height: Option<f32>) -> Arc<Block> {
        if let Some(block) = on_path::measure(node) {
            return Arc::new(block);
        }
        self.shaper().shape(node, width, height)
    }

    /// The glyphs behind [`Self::shape`], line by line, with the text they stand for.
    pub(crate) fn runs(&self, node: &Node, width: Option<f32>, height: Option<f32>) -> Vec<Run> {
        self.shaper().runs(node, width, height)
    }

    /// Whether a family is available, including generic names such as `serif`.
    pub fn has(&self, family: &str) -> bool {
        GenericFamily::parse(family).is_some()
            || self.shaper().fonts.collection.family_id(family).is_some()
    }

    /// The faces of one family, lightest first and upright before italic.
    pub fn faces(&self, family: &str) -> Vec<Face> {
        let info = self.shaper().fonts.collection.family_by_name(family);
        let mut faces: Vec<Face> = info
            .iter()
            .flat_map(|info| info.fonts())
            .map(|font| Face {
                weight: font.weight().value().round().clamp(1., 1000.) as u16,
                italic: font.style() != FontStyle::Normal,
                variable: font.has_weight_axis(),
            })
            .collect();
        faces.sort_by_key(|face| (face.weight, face.italic));
        faces.dedup();
        faces
    }

    /// Every family in alphabetical order. Reads the header of each installed font the first
    /// time, so call it on a `fork` away from the UI thread.
    pub fn families(&self) -> Vec<Family> {
        let mut names: Vec<String> = self
            .shaper()
            .fonts
            .collection
            .family_names()
            .filter(|name| !name.starts_with('@'))
            .map(str::to_owned)
            .collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        // Attached names come first and hide installed ones, whatever their case.
        names.dedup_by_key(|name| name.to_lowercase());
        names
            .into_iter()
            .map(|name| Family {
                faces: self.faces(&name),
                attached: self.0.attached.contains(&name),
                name,
            })
            .filter(|family| !family.faces.is_empty())
            .collect()
    }

    /// Families that layers ask for and Ink can't find, with the layers
    /// that use each. Pass an expanded document to include overrides inside instances.
    pub fn missing<'a>(&self, document: &'a Document) -> BTreeMap<&'a str, Vec<&'a str>> {
        let mut usage = document.font_usage();
        usage.retain(|family, _| !self.has(family));
        usage
    }

    /// Draws a short text in one family, cropped to its line.
    pub fn sample(
        &self,
        family: &str,
        text: &str,
        size: f32,
        [r, g, b]: [u8; 3],
    ) -> Option<Sample> {
        let node = Node {
            kind: Kind::Text,
            text: text.into(),
            font_family: family.into(),
            font_size: size,
            ..Node::default()
        };
        let block = self.shape(&node, None, None);
        let path = block.outline.as_ref()?;
        let bounds = path.bounds();
        // Tall scripts and swashes reach past the line, and symbol fonts have odd metrics.
        let (width, height) = (bounds.width().ceil() + 2., bounds.height().ceil() + 2.);
        if width > 4096. || height > 1024. {
            return None;
        }
        let mut pixmap = Pixmap::new(width as u32, height as u32)?;
        let paint = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(r, g, b, 255)),
            ..Paint::default()
        };
        let place = Transform::from_translate(1. - bounds.left(), 1. - bounds.top());
        pixmap.fill_path(path, &paint, FillRule::Winding, place, None);
        Some(Sample {
            width: pixmap.width(),
            height: pixmap.height(),
            rgba: pixmap.take_demultiplied(),
        })
    }
}

/// The first of these names that a font has.
pub(crate) fn name(font: &FontRef, ids: [StringId; 2]) -> String {
    ids.into_iter()
        .find_map(|id| font.localized_strings(id).english_or_first())
        .map(|name| name.chars().collect())
        .unwrap_or_default()
}

pub const MAX_FONT_BYTES: usize = 64 * 1024 * 1024;

/// Identity and CSS weight limits from the bytes, independent of a document alias.
pub struct FontSource {
    pub family: String,
    pub weights: [u16; 2],
    pub italic: bool,
    pub postscript: Option<String>,
}

impl FontSource {
    pub fn single(data: &[u8]) -> Option<Self> {
        if data.len() > MAX_FONT_BYTES || data.starts_with(b"ttcf") {
            return None;
        }
        let face = inspect(data).ok()?.pop()?;
        let font = FontRef::new(data).ok()?;
        // Chromium reports an instance-specific PostScript name for variable fonts.
        let postscript = if font.axes().iter().next().is_none() {
            font.localized_strings(StringId::POSTSCRIPT_NAME)
                .english_or_first()
                .map(|name| name.chars().collect())
        } else {
            None
        };
        let weights = font
            .axes()
            .iter()
            .find(|axis| axis.tag().to_string() == "wght")
            .map(|axis| {
                [axis.min_value(), axis.max_value()].map(|v| v.round().clamp(1., 1000.) as u16)
            })
            .unwrap_or([face.weight; 2]);
        Some(Self {
            family: face.family,
            weights,
            italic: face.italic,
            postscript,
        })
    }
}

/// Return the OpenType bytes to store and the faces they contain.
pub fn decode_font(data: Vec<u8>) -> Result<(ink_model::Asset, Vec<DocumentFont>), String> {
    if data.len() > MAX_FONT_BYTES {
        return Err("Choose a font file up to 64 MiB.".into());
    }
    let data = if data.starts_with(b"wOF2") {
        woff2::decode(&data)?
    } else {
        data
    };
    let faces = inspect(&data)?;
    let mime = ink_model::font_mime(&data).ok_or("Unknown font format")?;
    Ok((
        ink_model::Asset {
            mime: mime.into(),
            data: data.into(),
        },
        faces,
    ))
}

/// The faces in an OpenType asset, without the asset and file name they are stored under.
pub fn inspect(data: &[u8]) -> Result<Vec<DocumentFont>, String> {
    if ink_model::font_mime(data).is_none() {
        return Err("Choose a TTF, OTF, TTC, OTC or WOFF2 font.".into());
    }
    let file = FileRef::new(data).map_err(|error| format!("The font can’t be read: {error}"))?;
    let mut faces = vec![];
    for (index, font) in file.fonts().enumerate() {
        let font = font.map_err(|error| format!("The font can’t be read: {error}"))?;
        let family = name(
            &font,
            [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME],
        )
        .replace([',', '"', '\''], " ");
        if family.trim().is_empty() {
            return Err("The font has no family name".into());
        }
        if font.outline_glyphs().format().is_none() {
            return Err(format!("{family} has no outlines Ink can draw"));
        }
        let attributes = font.attributes();
        faces.push(DocumentFont {
            index: index as u32,
            family: family.trim().into(),
            style: name(
                &font,
                [
                    StringId::TYPOGRAPHIC_SUBFAMILY_NAME,
                    StringId::SUBFAMILY_NAME,
                ],
            ),
            weight: attributes.weight.value().round().clamp(1., 1000.) as u16,
            italic: attributes.style != Style::Normal,
            ..DocumentFont::default()
        });
    }
    if faces.is_empty() {
        return Err("The file has no fonts in it".into());
    }
    Ok(faces)
}
