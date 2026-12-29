//! Compares a layer at one moment with a picture that a running app took of it. See
//! `docs/screenshots.md`.
//!
//! Neither picture is ever resized or moved to fit. The same document, moment, scale and settings
//! draw the same design pixels on every run.

use crate::{
    Scene, color_space,
    export::{drawing_warnings, fill_behind, label},
    film::film_moves,
    geometry, paint, style,
};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader,
};
use ink_model::{ColorSpace, Rect};
use serde::{Deserialize, Serialize};
use std::{fmt, io::Cursor};
use tiny_skia::{ColorU8, IntSize, Pixmap};

/// The most pixels a screenshot may have. Current phones and tablets stay under six million.
const MOST_PIXELS: u64 = 32_000_000;
const MOST_SIDE: u32 = 16_384;
const SCALES: std::ops::RangeInclusive<f32> = 0.05..=8.;
/// The side of the squares that nearby differences are gathered in.
const CELL: u32 = 16;
const MOST_REGIONS: usize = 20;

const WITHIN: [u8; 4] = [70, 130, 255, 110];
const IGNORED: [u8; 4] = [128, 128, 128, 150];

/// Part of a screenshot, in its pixels from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Patch {
    fn has(&self, x: u32, y: u32) -> bool {
        let inside = |at: u32, start: u32, length: u32| at >= start && at - start < length;
        inside(x, self.x, self.width) && inside(y, self.y, self.height)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Milliseconds since everything began, as in `capture`. `None` is the resting state, which
    /// only a layer without motion has.
    pub at_ms: Option<f64>,
    /// Pixels per unit. Without it, the whole screenshot has to be the layer.
    pub scale: Option<f32>,
    /// Where the layer starts in the screenshot. Without it, both have to be the same size.
    pub origin: Option<[u32; 2]>,
    /// Behind clear parts of both pictures.
    pub background: [u8; 3],
    /// How far a channel may be off before its pixel counts as different.
    pub tolerance: u8,
    /// Parts of the screenshot to leave out, such as a clock.
    pub ignore: Vec<Patch>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            at_ms: None,
            scale: None,
            origin: None,
            background: [255; 3],
            tolerance: 0,
            ignore: Vec::new(),
        }
    }
}

/// Why two pictures can't be compared.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The layer moves, and nobody said which moment the screenshot shows.
    NoMoment,
    /// The layer does not have the size of the screenshot, or does not fit in it.
    Size {
        screenshot: [u32; 2],
        design: [u32; 2],
        scale: f32,
        origin: Option<[u32; 2]>,
    },
    Other(String),
}

impl From<String> for Problem {
    fn from(error: String) -> Self {
        Self::Other(error)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMoment => f.write_str(
                "This layer moves, so the comparison needs the time the screenshot was taken at",
            ),
            Self::Size {
                screenshot: [width, height],
                design: [across, down],
                scale,
                origin,
            } => {
                write!(
                    f,
                    "The screenshot is {width} × {height} px and the design is {across} × {down} px at {scale}×"
                )?;
                match origin {
                    Some([x, y]) => write!(f, ", which does not fit at {x}, {y}"),
                    None => Ok(()),
                }
            }
            Self::Other(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for Problem {}

/// A decoded screenshot.
#[derive(Clone, Debug)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    rgba: Vec<u8>,
    space: Option<ColorSpace>,
    warnings: Vec<String>,
}

impl Shot {
    /// Reads a PNG, JPEG or WebP file.
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        const UNREADABLE: &str = "The screenshot isn’t a readable PNG, JPEG or WebP image";
        let reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| UNREADABLE)?;
        let format = reader.format().ok_or(UNREADABLE)?;
        if !matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        ) {
            return Err(UNREADABLE.into());
        }
        let mut decoder = reader.into_decoder().map_err(|_| UNREADABLE)?;
        let (width, height) = decoder.dimensions();
        if width.max(height) > MOST_SIDE || u64::from(width) * u64::from(height) > MOST_PIXELS {
            return Err(format!(
                "The screenshot has {width} × {height} px. It can have {} million pixels and \
                 {MOST_SIDE} on a side",
                MOST_PIXELS / 1_000_000
            ));
        }
        let orientation = decoder.orientation().map_err(|_| UNREADABLE)?;
        let profile = decoder.icc_profile().ok().flatten();
        let space = profile
            .as_deref()
            .is_some_and(color_space::is_display_p3)
            .then_some(ColorSpace::DisplayP3);
        let mut warnings = Vec::new();
        if space.is_none() && profile.is_some_and(|profile| !names_srgb(&profile)) {
            warnings.push(
                "The screenshot has a color profile Ink doesn’t know, so its colors count as sRGB"
                    .into(),
            );
        }
        if format == ImageFormat::Jpeg {
            warnings.push("JPEG changes colors. Use PNG for an exact comparison".into());
        }
        let mut image = DynamicImage::from_decoder(decoder).map_err(|_| UNREADABLE)?;
        image.apply_orientation(orientation);
        let image = image.into_rgba8();
        Ok(Self {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
            space,
            warnings,
        })
    }

    /// The part at a place, on a background and in the color space of the design. It has to be
    /// inside.
    fn part(
        &self,
        [x, y]: [u32; 2],
        [width, height]: [u32; 2],
        background: [u8; 3],
        space: Option<ColorSpace>,
    ) -> Option<Pixmap> {
        let mut data = Vec::with_capacity(width as usize * height as usize * 4);
        for row in y..y + height {
            let start = (row as usize * self.width as usize + x as usize) * 4;
            for pixel in self.rgba[start..start + width as usize * 4].chunks_exact(4) {
                let color = ColorU8::from_rgba(pixel[0], pixel[1], pixel[2], pixel[3]);
                let color = color.premultiply();
                data.extend([color.red(), color.green(), color.blue(), color.alpha()]);
            }
        }
        let mut pixmap = Pixmap::from_vec(data, IntSize::from_wh(width, height)?)?;
        color_space::recode(&mut pixmap, self.space, space);
        fill_behind(&mut pixmap, background);
        Some(pixmap)
    }
}

