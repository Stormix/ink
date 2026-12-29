//! Match the scene's EXIF orientation before sampling, so the two paints share a crop.

use std::io::Cursor;

use image::codecs::{
    jpeg::JpegDecoder,
    png::{PngDecoder, PngEncoder},
    webp::WebPDecoder,
};
use image::{
    DynamicImage, ExtendedColorType, GrayImage, ImageDecoder, ImageEncoder, Limits, imageops,
};
use ink_model::Asset;

const SIDE: u32 = 320;
const INVALID: &str = "Ink couldn’t read the image. Choose a PNG, JPEG or WebP file.";
const ANIMATED: &str = "Choose a still image. A single mask can’t follow an animation.";
const LARGE: &str = "Choose an image up to 16 megapixels and 16,384 pixels per side.";

pub struct Input {
    pub rgb: Vec<u8>,
    pub size: (u32, u32),
}

pub fn prepare(asset: &Asset) -> Result<Input, &'static str> {
    let data = Cursor::new(&asset.data[..]);
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    let mut decoder: Box<dyn ImageDecoder + '_> = match asset.mime.as_str() {
        "image/png" => {
            let png = PngDecoder::with_limits(data, limits.clone()).map_err(|_| INVALID)?;
            if png.is_apng().map_err(|_| INVALID)? {
                return Err(ANIMATED);
            }
            Box::new(png)
        }
        "image/webp" => {
            let webp = WebPDecoder::new(data).map_err(|_| INVALID)?;
            if webp.has_animation() {
                return Err(ANIMATED);
            }
            Box::new(webp)
        }
        "image/jpeg" => Box::new(JpegDecoder::new(data).map_err(|_| INVALID)?),
        _ => return Err(INVALID),
    };
    let (w, h) = decoder.dimensions();
    if w.max(h) > 16_384 || w.saturating_mul(h) > 16_000_000 {
        return Err(LARGE);
    }
    decoder.set_limits(limits).map_err(|_| LARGE)?;
    let orientation = decoder.orientation().map_err(|_| INVALID)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    image.apply_orientation(orientation);
    let size = (image.width(), image.height());
    let rgb = image
        .resize_exact(SIDE, SIDE, imageops::Triangle)
        .into_rgb8()
        .into_raw();
    Ok(Input { rgb, size })
}

/// Keep the worker's soft edge. A negative adjustment trims it, a positive one restores it.
pub fn mask_png(size: (u32, u32), alpha: &[u8], edge: i8) -> Option<Vec<u8>> {
    let (w, h) = size;
    if w.min(h) == 0
        || w.max(h) > 16_384
        || w.saturating_mul(h) > 16_000_000
        || alpha.len() != (SIDE * SIDE) as usize
    {
        return None;
    }
    let mut mask = GrayImage::from_raw(SIDE, SIDE, alpha.to_vec())?;
    if edge != 0 {
        let radius = i32::from(edge).unsigned_abs().min(3);
        for _ in 0..radius {
            let next = GrayImage::from_fn(SIDE, SIDE, |x, y| {
                let mut value = mask[(x, y)][0];
                for yy in y.saturating_sub(1)..=(y + 1).min(SIDE - 1) {
                    for xx in x.saturating_sub(1)..=(x + 1).min(SIDE - 1) {
                        let neighbor = mask[(xx, yy)][0];
                        value = if edge < 0 {
                            value.min(neighbor)
                        } else {
                            value.max(neighbor)
                        };
                    }
                }
                image::Luma([value])
            });
            mask = next;
        }
    }
    let scaled = imageops::resize(&mask, w, h, imageops::Triangle);
    let rgba: Vec<u8> = scaled
        .into_raw()
        .into_iter()
        .flat_map(|a| [255, 255, 255, a])
        .collect();
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&rgba, w, h, ExtendedColorType::Rgba8)
        .ok()?;
    Some(png)
}
