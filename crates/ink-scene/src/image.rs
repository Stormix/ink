use crate::{Images, Scene, color_space, geometry, model::Pictures};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageFormat, ImageReader,
    codecs::jpeg::JpegEncoder,
};
use ink_model::{
    Asset, ColorSpace, ImageCrop, ImageFit, MODEL_MIME, Rect, Source, is_video_mime,
};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError, Weak},
};
use tiny_skia::{IntSize, Pixmap, Transform};

/// A picture to paint, the asset it came from and how to fit it.
pub(crate) type Placed<'a> = (&'a str, &'a Image, ImageFit, Option<ImageCrop>);

/// A shader still covers the full local box, regardless of the resolution it was saved at.
pub(crate) fn placement<'a>(images: &'a Images, source: &'a Source) -> Option<Placed<'a>> {
    match source {
        Source::Image {
            asset,
            fit,
            crop,
            poster,
            ..
        } => {
            let (asset, image) = shown(images, asset, poster.as_deref())?;
            Some((asset, image, *fit, *crop))
        }
        Source::Shader { shader } => {
            let (asset, image) = shown(images, shader.fallback.as_deref()?, None)?;
            Some((asset, image, ImageFit::Stretch, None))
        }
        _ => None,
    }
}

/// A video only has a picture of its own while it plays. Its poster stands in otherwise.
pub(crate) fn shown<'a>(
    images: &'a Images,
    asset: &'a str,
    poster: Option<&'a str>,
) -> Option<(&'a str, &'a Image)> {
    std::iter::once(asset)
        .chain(poster)
        .find_map(|id| Some((id, images.get(id)?.as_ref())))
}

/// A decoded asset with successively halved copies for clean downscaling.
#[derive(Debug)]
pub struct Image {
    levels: Vec<Pixmap>,
    linked_half: OnceLock<Option<Arc<Image>>>,
    /// What its profile says. Only layers with a color space look at this.
    space: Option<ColorSpace>,
    /// Each level rewritten for sRGB and for Display P3, once something draws it there.
    recoded: Vec<[OnceLock<Pixmap>; 2]>,
    /// The copy for a gain map that was drawn last, by its place in `levels` and its gray.
    flat: Mutex<Option<(usize, u8, Arc<Pixmap>)>>,
    /// Set for a 3D model, whose own pixels are empty.
    pub(crate) model: Option<Pictures>,
}

impl Image {
    /// A picture from straight RGBA rows, such as a frame of a video.
    pub fn from_rgba(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let levels = levels(width, height, data)?;
        Some(Self::of(levels, None))
    }

    fn of(levels: Vec<Pixmap>, space: Option<ColorSpace>) -> Self {
        let recoded = levels.iter().map(|_| Default::default()).collect();
        Self {
            levels,
            linked_half: OnceLock::new(),
            space,
            recoded,
            flat: Mutex::default(),
            model: None,
        }
    }

    /// A linked shader gets a smaller texture when both sides still cover the layer and
    /// at least 512 pixels. This box filter truncates, unlike regular Ink images.
    pub(crate) fn linked_texture(self: &Arc<Self>, [w, h]: [f32; 2]) -> &Arc<Self> {
        let map = &self.levels[0];
        if ((map.width() / 2) as f32) < w.max(512.) || ((map.height() / 2) as f32) < h.max(512.) {
            return self;
        }
        let half = self.linked_half.get_or_init(|| {
            let pixels = halve(map, 0)?;
            Some(Arc::new(Self::of(vec![pixels], self.space)))
        });
        match half {
            Some(image) => image.linked_texture([w, h]),
            None => self,
        }
    }

    /// Whether nothing shows through it. A small copy is enough to tell.
    pub fn is_opaque(&self) -> bool {
        let small = |level: &&Pixmap| level.width().max(level.height()) <= 512;
        let level = self.levels.iter().find(small).or(self.levels.last());
        level.is_some_and(|level| level.pixels().iter().all(|pixel| pixel.is_opaque()))
    }
}