/// Whether a profile says it is sRGB, in either way that profiles store text.
fn names_srgb(profile: &[u8]) -> bool {
    let has = |name: &[u8]| profile.windows(name.len()).any(|part| part == name);
    has(b"sRGB") || has(b"\0s\0R\0G\0B")
}

/// Counts over the compared pixels. Channel values go from 0 to 255.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    /// Left after the ignored parts.
    pub compared_pixels: u64,
    pub ignored_pixels: u64,
    /// With a channel further off than the tolerance.
    pub different_pixels: u64,
    pub different_percent: f64,
    /// With any difference, whatever the tolerance.
    pub inexact_pixels: u64,
    /// The largest difference of one channel.
    pub largest: u8,
    /// The average difference of a channel.
    pub mean: f64,
    /// The root of the average squared difference, which weighs large ones more.
    pub rms: f64,
}

/// Differences close to each other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Region {
    /// In pixels of the screenshot.
    pub area: Patch,
    pub different_pixels: u64,
    pub largest: u8,
    /// The layer whose painted area is most like this one.
    pub node_id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Comparison {
    pub crop: Rect,
    pub space: Option<ColorSpace>,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub origin: [u32; 2],
    pub metrics: Metrics,
    /// Where most pixels differ first.
    pub regions: Vec<Region>,
    /// How many there are, also when `regions` leaves some out.
    pub region_count: usize,
    pub warnings: Vec<String>,
    /// Opaque RGBA rows of the design, and of the part of the screenshot it was compared with.
    pub design: Vec<u8>,
    pub app: Vec<u8>,
    /// Clear RGBA rows that go over `app`: from amber to red by size, blue within the tolerance
    /// and gray where it was ignored.
    pub heat: Vec<u8>,
}

impl Comparison {
    /// Whether no compared pixel is further off than the tolerance.
    pub fn matches(&self) -> bool {
        self.metrics.compared_pixels > 0 && self.metrics.different_pixels == 0
    }

    /// The heatmap over a pale gray copy of the screenshot, for looking at it on its own.
    pub fn heatmap(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.heat.len());
        for (heat, app) in self.heat.chunks_exact(4).zip(self.app.chunks_exact(4)) {
            let light =
                (u32::from(app[0]) * 54 + u32::from(app[1]) * 183 + u32::from(app[2]) * 19) / 256;
            let under = 170 + light / 3;
            let alpha = u32::from(heat[3]);
            for channel in &heat[..3] {
                out.push(((u32::from(*channel) * alpha + under * (255 - alpha)) / 255) as u8);
            }
            out.push(255);
        }
        out
    }

    /// Any of the pictures as a PNG file.
    pub fn png(&self, rgba: &[u8]) -> Result<Vec<u8>, String> {
        png(rgba, self.width, self.height, self.space)
    }
}

