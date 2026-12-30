//! Slides: which frames they are, each one on its own, and a deck as a PDF.

mod words;

use crate::{
    Item, Portable, Scene, SvgOptions, geometry, measure_reach, portable_svg, text::Fonts,
};
use ink_model::{Document, Kind, Rect};
use krilla::{
    action::LinkAction,
    annotation::{LinkAnnotation, Target},
    destination::XyzDestination,
    error::KrillaError,
    geom::{Point, Rect as Region, Size},
    metadata::Metadata,
    outline::{Outline, OutlineNode},
    page::PageSettings,
};
use krilla_svg::{SurfaceExt, SvgSettings};
use std::{
    collections::HashMap,
    fmt::{self, Write},
    hash::{DefaultHasher, Hasher},
    sync::Arc,
};
use words::Faces;

/// Largest slide picture, in pixels. About 200 MB.
const PICTURE_LIMIT: f32 = 48_000_000.;
/// Widest texture every GPU backend accepts.
const SIDE_LIMIT: f32 = 16_384.;
/// PDF points per document unit, at 96 units to the inch.
const POINT: f32 = 0.75;
/// Longest page side PDF readers have to support, in points.
const PAGE_LIMIT: f32 = 14_400.;

/// Slide frames in deck order. Without a chosen order, every frame at the top level of a page is a
/// slide, page by page.
pub fn order(document: &Document) -> Vec<String> {
    let frame = |id: &str| {
        document
            .nodes
            .get(id)
            .filter(|node| node.kind == Kind::Frame)
    };
    if !document.slides.is_empty() {
        return document
            .slides
            .iter()
            .filter(|id| frame(id).is_some())
            .cloned()
            .collect();
    }
    document
        .pages
        .iter()
        .flat_map(|page| {
            document
                .roots
                .iter()
                .filter(move |id| frame(id).is_some_and(|node| node.page_id == page.id))
        })
        .cloned()
        .collect()
}

/// One frame lifted out of its document: upright, with its top left corner at zero.
pub struct Slide {
    id: String,
    pub width: f32,
    pub height: f32,
    scene: Scene,
}

/// RGBA rows.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl Slide {
    pub fn new(scene: &Scene, id: &str) -> Result<Self, String> {
        let root = *scene
            .index
            .get(id)
            .ok_or_else(|| format!("Slide {id} no longer exists"))?;
        let frame = &scene.items[root];
        let (width, height) = (frame.local.width, frame.local.height);
        if !(width > 0. && height > 0.) {
            return Err(format!("{} has no size", frame.node.name));
        }
        let back = frame
            .world
            .invert()
            .ok_or_else(|| format!("{} has no size", frame.node.name))?;
        // Items are in depth-first order, so a layer's descendants directly follow it.
        let inside = scene.items[root + 1..]
            .iter()
            .take_while(|item| item.parent_index.is_some_and(|parent| parent >= root))
            .count();
        let mut items: Vec<Item> = scene.items[root..=root + inside].to_vec();
        items[0].parent = None;
        items[0].node.rotation = 0.;
        items[0].local = Rect {
            x: 0.,
            y: 0.,
            width,
            height,
        };
        let place = items[0].placement().pre_concat(back);
        for index in 0..items.len() {
            let parent = items[index].parent_index.filter(|_| index > 0);
            let parent = parent.map(|parent| parent - root);
            let shown = parent.is_none_or(|parent| items[parent].visible);
            let item = &mut items[index];
            item.parent_index = parent;
            item.visible = shown && item.node.visible;
            for child in &mut item.children {
                *child -= root;
            }
            item.world = place.pre_concat(item.world);
            item.bounds = geometry::cover(item.world, item.frame());
        }
        for index in (0..items.len()).rev() {
            measure_reach(&mut items, index);
        }
        let index: HashMap<String, usize> = items
            .iter()
            .enumerate()
            .map(|(index, item)| (item.node.id.clone(), index))
            .collect();
        Ok(Self {
            id: id.into(),
            width,
            height,
            scene: Scene {
                items,
                index,
                images: scene.images.clone(),
                hurried: false,
                videos: scene.videos.clone(),
                shaders: scene.shaders.clone(),
                patterns: scene.patterns.clone(),
                seconds: scene.seconds,
                pointer: scene.pointer,
                depth: scene.depth,
                expanded: None,
                layouts: Arc::default(),
            },
        })
    }

    pub(crate) fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Changes whenever the slide would look different.
    pub fn stamp(&self) -> u64 {
        struct Digest(DefaultHasher);
        impl Write for Digest {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                self.0.write(text.as_bytes());
                Ok(())
            }
        }
        let mut digest = Digest(DefaultHasher::new());
        for item in &self.scene.items {
            // The reach also follows glyph outlines, which change with a replaced font.
            let node = item.node.artwork();
            write!(digest, "{node:?}{:?}{:?}", item.local, item.reach).ok();
            if let Some(light) = item.light {
                write!(digest, "{light:?}").ok();
            }
            self.scene.patterns.describe(&item.node, &mut digest);
        }
        // Decoded images are shared for as long as their bytes stay the same.
        for image in self.scene.images.values() {
            digest.0.write_usize(Arc::as_ptr(image).addr());
        }
        digest.0.finish()
    }

    /// The closest scale to `wanted` that a picture can be drawn at.
    pub fn scale(&self, wanted: f32) -> f32 {
        scale_for([self.width, self.height], wanted)
    }

    /// Draws the slide on white, as it is in the PDF.
    pub fn picture(&self, document: &Document, scale: f32) -> Result<Picture, String> {
        let mut picture = self.drawn(document, &self.scene, scale)?;
        let mut rgba = picture.rgba.to_vec();
        rgba.chunks_exact_mut(4).for_each(put_on_white);
        picture.rgba = rgba.into();
        Ok(picture)
    }

    /// Draws layers in the slide's area, with nothing behind them.
    pub(crate) fn drawn(
        &self,
        document: &Document,
        scene: &Scene,
        scale: f32,
    ) -> Result<Picture, String> {
        draw(document, scene, [self.width, self.height], scale)
    }
}