static DECODED: LazyLock<Mutex<HashMap<u64, Weak<Image>>>> = LazyLock::new(Mutex::default);

/// What was decoded from the bytes at an address. Successive scenes share them, and reading a large
/// file again just to compare it takes longer than a frame.
type ByAddress = HashMap<usize, (Weak<[u8]>, Weak<Image>)>;
static AT: LazyLock<Mutex<ByAddress>> = LazyLock::new(Mutex::default);

/// Decodes an asset, reusing the result while any scene still holds it.
pub fn load(asset: &Asset) -> Option<Arc<Image>> {
    if is_video_mime(&asset.mime) {
        return None;
    }
    let address = asset.data.as_ptr() as usize;
    let at = || AT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((data, image)) = at().get(&address)
        // Another file can be at the address of one that is gone.
        && data.upgrade().is_some_and(|data| Arc::ptr_eq(&data, &asset.data))
        && let Some(image) = image.upgrade()
    {
        return Some(image);
    }
    let image = decoded(asset)?;
    let mut at = at();
    at.retain(|_, (_, image)| image.strong_count() > 0);
    at.insert(address, (Arc::downgrade(&asset.data), Arc::downgrade(&image)));
    Some(image)
}

fn decoded(asset: &Asset) -> Option<Arc<Image>> {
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
    let image = if asset.mime == MODEL_MIME {
        Image {
            model: Some(Pictures::of(asset.data.clone())),
            ..Image::of(vec![Pixmap::new(1, 1)?], None)
        }
    } else {
        let (levels, space) = decode(asset)?;
        Image::of(levels, space)
    };
    let image = Arc::new(image);
    let mut decoded = lookup();
    decoded.retain(|_, image| image.strong_count() > 0);
    decoded.insert(key, Arc::downgrade(&image));
    Some(image)
}

/// Whether an asset can be decoded and drawn.
pub fn is_picture(asset: &Asset) -> bool {
    asset.mime != MODEL_MIME && load(asset).is_some()
}

/// Straight RGBA rows as a file to store, for the poster of a video. Transparency is dropped.
pub fn still(width: u32, height: u32, rgba: &[u8]) -> Option<Asset> {
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    if rgb.is_empty() || rgb.len() as u64 != u64::from(width) * u64::from(height) * 3 {
        return None;
    }
    let mut data = Vec::new();
    JpegEncoder::new_with_quality(&mut data, 88)
        .encode(&rgb, width, height, ExtendedColorType::Rgb8)
        .ok()?;
    Some(Asset {
        mime: "image/jpeg".into(),
        data: data.into(),
    })
}

fn decode(asset: &Asset) -> Option<(Vec<Pixmap>, Option<ColorSpace>)> {
    let bytes = &asset.data[..];
    let format = ImageFormat::from_mime_type(&asset.mime)?;
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    let profile = decoder.icc_profile().ok().flatten();
    let space = profile
        .is_some_and(|profile| color_space::is_display_p3(&profile))
        .then_some(ColorSpace::DisplayP3);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let rgba = image.into_rgba8();
    let levels = levels(rgba.width(), rgba.height(), rgba.into_raw())?;
    Some((levels, space))
}

fn levels(width: u32, height: u32, mut data: Vec<u8>) -> Option<Vec<Pixmap>> {
    let size = IntSize::from_wh(width, height)?;
    for pixel in data.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let mut levels = vec![Pixmap::from_vec(data, size)?];
    while let Some(next) = levels.last().and_then(|image| halve(image, 2)) {
        levels.push(next);
    }
    Some(levels)
}