fn png(rgba: &[u8], width: u32, height: u32, space: Option<ColorSpace>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = image::codecs::png::PngEncoder::new(&mut out);
    if space.is_some() {
        encoder
            .set_icc_profile(color_space::profile())
            .map_err(|error| format!("Could not tag Display P3 colors: {error}"))?;
    }
    encoder
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|error| format!("Could not encode PNG: {error}"))?;
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub crop: Rect,
    pub space: Option<ColorSpace>,
    /// Visible layers in paint order, starting with the captured layer.
    pub layers: Vec<Layer>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub node_id: String,
    pub name: String,
    pub reach: Rect,
}

/// Draws a layer and compares it with a screenshot. `scene` is at rest.
pub fn compare(
    scene: &Scene,
    id: &str,
    shot: &Shot,
    settings: &Settings,
) -> Result<Comparison, Problem> {
    let (reference, design) = render(scene, id, settings, Some(shot))?;
    reference.compare_pixels(design, shot, settings)
}

/// Render the same opaque design used by a live comparison, without any overlays.
pub fn freeze(
    scene: &Scene,
    id: &str,
    settings: &Settings,
) -> Result<(Reference, Vec<u8>), Problem> {
    let (reference, design) = render(scene, id, settings, None)?;
    let bytes = png(&design, reference.width, reference.height, reference.space)?;
    Ok((reference, bytes))
}

pub fn compare_frozen(
    reference: &Reference,
    png: &[u8],
    shot: &Shot,
    settings: &Settings,
) -> Result<Comparison, Problem> {
    if settings.scale != Some(reference.scale)
        || dimensions(reference.crop, reference.scale)? != (reference.width, reference.height)
        || reference.layers.is_empty()
        || settings.ignore.len() > 32
    {
        return Err(Problem::Other(
            "Check the handoff dimensions, scale, layers and ignored areas".into(),
        ));
    }
    check_size(
        shot,
        [reference.width, reference.height],
        reference.scale,
        settings.origin,
    )?;
    if !matches!(image::guess_format(png), Ok(ImageFormat::Png)) {
        return Err(Problem::Other("The handoff needs a PNG reference".into()));
    }
    let design = Shot::read(png)?;
    if design.width != reference.width
        || design.height != reference.height
        || design.space != reference.space
        || !design.warnings.is_empty()
        || design.rgba.chunks_exact(4).any(|pixel| pixel[3] != 255)
    {
        return Err(Problem::Other(
            "The reference image doesn’t match the handoff".into(),
        ));
    }
    reference.compare_pixels(design.rgba, shot, settings)
}

fn render(
    scene: &Scene,
    id: &str,
    settings: &Settings,
    shot: Option<&Shot>,
) -> Result<(Reference, Vec<u8>), Problem> {
    if settings.at_ms.is_some_and(|ms| !ms.is_finite() || ms < 0.) {
        return Err(Problem::Other("The time can’t be negative".into()));
    }
    if settings.at_ms.is_none() && film_moves(scene, &[id]) {
        return Err(Problem::NoMoment);
    }
    let moved = settings.at_ms.map(|ms| scene.at(ms));
    let scene = moved.as_ref().unwrap_or(scene);
    let (area, roots) = style::capture(scene, Some(id))?;
    let scale = match (settings.scale, settings.origin) {
        (Some(scale), _) => scale,
        (None, None) => {
            shot.ok_or_else(|| "Give a scale for the handoff".to_owned())?
                .width as f32
                / area.width
        }
        (None, Some(_)) => {
            return Err(Problem::Other(
                "Give the scale too when the design covers part of the screenshot".into(),
            ));
        }
    };
    let (width, height) = dimensions(area, scale)?;
    if let Some(shot) = shot {
        check_size(shot, [width, height], scale, settings.origin)?;
    } else if width.max(height) > MOST_SIDE || u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(Problem::Other(
            "The handoff is too large. Use a smaller scale".into(),
        ));
    }
    let space = scene.space_of(&roots);
    let mut design = paint::render_picture(scene, &roots, area, scale, [width, height], space)?;
    fill_behind(
        &mut design,
        color_space::recode_rgb(settings.background, space),
    );

    let mut layers = Vec::new();
    let mut video = false;
    let mut inside = vec![false; scene.items.len()];
    for (index, item) in scene.items.iter().enumerate() {
        inside[index] = item.node.id == id || item.parent_index.is_some_and(|at| inside[at]);
        if !inside[index] || !item.visible {
            continue;
        }
        if !video {
            video = item
                .node
                .images()
                .any(|image| scene.videos().iter().any(|v| v == image));
        }
        layers.push(Layer {
            node_id: item.node.id.clone(),
            name: label(item).to_owned(),
            reach: item.reach,
        });
    }
    if layers.is_empty() {
        return Err(Problem::Other(format!("Layer {id} is hidden")));
    }
    let mut warnings = Vec::new();
    if video {
        warnings.push("Videos show their still picture instead of the frame at this time".into());
    }
    warnings.extend(drawing_warnings(scene, &roots, area));
    Ok((
        Reference {
            width,
            height,
            scale,
            crop: area,
            space,
            layers,
            warnings,
        },
        design.take(),
    ))
}

