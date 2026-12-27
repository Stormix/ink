//! Pictures sent with a message, scaled to what every provider accepts.

use std::io::Cursor;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};

/// The most pictures T3 Code takes with one message.
pub const MOST_PICTURES: usize = 8;
/// Models scale a larger picture down themselves, or refuse it beside many others.
const MOST_EDGE: u32 = 2000;
/// Base64 turns this into 5 MB, the smallest limit among the providers.
const MOST_BYTES: usize = 5_000_000 / 4 * 3;
const MOST_PIXELS: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    data: Arc<[u8]>,
    format: ImageFormat,
    size: (u32, u32),
}

/// The bytes a provider gets.
pub(crate) struct Encoded {
    pub data: Vec<u8>,
    pub mime: &'static str,
    pub extension: &'static str,
}

impl Picture {
    /// Reads only the header, so it is quick enough for the UI thread.
    pub fn new(data: impl Into<Arc<[u8]>>) -> Result<Self> {
        let data = data.into();
        let format = image::guess_format(&data)
            .ok()
            .filter(|format| {
                matches!(
                    format,
                    ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
                )
            })
            .context("Chat can send PNG, JPEG and WebP images.")?;
        let size = ImageReader::with_format(Cursor::new(&data), format)
            .into_dimensions()
            .context("The image is damaged.")?;
        ensure!(
            u64::from(size.0) * u64::from(size.1) <= MOST_PIXELS,
            "The image is larger than 100 megapixels."
        );
        Ok(Self { data, format, size })
    }

    pub fn data(&self) -> &Arc<[u8]> {
        &self.data
    }

    /// In pixels, as stored in the file.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The file endings of its format, the usual one first.
    pub fn endings(&self) -> &'static [&'static str] {
        self.format.extensions_str()
    }

    pub(crate) fn encode(&self) -> Result<Encoded> {
        if self.size.0.max(self.size.1) <= MOST_EDGE && self.data.len() <= MOST_BYTES {
            return Ok(Encoded::new(self.data.to_vec(), self.format));
        }
        let mut decoder =
            ImageReader::with_format(Cursor::new(&self.data), self.format).into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)
            .context("An attached image is damaged. Remove it and try again.")?;
        image.apply_orientation(orientation);
        if image.width().max(image.height()) > MOST_EDGE {
            image = image.resize(MOST_EDGE, MOST_EDGE, FilterType::CatmullRom);
        }
        if self.format != ImageFormat::Jpeg {
            // Text in a screenshot stays sharp in PNG.
            let mut data = Vec::new();
            image.write_to(&mut Cursor::new(&mut data), ImageFormat::Png)?;
            if data.len() <= MOST_BYTES {
                return Ok(Encoded::new(data, ImageFormat::Png));
            }
        }
        let image = on_white(&image);
        for quality in [90, 75, 50] {
            let mut data = Vec::new();
            JpegEncoder::new_with_quality(&mut data, quality).encode_image(&image)?;
            if data.len() <= MOST_BYTES {
                return Ok(Encoded::new(data, ImageFormat::Jpeg));
            }
        }
        bail!("An attached image is too large to send. Remove it and try again.")
    }
}

impl Encoded {
    fn new(data: Vec<u8>, format: ImageFormat) -> Self {
        let (mime, extension) = match format {
            ImageFormat::Jpeg => ("image/jpeg", "jpg"),
            ImageFormat::WebP => ("image/webp", "webp"),
            _ => ("image/png", "png"),
        };
        Self {
            data,
            mime,
            extension,
        }
    }

    pub fn base64(&self) -> String {
        use base64::{Engine, engine::general_purpose::STANDARD};
        STANDARD.encode(&self.data)
    }
}

/// JPEG has no transparency and would otherwise show whatever clear pixels hold.
fn on_white(image: &DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let alpha = u32::from(a);
        Rgb([r, g, b].map(|c| ((u32::from(c) * alpha + 255 * (255 - alpha) + 127) / 255) as u8))
    })
}