fn halve(source: &Pixmap, rounding: u16) -> Option<Pixmap> {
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
            *value = ((sum + rounding) / 4) as u8;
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
        self.stretched(&self.levels[self.nearest(scale)])
    }

    /// `level` for a canvas in `canvas`. A picture keeps its own Display P3 on a layer that has it.
    /// Everywhere else its values count as sRGB, whatever its profile says.
    pub fn level_in(
        &self,
        scale: f32,
        layer: Option<ColorSpace>,
        canvas: Option<ColorSpace>,
    ) -> (&Pixmap, f32, f32) {
        let own = layer.and(self.space);
        if own == canvas {
            return self.level(scale);
        }
        let index = self.nearest(scale);
        let level = self.recoded[index][usize::from(canvas.is_some())].get_or_init(|| {
            let mut level = self.levels[index].clone();
            color_space::recode(&mut level, own, canvas);
            level
        });
        self.stretched(level)
    }

    /// `level` in one gray, for a gain map. Tiles beside each other want the same one.
    pub fn flat(&self, scale: f32, gray: u8) -> (Arc<Pixmap>, f32, f32) {
        let index = self.nearest(scale);
        let (level, x, y) = self.level(scale);
        let mut last = self.flat.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, _, pixels)) = last.as_ref().filter(|last| (last.0, last.1) == (index, gray))
        {
            return (pixels.clone(), x, y);
        }
        let mut pixels = level.clone();
        crate::headroom::flatten(&mut pixels, gray);
        let pixels = Arc::new(pixels);
        *last = Some((index, gray, pixels.clone()));
        (pixels, x, y)
    }

    fn nearest(&self, scale: f32) -> usize {
        let wanted = (1. / scale.max(1e-6)).log2().floor().max(0.) as usize;
        wanted.min(self.levels.len() - 1)
    }

    fn stretched<'a>(&self, level: &'a Pixmap) -> (&'a Pixmap, f32, f32) {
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
        crop: Option<ImageCrop>,
        width: f32,
        height: f32,
    ) -> (Transform, Rect) {
        let (own_width, own_height) = self.size();
        let part = crop.unwrap_or(ImageCrop::Rect(Rect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        }));
        let (part_width, part_height) = match part {
            ImageCrop::Rect(rect) => (own_width * rect.width, own_height * rect.height),
            ImageCrop::Transform([a, b, c, d, ..]) => {
                // The inverse maps each axis of the crop to a vector in picture pixels.
                let det = (a * d - b * c).abs();
                (
                    (d * own_width).hypot(b * own_height) / det,
                    (c * own_width).hypot(a * own_height) / det,
                )
            }
        };
        let (x, y) = (width / part_width, height / part_height);
        let (x, y) = match fit {
            ImageFit::Stretch => (x, y),
            ImageFit::Cover => (x.max(y), x.max(y)),
            ImageFit::Contain => (x.min(y), x.min(y)),
        };
        let cropped = Rect {
            x: (width - part_width * x) / 2.,
            y: (height - part_height * y) / 2.,
            width: part_width * x,
            height: part_height * y,
        };
        let map = match part {
            ImageCrop::Rect(rect) => {
                let left = cropped.x - rect.x * own_width * x;
                let top = cropped.y - rect.y * own_height * y;
                Transform::from_row(x, 0., 0., y, left, top)
            }
            ImageCrop::Transform([a, b, c, d, tx, ty]) => {
                Transform::from_translate(cropped.x, cropped.y)
                    .pre_scale(cropped.width, cropped.height)
                    .pre_concat(Transform::from_row(a, b, c, d, tx, ty))
                    .pre_scale(1. / own_width, 1. / own_height)
            }
        };
        let shown = geometry::intersect(cropped, self.covered(map));
        (map, shown.unwrap_or_default())
    }

    pub(crate) fn bounds(&self) -> Rect {
        let (width, height) = self.size();
        Rect {
            width,
            height,
            ..Rect::default()
        }
    }

    /// Where the whole picture lies once mapped.
    fn covered(&self, map: Transform) -> Rect {
        if map.kx != 0. || map.ky != 0. || map.sx < 0. || map.sy < 0. {
            return geometry::cover(map, self.bounds());
        }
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
    pub fn picture_rect(&self, source: &Source, width: f32, height: f32) -> Option<Rect> {
        let (_, image, fit, crop) = placement(&self.images, source)?;
        let (map, _) = image.place(fit, crop, width, height);
        Some(image.covered(map))
    }
}