fn dimensions(area: Rect, scale: f32) -> Result<(u32, u32), Problem> {
    if !SCALES.contains(&scale) {
        return Err(Problem::Other(format!(
            "The scale would be {scale}. It must be from {} to {}",
            SCALES.start(),
            SCALES.end()
        )));
    }
    paint::pixels(area, scale, |side| (side - 1e-3).ceil().max(1.)).map_err(Problem::from)
}

fn check_size(
    shot: &Shot,
    [width, height]: [u32; 2],
    scale: f32,
    offset: Option<[u32; 2]>,
) -> Result<(), Problem> {
    let origin = offset.unwrap_or_default();
    let fits = |start: u32, length: u32, room: u32| {
        start.checked_add(length).is_some_and(|end| end <= room)
    };
    let is_right = if offset.is_some() {
        fits(origin[0], width, shot.width) && fits(origin[1], height, shot.height)
    } else {
        [width, height] == [shot.width, shot.height]
    };
    if !is_right {
        return Err(Problem::Size {
            screenshot: [shot.width, shot.height],
            design: [width, height],
            scale,
            origin: offset,
        });
    }

    Ok(())
}

impl Reference {
    fn compare_pixels(
        &self,
        design: Vec<u8>,
        shot: &Shot,
        settings: &Settings,
    ) -> Result<Comparison, Problem> {
        let (width, height, scale, area, space) =
            (self.width, self.height, self.scale, self.crop, self.space);
        let origin = settings.origin.unwrap_or_default();
        let background = color_space::recode_rgb(settings.background, space);
        let app = shot
            .part(origin, [width, height], background, space)
            .ok_or_else(|| "Not enough memory to compare".to_owned())?;

        let mut warnings = shot.warnings.clone();
        if shot.space != space {
            warnings.push(
                "The screenshot was converted to the color space of the design, which can move a channel by 1"
                    .into(),
            );
        }
        warnings.extend_from_slice(&self.warnings);
        let app = app.take();
        let found = measure(&design, &app, width, origin, settings);
        let mut regions = gather(&found.cells, width.div_ceil(CELL) as usize);
        regions.sort_by_key(|cell| (std::cmp::Reverse(cell.count), cell.top, cell.left));
        let region_count = regions.len();
        let regions = regions
            .into_iter()
            .take(MOST_REGIONS)
            .map(|cell| {
                let place = Rect {
                    x: area.x + cell.left as f32 / scale,
                    y: area.y + cell.top as f32 / scale,
                    width: (cell.right - cell.left) as f32 / scale,
                    height: (cell.bottom - cell.top) as f32 / scale,
                };
                let item = self.most_like(place).unwrap_or(&self.layers[0]);
                Region {
                    area: Patch {
                        x: origin[0] + cell.left,
                        y: origin[1] + cell.top,
                        width: cell.right - cell.left,
                        height: cell.bottom - cell.top,
                    },
                    different_pixels: cell.count,
                    largest: cell.largest,
                    node_id: item.node_id.clone(),
                    name: item.name.clone(),
                }
            })
            .collect();
        Ok(Comparison {
            crop: area,
            space,
            width,
            height,
            scale,
            origin,
            metrics: found.metrics,
            regions,
            region_count,
            warnings,
            design,
            app,
            heat: found.heat,
        })
    }

    /// The layer whose painted area shares the largest part of itself and `place` with it. The
    /// front one wins a tie.
    fn most_like(&self, place: Rect) -> Option<&Layer> {
        let size = |rect: Rect| rect.width * rect.height;
        let likeness = |item: &Layer| {
            let shared = geometry::intersect(item.reach, place).map_or(0., size);
            shared / (size(item.reach) + size(place) - shared).max(f32::EPSILON)
        };
        self.layers
            .iter()
            .map(|item| (likeness(item), item))
            .filter(|(likeness, _)| *likeness > 0.)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, item)| item)
    }
}

