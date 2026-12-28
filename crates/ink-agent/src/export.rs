//! Files made from layers. The caller gets the bytes, so the owner never needs a path.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_owner::Snapshot;
use ink_scene::film::{Cancel, FilmFormat};
use ink_scene::{CodeOptions, CodeStyle, ImageFormat, SvgOptions, deck};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::film::{self, Timing};
use crate::read::{node_page, resolve_page};
use crate::wire::Fault;

pub(crate) const MAX_BYTES: usize = 40 * 1024 * 1024;
const MAX_PIXELS: u64 = 64_000_000;
const MAX_LAYERS: usize = 256;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Format {
    Png,
    Jpeg,
    Webp,
    Svg,
    Html,
    Pdf,
    Mp4,
    Webm,
    Gif,
    Lottie,
}

impl Format {
    /// The ones that move.
    fn film(self) -> Option<FilmFormat> {
        match self {
            Self::Mp4 => Some(FilmFormat::Mp4),
            Self::Webm => Some(FilmFormat::WebM),
            Self::Gif => Some(FilmFormat::Gif),
            Self::Lottie => Some(FilmFormat::Lottie),
            _ => None,
        }
    }
}

/// How HTML carries its styles.
#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Styles {
    /// On each element, with every layer in the place it has in Ink.
    #[default]
    Inline,
    /// Classes and a stylesheet, laid out with flex and grid.
    Css,
    /// Tailwind classes, laid out with flex and grid.
    Tailwind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    page_id: Option<String>,
    #[serde(default)]
    node_ids: Vec<String>,
    format: Format,
    #[serde(default = "one")]
    scale: f32,
    /// A color behind images and SVG.
    background: Option<String>,
    /// Writes HTML that works when clicked, from one frame on.
    #[serde(default)]
    prototype: bool,
    /// For html: code that is laid out like the design.
    #[serde(default)]
    styles: Styles,
    /// For that code: only the part to paste, without a page around it.
    #[serde(default)]
    fragment: bool,
    /// For that code: the ID and name of every layer on its element.
    #[serde(default)]
    layer_ids: bool,
    /// For that code: a top-level frame keeps its width instead of taking the page's.
    #[serde(default)]
    fixed_width: bool,
    /// For the formats that move.
    fps: Option<u32>,
    start_ms: Option<f64>,
    duration_ms: Option<f64>,
}

fn one() -> f32 {
    1.
}

