use crate::{Scene, geometry};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use ink_model::{Asset, ImageFit, Rect};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    sync::{Arc, LazyLock, Mutex, PoisonError, Weak},
};
use tiny_skia::{IntSize, Pixmap, Transform};

/// A decoded asset with successively halved copies for clean downscaling.
#[derive(Debug)]
pub struct Image {
    levels: Vec<Pixmap>,
}

impl Image {
    /// Whether nothing shows through it. A small copy is enough to tell.
    pub fn is_opaque(&self) -> bool {
        let small = |level: &&Pixmap| level.width().max(level.height()) <= 512;
        let level = self.levels.iter().find(small).or(self.levels.last());
        level.is_some_and(|level| level.pixels().iter().all(|pixel| pixel.is_opaque()))
    }
}

static DECODED: LazyLock<Mutex<HashMap<u64, Weak<Image>>>> = LazyLock::new(Mutex::default);

/// Decodes an asset, reusing the result while any scene still holds it.
pub fn load(asset: &Asset) -> Option<Arc<Image>> {
    let key = {
        let mut hash = DefaultHasher::new();
        asset.mime.hash(&mut hash);
        asset.data.hash(&mut hash);
        hash.finish()
    };
    let lookup = || DECODED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(image) = lookup().get(&key).and_then(Weak::upgrade) {
        return Some(image);
    }
    let image = Arc::new(Image {
        levels: decode(asset)?,
    });
    let mut decoded = lookup();
    decoded.retain(|_, image| image.strong_count() > 0);
    decoded.insert(key, Arc::downgrade(&image));
    Some(image)
}

/// Whether an asset can be decoded and drawn.
pub fn is_picture(asset: &Asset) -> bool {
    load(asset).is_some()
}

fn decode(asset: &Asset) -> Option<Vec<Pixmap>> {
    let bytes = &asset.data[..];
    let format = ImageFormat::from_mime_type(&asset.mime)?;
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let rgba = image.into_rgba8();
    let size = IntSize::from_wh(rgba.width(), rgba.height())?;
    let mut data = rgba.into_raw();
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let mut levels = vec![Pixmap::from_vec(data, size)?];
    while let Some(next) = levels.last().and_then(halve) {
        levels.push(next);
    }
    Some(levels)
}

fn halve(source: &Pixmap) -> Option<Pixmap> {
    let (width, height) = (source.width() as usize, source.height() as usize);
    if width < 2 || height < 2 {
        return None;
    }
    let mut out = Pixmap::new(width as u32 / 2, height as u32 / 2)?;
    let half = width / 2;
    let from = source.data();
    for (row, line) in out.data_mut().chunks_exact_mut(half * 4).enumerate() {
        let top = row * 2 * width * 4;
        for (index, value) in line.iter_mut().enumerate() {
            let at = top + index / 4 * 8 + index % 4;
            let below = at + width * 4;
            let sum = [at, at + 4, below, below + 4]
                .iter()
                .map(|i| u16::from(from[*i]))
                .sum::<u16>();
            *value = ((sum + 2) / 4) as u8;
        }
    }
    Some(out)
}

impl Image {
    pub fn size(&self) -> (f32, f32) {
        (
            self.levels[0].width() as f32,
            self.levels[0].height() as f32,
        )
    }

    /// Picks the smallest copy that still has a pixel for every output pixel, with the factors
    /// that stretch it back to the original size.
    pub fn level(&self, scale: f32) -> (&Pixmap, f32, f32) {
        let wanted = (1. / scale.max(1e-6)).log2().floor().max(0.) as usize;
        let level = &self.levels[wanted.min(self.levels.len() - 1)];
        let (width, height) = self.size();
        (
            level,
            width / level.width() as f32,
            height / level.height() as f32,
        )
    }

    /// Fits the cropped part of the picture, in fractions of it, into a box. Returns the map from
    /// picture pixels to the box, and the part of the box's space to paint: the crop, where there is
    /// picture in it.
    pub fn place(
        &self,
        fit: ImageFit,
        crop: Option<Rect>,
        width: f32,
        height: f32,
    ) -> (Transform, Rect) {
        let (own_width, own_height) = self.size();
        let part = crop.unwrap_or(Rect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        });
        let (part_width, part_height) = (own_width * part.width, own_height * part.height);
        let (x, y) = (width / part_width, height / part_height);
        let (x, y) = match fit {
            ImageFit::Stretch => (x, y),
            ImageFit::Cover => (x.max(y), x.max(y)),
            ImageFit::Contain => (x.min(y), x.min(y)),
        };
        let left = (width - part_width * x) / 2. - part.x * own_width * x;
        let top = (height - part_height * y) / 2. - part.y * own_height * y;
        let map = Transform::from_row(x, 0., 0., y, left, top);
        let cropped = Rect {
            x: (width - part_width * x) / 2.,
            y: (height - part_height * y) / 2.,
            width: part_width * x,
            height: part_height * y,
        };
        let shown = geometry::intersect(cropped, self.covered(map));
        (map, shown.unwrap_or_default())
    }

    /// Where the whole picture lies once mapped.
    fn covered(&self, map: Transform) -> Rect {
        let (width, height) = self.size();
        Rect {
            x: map.tx,
            y: map.ty,
            width: width * map.sx,
            height: height * map.sy,
        }
    }
}

impl Scene {
    /// The part of a layer's own space a whole picture covers when it fills a box of that size.
    pub fn picture_rect(
        &self,
        asset: &str,
        fit: ImageFit,
        crop: Option<Rect>,
        width: f32,
        height: f32,
    ) -> Option<Rect> {
        let image = self.images.get(asset)?;
        let (map, _) = image.place(fit, crop, width, height);
        Some(image.covered(map))
    }
}
