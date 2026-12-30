//! Turns selected layers into image files, portable SVG and HTML.
//!
//! Every function takes layer ids in any order. A layer inside another selected layer is drawn
//! once, with its parent, and an empty list means the whole document. Layers are drawn as they are
//! placed in the world, without the opacity or clipping of parents that are not selected.

use crate::{Item, Scene, color_space, film::Cancel, geometry, headroom, paint, style};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{
        jpeg::{JpegEncoder, PixelDensity},
        png::PngEncoder,
        webp::WebPEncoder,
    },
};
use ink_model::{Document, EffectKind, Rect, Shader, Source};
use std::collections::BTreeSet;
use tiny_skia::{Pixmap, PremultipliedColorU8};

pub use crate::html::code::{
    Code, CodeOptions, CodeReport, CodeStyle, Noted, Reused, ThemeAxis, code,
};
pub use crate::html::html;

/// The longest side a WebP file can store.
const WEBP_SIDE: u32 = 16_383;
const JPEG_QUALITY: u8 = 92;
/// Document units per inch, as in CSS.
const UNITS_PER_INCH: f32 = 96.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    /// Has no transparency, so clear areas become white.
    Jpeg,
    /// Lossless.
    WebP,
}

/// An encoded image, with anything the format could not keep.
#[derive(Clone, Debug)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub warnings: Vec<String>,
}

/// Markup that needs no fonts or files from this machine.
#[derive(Clone, Debug)]
pub struct Portable {
    pub markup: String,
    /// The exported part of the world. A single frame keeps its exact box.
    pub area: Rect,
    /// Appearances that were flattened, approximated or left out.
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct SvgOptions {
    /// Uses SVG filters for shadows and blurs. Without them those parts become images.
    pub filters: bool,
    /// Pixels per unit for the parts SVG cannot describe.
    pub raster_scale: f32,
    /// A color behind everything. Clear without one.
    pub background: Option<[u8; 3]>,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            filters: true,
            raster_scale: 2.,
            background: None,
        }
    }
}

/// Writes layers as an SVG that looks the same without the original fonts.
pub fn portable_svg(
    document: &Document,
    scene: &Scene,
    ids: &[&str],
    options: SvgOptions,
) -> Result<Portable, String> {
    let mut selected = selection(scene, ids)?;
    if scene.space_of(&selected.roots).is_some() {
        selected.warnings.push(color_space::BECAME_SRGB.into());
    }
    if scene.peak(&selected.roots) > 0. {
        selected.warnings.push(headroom::ONLY_JPEG.into());
    }
    let scene = &*scene.in_srgb();
    let mut portable =
        crate::svg::write(document, scene, (selected.area, selected.roots), options)?;
    portable.warnings.splice(0..0, selected.warnings);
    Ok(portable)
}

/// Pixel size of [`picture`] at a scale, or why it cannot be made.
pub fn picture_size(
    scene: &Scene,
    ids: &[&str],
    format: ImageFormat,
    scale: f32,
) -> Result<(u32, u32), String> {
    size(selection(scene, ids)?.area, format, scale)
}

pub fn picture(
    scene: &Scene,
    ids: &[&str],
    format: ImageFormat,
    scale: f32,
) -> Result<Picture, String> {
    picture_on(scene, ids, format, scale, None)
}