pub fn export(snapshot: &Snapshot, params: Export, cancel: &Cancel) -> Result<Value, Fault> {
    let Export {
        page_id,
        node_ids,
        format,
        scale,
        background,
        prototype,
        styles,
        fragment,
        layer_ids,
        fixed_width,
        fps,
        start_ms,
        duration_ms,
    } = params;
    let timing = Timing {
        fps,
        start_ms,
        duration_ms,
    };
    if format.film().is_none() && timing != Timing::default() {
        return Err(Fault::invalid(
            "fps, start_ms and duration_ms work with mp4, webm, gif and lottie",
        ));
    }
    if !(0.05..=8.).contains(&scale) {
        return Err(Fault::invalid("scale must be between 0.05 and 8"));
    }
    if node_ids.len() > MAX_LAYERS {
        return Err(Fault::invalid(format!(
            "one export can name at most {MAX_LAYERS} layers"
        )));
    }
    let background = background.map(|color| rgb(&color)).transpose()?;
    if background.is_some() && matches!(format, Format::Html | Format::Pdf) {
        return Err(Fault::invalid("background works with images and svg"));
    }
    if prototype && (!matches!(format, Format::Html) || node_ids.len() != 1) {
        return Err(Fault::invalid(
            "prototype works with html and one frame in node_ids, where it starts",
        ));
    }
    let coded = styles != Styles::Inline;
    if (coded || fragment || layer_ids || fixed_width) && (!matches!(format, Format::Html) || prototype)
    {
        return Err(Fault::invalid(
            "styles, fragment, layer_ids and fixed_width work with html without prototype",
        ));
    }
    if !coded && (fragment || layer_ids || fixed_width) {
        return Err(Fault::invalid(
            "fragment, layer_ids and fixed_width need styles css or tailwind",
        ));
    }
    let failed = |error: String| Fault::new("rejected", error);
    let mut vector = SvgOptions {
        background,
        ..SvgOptions::default()
    };
    // A larger scale also sharpens the parts that become images.
    vector.raster_scale = vector.raster_scale.max(scale);
    let mut size = None;
    let mut report = None;
    let (mime, extension, bytes, warnings) = if prototype {
        // Links can lead to screens on other pages.
        let start = &node_ids[0];
        node_page(snapshot, start, page_id.as_deref())?;
        let file = ink_scene::clickable(&snapshot.document, &snapshot.scene, start);
        let file = file.map_err(failed)?;
        ("text/html", "html", file.html.into_bytes(), file.warnings)
    } else if matches!(format, Format::Pdf) {
        // A deck may span pages, so slides do not need one page.
        for id in &node_ids {
            node_page(snapshot, id, page_id.as_deref())?;
        }
        let ids = if node_ids.is_empty() {
            deck::order(&snapshot.document)
                .into_iter()
                .filter(|id| {
                    page_id
                        .as_deref()
                        .is_none_or(|page| snapshot.document.page_of(id) == Some(page))
                })
                .collect()
        } else {
            node_ids.clone()
        };
        if ids.is_empty() {
            return Err(failed("there are no slides to export".into()));
        }
        let pdf = deck::pdf(
            &snapshot.document,
            &snapshot.scene,
            &ids,
            vector.raster_scale,
        )
        .map_err(failed)?;
        ("application/pdf", "pdf", pdf.bytes, pdf.warnings)
    } else {
        let page = match node_ids.first() {
            Some(first) => {
                let page = node_page(snapshot, first, page_id.as_deref())?;
                for id in &node_ids[1..] {
                    node_page(snapshot, id, Some(&page))?;
                }
                page
            }
            None => resolve_page(&snapshot.document, page_id.as_deref())?,
        };
        let view = snapshot.page(&page).map_err(failed)?;
        let ids: Vec<&str> = node_ids.iter().map(String::as_str).collect();
        let moving = |format: FilmFormat| {
            let look = (format, scale, background);
            let made = film::export(snapshot, &page, &ids, look, timing, cancel)?;
            Ok::<_, Fault>((made, format))
        };
        let image = |format: ImageFormat| {
            let (width, height) =
                ink_scene::picture_size(&view.scene, &ids, format, scale).map_err(failed)?;
            if u64::from(width) * u64::from(height) > MAX_PIXELS {
                return Err(Fault::new(
                    "too_large",
                    format!("the image would be {width}x{height} pixels; choose a smaller scale"),
                ));
            }
            let picture = ink_scene::picture_on(&view.scene, &ids, format, scale, background)
                .map_err(failed)?;
            Ok((picture.bytes, picture.warnings))
        };
        match format {
            Format::Png => {
                let (bytes, warnings) = image(ImageFormat::Png)?;
                ("image/png", "png", bytes, warnings)
            }
            Format::Jpeg => {
                let (bytes, warnings) = image(ImageFormat::Jpeg)?;
                ("image/jpeg", "jpg", bytes, warnings)
            }
            Format::Webp => {
                let (bytes, warnings) = image(ImageFormat::WebP)?;
                ("image/webp", "webp", bytes, warnings)
            }
            Format::Svg => {
                let svg = ink_scene::portable_svg(&view.document, &view.scene, &ids, vector)
                    .map_err(failed)?;
                (
                    "image/svg+xml",
                    "svg",
                    svg.markup.into_bytes(),
                    svg.warnings,
                )
            }
            Format::Mp4 | Format::Webm | Format::Gif | Format::Lottie => {
                let (made, format) = moving(format.film().unwrap_or_default())?;
                size = Some(made.size);
                (
                    format.mime(),
                    format.extension(),
                    made.bytes,
                    made.warnings,
                )
            }
            Format::Html if coded => {
                let options = CodeOptions {
                    style: match styles {
                        Styles::Tailwind => CodeStyle::Tailwind,
                        Styles::Css | Styles::Inline => CodeStyle::Css,
                    },
                    page: !fragment,
                    layer_ids,
                    fluid: !fixed_width,
                };
                // Components can be on other pages.
                let code = ink_scene::code(&snapshot.document, &view.scene, &ids, options)
                    .map_err(failed)?;
                report = Some(json!(code.report));
                ("text/html", "html", code.markup.into_bytes(), code.warnings)
            }
            Format::Html | Format::Pdf => {
                let html = ink_scene::html(&view.document, &view.scene, &ids).map_err(failed)?;
                ("text/html", "html", html.markup.into_bytes(), html.warnings)
            }
        }
    };
    if bytes.len() > MAX_BYTES {
        let advice = if prototype {
            "use smaller images or start from a frame that leads to fewer screens"
        } else {
            "export fewer layers or use a smaller scale"
        };
        return Err(Fault::new(
            "too_large",
            format!("the file is {} MiB; {advice}", bytes.len() / 1024 / 1024),
        ));
    }
    let mut result = json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "node_ids": node_ids,
        "mime": mime,
        "extension": extension,
        "bytes": bytes.len(),
        "warnings": warnings,
        "data": STANDARD.encode(bytes),
    });
    if let Some(report) = report {
        result["report"] = report;
    }
    if let Some([width, height, frames, fps]) = size {
        result["width"] = json!(width);
        result["height"] = json!(height);
        result["frames"] = json!(frames);
        result["fps"] = json!(fps);
    }
    Ok(result)
}

pub fn rgb(color: &str) -> Result<[u8; 3], Fault> {
    let hex = ink_model::parse_color(color)
        .filter(|hex| hex.len() == 7)
        .ok_or_else(|| Fault::invalid("background must be an opaque color such as #FFFFFF"))?;
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0);
    Ok([1, 3, 5].map(channel))
}