/// The closest scale to `wanted` that a picture of this size can be drawn at.
fn scale_for([width, height]: [f32; 2], wanted: f32) -> f32 {
    let area = (PICTURE_LIMIT / (width * height)).sqrt();
    let side = SIDE_LIMIT / width.max(height);
    // Every picture needs at least one pixel each way.
    let least = 1. / width.min(height);
    wanted.min(area).min(side).max(least)
}

/// Draws layers in an area of this size from zero, with nothing behind them.
pub(crate) fn draw(
    document: &Document,
    scene: &Scene,
    [width, height]: [f32; 2],
    scale: f32,
) -> Result<Picture, String> {
    let scale = scale_for([width, height], scale);
    let area = Rect {
        x: 0.,
        y: 0.,
        width,
        height,
    };
    let rgba = crate::raster(document, scene, area, scale)?;
    let side = |length: f32| (f64::from(length) * f64::from(scale)).round() as u32;
    Ok(Picture {
        width: side(width),
        height: side(height),
        rgba: rgba.into(),
    })
}

pub(crate) fn put_on_white(pixel: &mut [u8]) {
    let alpha = u32::from(pixel[3]);
    if alpha < 255 {
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
        }
        pixel[3] = 255;
    }
}

pub struct Pdf {
    pub bytes: Vec<u8>,
    /// What was turned into pixels to keep its look, and text that can't be selected.
    pub warnings: Vec<String>,
}

/// The part of `area` a layer can show in, inside the clips around it. `None` if it can't be seen.
fn window(scene: &Scene, item: &Item, mut area: Rect) -> Option<Rect> {
    let mut layer = item;
    loop {
        if layer.node.opacity <= 0. {
            return None;
        }
        let Some(parent) = layer.parent_index else {
            return Some(area);
        };
        layer = &scene.items[parent];
        if layer.node.clip {
            area = geometry::intersect(area, layer.bounds)?;
        }
    }
}

/// Text layers with a link, where they show in `area`, and their addresses.
fn links(scene: &Scene, area: Rect) -> impl Iterator<Item = (Rect, String)> {
    scene.items.iter().filter_map(move |item| {
        let link = item.node.typography.link.as_deref();
        let link = link.filter(|_| item.node.kind == Kind::Text && item.visible)?;
        let shown = geometry::intersect(item.bounds, window(scene, item, area)?)?;
        // Addresses in a PDF are plain ASCII.
        let address = link.bytes().fold(String::new(), |mut out, byte| {
            if byte.is_ascii() {
                out.push(char::from(byte));
            } else {
                let _ = write!(out, "%{byte:02X}");
            }
            out
        });
        Some((shown, address))
    })
}