/// [`picture`] with a color behind everything.
pub fn picture_on(
    scene: &Scene,
    ids: &[&str],
    format: ImageFormat,
    scale: f32,
    background: Option<[u8; 3]>,
) -> Result<Picture, String> {
    picture_with_progress(
        scene,
        ids,
        format,
        scale,
        background,
        &Cancel::default(),
        |_| {},
    )
    .map_err(|error| error.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureStep {
    Drawing,
    Encoding,
    DrawingGainMap,
    EncodingGainMap,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PictureError {
    Cancelled,
    Failed(String),
}

impl From<String> for PictureError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl std::fmt::Display for PictureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("The export was cancelled"),
            Self::Failed(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for PictureError {}

/// Reports each pass before it starts. A stop during a pass takes effect when it returns.
pub fn picture_with_progress(
    scene: &Scene,
    ids: &[&str],
    format: ImageFormat,
    scale: f32,
    background: Option<[u8; 3]>,
    cancel: &Cancel,
    mut progress: impl FnMut(PictureStep),
) -> Result<Picture, PictureError> {
    let check = || {
        if cancel.is_cancelled() {
            Err(PictureError::Cancelled)
        } else {
            Ok(())
        }
    };
    let mut begin = |step| {
        check()?;
        progress(step);
        check()
    };
    check()?;
    let Selected {
        area,
        roots,
        mut warnings,
    } = selection(scene, ids)?;
    let (width, height) = size(area, format, scale)?;
    begin(PictureStep::Drawing)?;
    let space = scene.space_of(&roots);
    let mut pixmap = paint::render_picture(scene, &roots, area, scale, [width, height], space)?;
    check()?;
    warnings.extend(drawing_warnings(scene, &roots, area));
    let jpeg = format == ImageFormat::Jpeg;
    let peak = scene.peak(&roots);
    if peak > 0. && !jpeg {
        warnings.push(headroom::ONLY_JPEG.into());
    }
    if pixmap.pixels().iter().any(|pixel| pixel.alpha() < 255) {
        if jpeg && background.is_none() {
            warnings.push("JPEG has no transparency, so clear areas are white".into());
        }
        if let Some(color) = background.or(jpeg.then_some([255; 3])) {
            fill_behind(&mut pixmap, color_space::recode_rgb(color, space));
        }
    }
    begin(PictureStep::Encoding)?;
    let mut bytes = Vec::new();
    let encoded = match format {
        ImageFormat::Png if space.is_some() => {
            let mut encoder = PngEncoder::new(&mut bytes);
            let tagged = encoder.set_icc_profile(color_space::profile());
            tagged.map_err(|error| format!("Could not encode PNG: {error}"))?;
            encoder
                .write_image(
                    &pixmap.take_demultiplied(),
                    width,
                    height,
                    ExtendedColorType::Rgba8,
                )
                .map(|()| {
                    set_density(&mut bytes, scale);
                    add_chunk(&mut bytes, b"cICP", &color_space::CICP);
                })
        }
        ImageFormat::Png => {
            bytes = pixmap
                .encode_png()
                .map_err(|error| format!("Could not encode PNG: {error}"))?;
            set_density(&mut bytes, scale);
            Ok(())
        }
        ImageFormat::Jpeg => {
            let rgb: Vec<u8> = pixmap
                .pixels()
                .iter()
                .flat_map(|pixel| [pixel.red(), pixel.green(), pixel.blue()])
                .collect();
            let mut encoder = JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY);
            encoder.set_pixel_density(PixelDensity::dpi((UNITS_PER_INCH * scale).round() as u16));
            if space.is_some() {
                let tagged = encoder.set_icc_profile(color_space::profile());
                tagged.map_err(|error| format!("Could not encode the image: {error}"))?;
            }
            encoder.encode(&rgb, width, height, ExtendedColorType::Rgb8)
        }
        ImageFormat::WebP => {
            let mut encoder = WebPEncoder::new_lossless(&mut bytes);
            if space.is_some() {
                let tagged = encoder.set_icc_profile(color_space::profile());
                tagged.map_err(|error| format!("Could not encode the image: {error}"))?;
            }
            encoder.encode(
                &pixmap.take_demultiplied(),
                width,
                height,
                ExtendedColorType::Rgba8,
            )
        }
    };
    encoded.map_err(|error| format!("Could not encode the image: {error}"))?;
    if jpeg && peak > 0. {
        begin(PictureStep::DrawingGainMap)?;
        let gain = paint::picture_gain(scene, &roots, area, scale, [width, height])?;
        begin(PictureStep::EncodingGainMap)?;
        // Clear areas are over the background, which is no brighter than white.
        let levels: Vec<u8> = gain.pixels().iter().map(|pixel| pixel.red()).collect();
        let mut map = Vec::new();
        JpegEncoder::new_with_quality(&mut map, JPEG_QUALITY)
            .encode(&levels, width, height, ExtendedColorType::L8)
            .map_err(|error| format!("Could not encode the image: {error}"))?;
        bytes = headroom::join(&bytes, &map, peak)?;
    }
    check()?;
    Ok(Picture {
        bytes,
        width,
        height,
        warnings,
    })
}

/// An sRGB preview with the export's crop and background, even for several selected layers.
pub fn picture_thumbnail(
    scene: &Scene,
    ids: &[&str],
    format: ImageFormat,
    scale: f32,
    background: Option<[u8; 3]>,
    edge: u32,
) -> Result<crate::deck::Picture, String> {
    let Selected { area, roots, .. } = selection(scene, ids)?;
    let scale = scale.min(edge as f32 / area.width.max(area.height));
    let (width, height) = paint::png_size(area, scale)?;
    let mut pixmap = paint::render(scene, &roots, area, scale, width, height)?;
    if let Some(color) = background.or((format == ImageFormat::Jpeg).then_some([255; 3])) {
        fill_behind(&mut pixmap, color);
    }
    Ok(crate::deck::Picture {
        width,
        height,
        rgba: pixmap.take_demultiplied().into(),
    })
}

pub(crate) fn fill_behind(pixmap: &mut Pixmap, color: [u8; 3]) {
    for pixel in pixmap.pixels_mut() {
        let clear = 255 - u32::from(pixel.alpha());
        let own = [pixel.red(), pixel.green(), pixel.blue()];
        let [r, g, b] = std::array::from_fn(|channel| {
            own[channel] + ((u32::from(color[channel]) * clear + 127) / 255) as u8
        });
        *pixel = PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap_or(*pixel);
    }
}

/// Records the physical size in a PNG, so documents place a 2x picture at the size of its layers.
fn set_density(png: &mut Vec<u8>, scale: f32) {
    let per_metre = (UNITS_PER_INCH * scale / 0.0254).round() as u32;
    let side = per_metre.to_be_bytes();
    add_chunk(png, b"pHYs", &[&side[..], &side, &[1]].concat());
}

/// Puts a chunk where a PNG has what applies to all of its pixels.
fn add_chunk(png: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    // The signature and the header chunk always come first, with this length together.
    const HEADER: usize = 33;
    let chunk = [&name[..], data].concat();
    let check = !chunk.iter().fold(!0u32, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xEDB8_8320 & (sum & 1).wrapping_neg())
        })
    });
    let length = chunk.len() as u32 - 4;
    let whole = [&length.to_be_bytes()[..], &chunk, &check.to_be_bytes()].concat();
    png.splice(HEADER..HEADER, whole);
}