/// The box around some differences, in pixels of the compared part.
#[derive(Clone, Copy)]
struct Cell {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
    count: u64,
    largest: u8,
}

impl Cell {
    const EMPTY: Self = Self {
        left: u32::MAX,
        top: u32::MAX,
        right: 0,
        bottom: 0,
        count: 0,
        largest: 0,
    };

    fn join(&mut self, other: Self) {
        self.left = self.left.min(other.left);
        self.top = self.top.min(other.top);
        self.right = self.right.max(other.right);
        self.bottom = self.bottom.max(other.bottom);
        self.count += other.count;
        self.largest = self.largest.max(other.largest);
    }
}

struct Found {
    metrics: Metrics,
    heat: Vec<u8>,
    cells: Vec<Cell>,
}

fn measure(design: &[u8], app: &[u8], width: u32, origin: [u32; 2], settings: &Settings) -> Found {
    let across = width.div_ceil(CELL) as usize;
    let height = (design.len() / 4) as u32 / width;
    let mut cells = vec![Cell::EMPTY; across * height.div_ceil(CELL) as usize];
    let mut heat = vec![0; design.len()];
    let mut metrics = Metrics::default();
    let (mut sum, mut squares) = (0u64, 0u64);
    let pixels = design.chunks_exact(4).zip(app.chunks_exact(4));
    for (index, ((own, other), heat)) in pixels.zip(heat.chunks_exact_mut(4)).enumerate() {
        let (x, y) = (index as u32 % width, index as u32 / width);
        let is_ignored = |patch: &Patch| patch.has(origin[0] + x, origin[1] + y);
        if settings.ignore.iter().any(is_ignored) {
            metrics.ignored_pixels += 1;
            heat.copy_from_slice(&IGNORED);
            continue;
        }
        metrics.compared_pixels += 1;
        let mut largest = 0;
        for (a, b) in own[..3].iter().zip(&other[..3]) {
            let off = a.abs_diff(*b);
            largest = largest.max(off);
            sum += u64::from(off);
            squares += u64::from(off).pow(2);
        }
        if largest == 0 {
            continue;
        }
        metrics.inexact_pixels += 1;
        metrics.largest = metrics.largest.max(largest);
        if largest <= settings.tolerance {
            heat.copy_from_slice(&WITHIN);
            continue;
        }
        metrics.different_pixels += 1;
        heat.copy_from_slice(&warmth(largest));
        cells[(y / CELL) as usize * across + (x / CELL) as usize].join(Cell {
            left: x,
            top: y,
            right: x + 1,
            bottom: y + 1,
            count: 1,
            largest,
        });
    }
    let compared = metrics.compared_pixels.max(1) as f64;
    metrics.different_percent = metrics.different_pixels as f64 * 100. / compared;
    metrics.mean = sum as f64 / (compared * 3.);
    metrics.rms = (squares as f64 / (compared * 3.)).sqrt();
    Found {
        metrics,
        heat,
        cells,
    }
}

/// Amber for a difference of one, red for the largest there can be. Both are easy to see.
fn warmth(largest: u8) -> [u8; 4] {
    let part = f32::from(largest.saturating_sub(1)) / 254.;
    let mix = |from: f32, to: f32| (from + (to - from) * part).round() as u8;
    [255, mix(190., 30.), mix(40., 30.), mix(170., 255.)]
}

/// Joins squares with differences that touch, also at a corner.
fn gather(cells: &[Cell], across: usize) -> Vec<Cell> {
    let down = cells.len() / across;
    let mut seen = vec![false; cells.len()];
    let mut regions = Vec::new();
    for start in 0..cells.len() {
        if seen[start] || cells[start].count == 0 {
            continue;
        }
        seen[start] = true;
        let mut region = Cell::EMPTY;
        let mut stack = vec![start];
        while let Some(index) = stack.pop() {
            region.join(cells[index]);
            let (x, y) = (index % across, index / across);
            for near_y in y.saturating_sub(1)..(y + 2).min(down) {
                for near_x in x.saturating_sub(1)..(x + 2).min(across) {
                    let near = near_y * across + near_x;
                    if !seen[near] && cells[near].count > 0 {
                        seen[near] = true;
                        stack.push(near);
                    }
                }
            }
        }
        regions.push(region);
    }
    regions
}
