//! Pictures sent with a message, scaled to what every provider accepts.

use std::io::Cursor;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};

/// The most pictures T3 Code takes with one message.
pub const MOST_PICTURES: usize = 8;
/// Models scale a larger picture down themselves, or refuse it beside many others.
const MOST_EDGE: u32 = 2000;
/// Base64 turns this into 5 MB, the smallest limit among the providers.
const MOST_BYTES: usize = 5_000_000 / 4 * 3;
const MOST_PIXELS: u64 = 100_000_000;
/// The most parts one tall picture is sent in.
const MOST_PARTS: usize = 12;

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
        let mut decoder = ImageReader::with_format(Cursor::new(&data), format)
            .into_decoder()
            .context("The image is damaged.")?;
        let (width, height) = decoder.dimensions();
        let size = match decoder.orientation() {
            Ok(
                Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH,
            ) => (height, width),
            _ => (width, height),
        };
        drop(decoder);
        ensure!(
            u64::from(size.0) * u64::from(size.1) <= MOST_PIXELS,
            "The image is larger than 100 megapixels."
        );
        Ok(Self { data, format, size })
    }

    /// A GIF, BMP or icon file as PNG, which every provider takes. Only the first frame of an
    /// animation. `None` for anything else.
    pub fn to_png(data: &[u8]) -> Option<Result<Vec<u8>>> {
        let format = image::guess_format(data).ok()?;
        matches!(
            format,
            ImageFormat::Gif | ImageFormat::Bmp | ImageFormat::Ico
        )
        .then(|| {
            let reader = ImageReader::with_format(Cursor::new(data), format);
            let image = reader.decode().context("The image is damaged.")?;
            let mut png = Vec::new();
            image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
            Ok(png)
        })
    }

    pub fn data(&self) -> &Arc<[u8]> {
        &self.data
    }

    /// In pixels, the way it is shown. A photo can be stored on its side.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The file endings of its format, the usual one first.
    pub fn endings(&self) -> &'static [&'static str] {
        self.format.extensions_str()
    }

    fn decode(&self) -> Result<DynamicImage> {
        let mut decoder =
            ImageReader::with_format(Cursor::new(&self.data), self.format).into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)
            .context("An attached image is damaged. Remove it and try again.")?;
        image.apply_orientation(orientation);
        Ok(image)
    }

    /// The pixels as RGBA in strips of a height, for a picture too tall to show in one piece.
    pub fn strips(&self, height: u32) -> Result<Vec<(u32, u32, Vec<u8>)>> {
        let image = self.decode()?;
        let strip = |top| {
            let part = image.crop_imm(0, top, image.width(), height).into_rgba8();
            (part.width(), part.height(), part.into_raw())
        };
        Ok((0..image.height())
            .step_by(height as usize)
            .map(strip)
            .collect())
    }

    /// How many parts keep a tall picture, such as a whole web page, as sharp as its width allows.
    fn parts(&self) -> usize {
        let (width, height) = self.size;
        if height <= MOST_EDGE || u64::from(height) * 2 <= u64::from(width) * 5 {
            return 1;
        }
        let shared = overlap(width);
        let each = width.max(MOST_EDGE);
        let parts = (height - shared).div_ceil(each - shared);
        (parts as usize).clamp(1, MOST_PARTS)
    }

    /// The whole picture, or `parts` of it from top to bottom.
    pub(crate) fn encode(&self, parts: usize) -> Result<Vec<Encoded>> {
        if parts < 2 && self.size.0.max(self.size.1) <= MOST_EDGE && self.data.len() <= MOST_BYTES {
            return Ok(vec![Encoded::new(self.data.to_vec(), self.format)]);
        }
        let image = self.decode()?;
        if parts < 2 {
            return Ok(vec![self.fit(image)?]);
        }
        let (width, height) = (image.width(), image.height());
        let count = parts as u32;
        let each = (height + (count - 1) * overlap(width)).div_ceil(count);
        (0..count)
            .map(|part| {
                let top = u64::from(height - each) * u64::from(part) / u64::from(count - 1);
                self.fit(image.crop_imm(0, top as u32, width, each))
            })
            .collect()
    }

    /// Within the limits for one image.
    fn fit(&self, mut image: DynamicImage) -> Result<Encoded> {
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

/// How many images each picture is sent as when a message has room for `most`. The pictures that
/// need it the most get more parts.
pub fn share(pictures: &[Picture], most: usize) -> Vec<usize> {
    let wanted: Vec<_> = pictures.iter().map(Picture::parts).collect();
    let mut given = vec![1; pictures.len()];
    for _ in pictures.len()..most {
        let short = (0..given.len()).filter(|&at| given[at] < wanted[at]);
        let Some(next) = short.max_by_key(|&at| wanted[at] * 100 / given[at]) else {
            break;
        };
        given[next] += 1;
    }
    given
}

/// How much two parts share, so that a line of text cut by one is whole in the other.
fn overlap(width: u32) -> u32 {
    (width / 20).max(40)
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