pub(crate) fn shader_warning(scene: &Scene, shader: &Shader) -> &'static str {
    if shader
        .fallback
        .as_ref()
        .is_some_and(|id| scene.images.contains_key(id))
    {
        "shader uses its saved still image"
    } else {
        "shader was left out because it has no usable still image"
    }
}

pub(crate) fn drawing_warnings(scene: &Scene, roots: &[usize], area: Rect) -> Vec<String> {
    let drawn = |index: usize| {
        std::iter::successors(Some(index), |index| scene.items[*index].parent_index)
            .any(|index| roots.binary_search(&index).is_ok())
    };
    let mut warnings = Vec::new();
    for (index, item) in scene.items.iter().enumerate() {
        if !item.visible {
            continue;
        }
        let mut notes = Vec::new();
        if item.text.as_ref().is_some_and(|text| text.unpainted > 0) {
            notes.push(NO_EMOJI);
        }
        let appearance = &item.node.appearance;
        let paints = appearance.fills.iter().chain(&appearance.stroke.paints);
        let fills = paints.filter_map(|paint| match &paint.source {
            Source::Shader { shader } if paint.visible && paint.opacity > 0. => Some(shader),
            _ => None,
        });
        let effects = appearance
            .effects
            .iter()
            .filter_map(|effect| match &effect.kind {
                EffectKind::Shader(shader) if effect.visible && shader.opacity > 0. => Some(shader),
                _ => None,
            });
        for shader in fills.chain(effects) {
            if scene.shaders.get(item, shader).is_some() {
                continue;
            }
            let note = shader_warning(scene, shader);
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        if !notes.is_empty() && geometry::intersect(item.reach, area).is_some() && drawn(index) {
            warnings.extend(
                notes
                    .into_iter()
                    .map(|note| format!("{}: {note}", label(item))),
            );
        }
    }
    warnings
}

pub(crate) const NO_EMOJI: &str = "color emoji have no outline and were left out";

/// What a warning calls a layer.
pub(crate) fn label(item: &Item) -> &str {
    let name = item.node.name.trim();
    if name.is_empty() { &item.node.id } else { name }
}

fn size(area: Rect, format: ImageFormat, scale: f32) -> Result<(u32, u32), String> {
    // A fractional size still needs every edge pixel.
    let (width, height) = paint::pixels(area, scale, |side| (side - 1e-3).ceil().max(1.))?;
    if format == ImageFormat::WebP && width.max(height) > WEBP_SIDE {
        return Err(format!(
            "WebP images can be at most {WEBP_SIDE} pixels wide or tall, and this one would be \
             {width} × {height}. Choose a smaller scale or PNG"
        ));
    }
    Ok((width, height))
}

/// The SVG viewBox, including the same overflow as the saved artwork.
pub fn svg_area(scene: &Scene, ids: &[&str]) -> Result<Rect, String> {
    selection(scene, ids).map(|selection| selection.area)
}

pub(crate) struct Selected {
    pub area: Rect,
    /// Layers to draw, back to front.
    pub roots: Vec<usize>,
    /// Chosen layers that cannot be drawn.
    pub warnings: Vec<String>,
}

pub(crate) fn selection(scene: &Scene, ids: &[&str]) -> Result<Selected, String> {
    if ids.is_empty() {
        let (area, roots) = style::capture(scene, None)?;
        return Ok(Selected {
            area,
            roots,
            warnings: Vec::new(),
        });
    }
    let picked = ids
        .iter()
        .map(|id| {
            let index = scene.index.get(*id).copied();
            index.ok_or_else(|| format!("No layer {id} to export"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let inside = |index: usize| {
        std::iter::successors(scene.items[index].parent_index, |parent| {
            scene.items[*parent].parent_index
        })
        .any(|parent| picked.contains(&parent))
    };
    let mut area = None;
    let mut roots = Vec::new();
    let mut refused = None;
    let mut warnings = Vec::new();
    // Items are stored in paint order.
    for index in picked.iter().copied().filter(|index| !inside(*index)) {
        let item = &scene.items[index];
        match style::capture(scene, Some(&item.node.id)) {
            Ok((own, _)) => {
                area = Some(area.map_or(own, |area| geometry::union(area, own)));
                roots.push(index);
            }
            Err(error) => {
                refused.get_or_insert(error);
                let why = if item.node.visible {
                    "has no size"
                } else {
                    "is hidden"
                };
                warnings.push(format!("{} {why} and was left out", label(item)));
            }
        }
    }
    match area {
        Some(area) => Ok(Selected {
            area,
            roots,
            warnings,
        }),
        None => Err(refused.unwrap_or_else(|| "Nothing is selected".into())),
    }
}
