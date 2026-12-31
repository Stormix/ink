//! Image work shared by the save dialog and the inspector. No window or controls needed.

#[path = "image/batch.rs"]
pub mod batch;

use ink_scene::{ImageFormat, PictureError, PictureStep, Scene, deck, film::Cancel};
use std::{
    io::{self, Read, Write},
    path::Path,
    sync::{Arc, Weak},
};

/// Four million pixels need 16 MB for the base canvas, before effects and encoding.
const MEASURE_PIXELS: u64 = 4_000_000;
const PREVIEW_EDGE: u32 = 320;

pub fn auto_measure((width, height): (u32, u32)) -> bool {
    u64::from(width) * u64::from(height) <= MEASURE_PIXELS
}

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub scale: f32,
    pub background: Option<[u8; 3]>,
}

/// Posing can replace a scene without changing the saved revision. A weak reference
/// distinguishes those poses without keeping an old design alive in the inspector.
#[derive(Clone)]
pub struct SceneId(pub Weak<Scene>);

impl PartialEq for SceneId {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

#[derive(Clone, PartialEq)]
pub struct Key {
    pub tab: u64,
    pub page: String,
    pub revision: u64,
    pub scene: SceneId,
    pub ids: Vec<String>,
    /// None for SVG or a selection thumbnail without raster measurement.
    pub format: Option<ImageFormat>,
    pub look: Look,
}

pub struct ImagePreview {
    pub picture: deck::Picture,
    pub pixels: (u32, u32),
    pub bytes: Option<usize>,
}

type PreviewResult = Result<Arc<ImagePreview>, String>;

#[derive(Default)]
pub struct Previews {
    active: Option<Cancel>,
    ready: Option<PreviewResult>,
    requested: Option<Key>,
}

impl Previews {
    pub fn pause(&self) {
        if let Some(cancel) = &self.active {
            cancel.cancel();
        }
    }

    /// Only the newest request survives. Keep the worker slot until cancellation is acknowledged.
    pub fn request(&mut self, key: &Key) -> Option<Cancel> {
        if self.requested.as_ref() != Some(key) {
            self.pause();
            self.ready = None;
            self.requested = Some(key.clone());
        }
        if self.active.is_some() || self.ready.is_some() {
            return None;
        }
        let cancel = Cancel::default();
        self.active = Some(cancel.clone());
        Some(cancel)
    }

    pub fn finish(&mut self, key: Key, current: Option<&Key>, result: PreviewResult) {
        if self.active.take().is_some_and(|stop| !stop.is_cancelled())
            && current == Some(&key)
            && self.requested.as_ref() == Some(&key)
        {
            self.ready = Some(result);
        }
    }

    pub fn read(&self, key: &Key) -> Option<PreviewResult> {
        let result = self.ready.as_ref()?;
        (self.requested.as_ref() == Some(key)).then(|| result.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageStep {
    Picture(PictureStep),
    Svg,
    Writing { written: usize, total: usize },
}

fn check(cancel: &Cancel) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        return Err(PictureError::Cancelled.into());
    }
    Ok(())
}

impl Key {
    pub fn preview(&self, cancel: &Cancel) -> anyhow::Result<Arc<ImagePreview>> {
        check(cancel)?;
        let scene = self.scene.0.upgrade().ok_or(PictureError::Cancelled)?;
        let format = self.format.unwrap_or(ImageFormat::Png);
        let ids: Vec<_> = self.ids.iter().map(String::as_str).collect();
        let Look { scale, background } = self.look;
        let pixels =
            ink_scene::picture_size(&scene, &ids, format, scale).map_err(anyhow::Error::msg)?;
        check(cancel)?;
        let picture =
            ink_scene::picture_thumbnail(&scene, &ids, format, scale, background, PREVIEW_EDGE)
                .map_err(anyhow::Error::msg)?;
        check(cancel)?;
        let bytes = if self.format.is_some() && auto_measure(pixels) {
            Some(self.look.raster_bytes(&scene, &ids, format, cancel)?)
        } else {
            None
        };
        Ok(Arc::new(ImagePreview {
            picture,
            pixels,
            bytes,
        }))
    }

    pub fn save(
        &self,
        document: &ink_model::Document,
        scene: &Scene,
        path: &Path,
        cancel: &Cancel,
        mut progress: impl FnMut(ImageStep),
    ) -> anyhow::Result<(usize, Vec<String>)> {
        check(cancel)?;
        if path.try_exists()? {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        let ids: Vec<_> = self.ids.iter().map(String::as_str).collect();
        let Look { scale, background } = self.look;
        let (bytes, warnings) = match self.format {
            Some(format) => {
                let made = ink_scene::picture_with_progress(
                    scene,
                    &ids,
                    format,
                    scale,
                    background,
                    cancel,
                    |step| progress(ImageStep::Picture(step)),
                )?;
                (made.bytes, made.warnings)
            }
            None => {
                progress(ImageStep::Svg);
                check(cancel)?;
                let made = self
                    .look
                    .svg(document, scene, &ids)
                    .map_err(anyhow::Error::msg)?;
                (made.markup.into_bytes(), made.warnings)
            }
        };
        write_new(path, &bytes, cancel, progress)?;
        Ok((bytes.len(), warnings))
    }
}

impl Look {
    pub fn raster_bytes(
        self,
        scene: &Scene,
        ids: &[&str],
        format: ImageFormat,
        cancel: &Cancel,
    ) -> anyhow::Result<usize> {
        let picture = ink_scene::picture_with_progress(
            scene,
            ids,
            format,
            self.scale,
            self.background,
            cancel,
            |_| {},
        )?;
        Ok(picture.bytes.len())
    }

    pub fn svg(
        self,
        document: &ink_model::Document,
        scene: &Scene,
        ids: &[&str],
    ) -> Result<ink_scene::Portable, String> {
        let standard = ink_scene::SvgOptions::default();
        let options = ink_scene::SvgOptions {
            raster_scale: standard.raster_scale.max(self.scale),
            background: self.background,
            ..standard
        };
        ink_scene::portable_svg(document, scene, ids, options)
    }
}

/// Only the private sibling is ever cleaned up. A competing save can win right
/// up to persist_noclobber, which places the complete file under its final name.
pub fn write_new(
    path: &Path,
    bytes: &[u8],
    cancel: &Cancel,
    mut progress: impl FnMut(ImageStep),
) -> anyhow::Result<()> {
    publish(path, cancel, |file| {
        let mut written = 0;
        let mut report = |written| {
            check(cancel)?;
            progress(ImageStep::Writing {
                written,
                total: bytes.len(),
            });
            check(cancel)
        };
        report(written)?;
        for chunk in bytes.chunks(1024 * 1024) {
            file.write_all(chunk)?;
            written += chunk.len();
            report(written)?;
        }
        Ok(())
    })
}

pub fn copy_new(path: &Path, mut source: impl Read, cancel: &Cancel) -> anyhow::Result<()> {
    publish(path, cancel, |file| {
        let mut chunk = vec![0; 1024 * 1024];
        loop {
            check(cancel)?;
            let count = source.read(&mut chunk)?;
            if count == 0 {
                return Ok(());
            }
            file.write_all(&chunk[..count])?;
        }
    })
}

fn publish(
    path: &Path,
    cancel: &Cancel,
    write: impl FnOnce(&mut std::fs::File) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    check(cancel)?;
    let folder = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut file = tempfile::Builder::new()
        .prefix(".ink-export-")
        .tempfile_in(folder)?;
    write(file.as_file_mut())?;
    let file = file.into_temp_path();
    check(cancel)?;
    file.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}