/// Writes frames as pages in the order given, each the size of its frame. Shapes and glyphs stay
/// vectors. Text is drawn as outlines, under an invisible copy that can be selected and searched
/// where its font may be embedded. Hidden frames are left out with a warning. `raster_scale` is the
/// pixels per unit for the parts that become images.
pub fn pdf(
    document: &Document,
    scene: &Scene,
    ids: &[String],
    raster_scale: f32,
) -> Result<Pdf, String> {
    let mut faces = Faces::default();
    loop {
        let (out, mut warnings) = compose(document, scene, ids, raster_scale, &mut faces)?;
        match out.finish() {
            Ok(bytes) => {
                warnings.append(&mut faces.warnings);
                return Ok(Pdf { bytes, warnings });
            }
            // Fonts are only read in full at the end, so start over without a broken one.
            Err(KrillaError::Font(font, _)) if faces.refuse(&font) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn page_unit(area: Rect) -> f32 {
    POINT.min(PAGE_LIMIT / area.width.max(area.height))
}

/// PDF page dimensions in points, after turning the selected layer upright.
pub fn pdf_page_size(scene: &Scene, id: &str) -> Result<(f32, f32), String> {
    let slide = Slide::new(scene, id)?;
    let area = crate::svg_area(slide.scene(), &[id])?;
    let unit = page_unit(area);
    Ok((area.width * unit, area.height * unit))
}

fn compose(
    document: &Document,
    scene: &Scene,
    ids: &[String],
    raster_scale: f32,
    faces: &mut Faces,
) -> Result<(krilla::Document, Vec<String>), String> {
    if ids.is_empty() {
        return Err("There are no slides to export".into());
    }
    let fonts = Fonts::of(document);
    let mut out = krilla::Document::new();
    let mut outline = Outline::new();
    let mut warnings = vec![];
    let (shown, hidden): (Vec<&String>, Vec<&String>) = ids
        .iter()
        .partition(|id| scene.get(id).is_none_or(|item| item.visible));
    for id in hidden {
        let name = scene
            .get(id)
            .map_or(id.as_str(), |item| item.node.name.as_str());
        warnings.push(format!("{name} is hidden and was left out"));
    }
    if shown.is_empty() {
        return Err("Every slide is hidden".into());
    }
    for (index, id) in shown.into_iter().enumerate() {
        let slide = Slide::new(scene, id)?;
        let name = slide.scene.items[0].node.name.clone();
        let failed = |error: String| format!("{name} couldn’t be exported: {error}");
        let options = SvgOptions {
            filters: false,
            raster_scale,
            ..SvgOptions::default()
        };
        let Portable {
            markup,
            area,
            warnings: mut notes,
        } = portable_svg(document, &slide.scene, &[&slide.id], options).map_err(failed)?;
        let tree = usvg::Tree::from_str(&markup, &usvg::Options::default())
            .map_err(|error| failed(error.to_string()))?;
        // Only a frame is exactly its box. Other layers also show their strokes and shadows.
        let unit = page_unit(area);
        let (width, height) = (area.width * unit, area.height * unit);
        let settings = PageSettings::from_wh(width, height);
        let size = Size::from_wh(width, height);
        let (Some(settings), Some(size)) = (settings, size) else {
            return Err(failed("the frame has no size".into()));
        };
        let words = words::read(&slide.scene, &fonts, area, unit, faces, &mut notes);
        let own = format!("{name}: ");
        warnings.extend(notes.into_iter().map(|note| {
            if note.starts_with(&own) {
                note
            } else {
                own.clone() + &note
            }
        }));
        let mut page = out.start_page_with(settings);
        let mut surface = page.surface();
        surface.draw_svg(&tree, size, SvgSettings::default());
        for words in &words {
            words.draw(&mut surface);
        }
        surface.finish();
        for (spot, address) in links(&slide.scene, area) {
            let (x, y) = ((spot.x - area.x) * unit, (spot.y - area.y) * unit);
            if let Some(region) = Region::from_xywh(x, y, spot.width * unit, spot.height * unit) {
                let target = Target::Action(LinkAction::new(address).into());
                page.add_annotation(LinkAnnotation::new(region, target).into());
            }
        }
        page.finish();
        let top = XyzDestination::new(index, Point::from_xy(0., 0.));
        outline.push_child(OutlineNode::new(name, top));
    }
    out.set_outline(outline);
    out.set_metadata(
        Metadata::new()
            .title(document.name.clone())
            .creator("Ink".into()),
    );
    Ok((out, warnings))
}
