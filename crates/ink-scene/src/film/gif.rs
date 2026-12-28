//! GIF, which Ink encodes itself. Only what changed since the last frame is stored.

use super::{
    FilmError, FilmLimits, Scratch,
    frames::{Reel, Stage},
};
use ::gif::{DisposalMethod, Encoder, Frame, Repeat};
use color_quant::NeuQuant;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufWriter, Write},
};

/// One of the 256 colors of a frame is for clear pixels.
const CLEAR: u8 = 255;
const COLORS: usize = 255;
/// From 1 for the best colors to 30 for the fastest.
const SPEED: i32 = 8;

pub(super) fn write(
    stage: &Stage,
    reel: &mut Reel,
    limits: &FilmLimits,
    progress: &(dyn Fn(u32, u32) + Sync),
    file: &Scratch,
    warnings: &mut Vec<String>,
) -> Result<(), FilmError> {
    let failed = |error: std::io::Error| FilmError::Failed(format!("Could not write: {error}"));
    let out = File::create(file.path()).map_err(failed)?;
    let mut movie = Movie::new(BufWriter::new(out), stage.size)?;
    let (total, fps) = (reel.clock.frames, u64::from(reel.clock.fps));
    // Rounding the end of each frame instead of its length keeps the whole on time.
    let end = |frame: u32| (u64::from(frame) * 100 + fps / 2) / fps;
    reel.run(
        1,
        |scene| stage.draw(scene),
        |frame, rows| {
            movie.push(rows, (end(frame + 1) - end(frame)) as u16)?;
            file.check_size(limits.bytes)?;
            progress(frame + 1, total);
            Ok(())
        },
    )?;
    if movie.finish()? {
        warnings.push("GIF pixels are either clear or solid, so soft edges became hard".into());
    }
    Ok(())
}

type Pixel = [u8; 4];

struct Movie<W: Write> {
    encoder: Encoder<W>,
    width: usize,
    /// What a player shows before the waiting frame.
    base: Vec<Pixel>,
    /// The next frame to write. How it ends depends on the one after it.
    waiting: Option<(Vec<Pixel>, u16)>,
    starts_clear: bool,
    softened: bool,
}

impl<W: Write> Movie<W> {
    fn new(out: W, [width, height]: [u32; 2]) -> Result<Self, FilmError> {
        let side = |side: u32| u16::try_from(side).map_err(|_| "The GIF is too large".to_owned());
        let mut encoder = Encoder::new(out, side(width)?, side(height)?, &[]).map_err(failed)?;
        encoder.set_repeat(Repeat::Infinite).map_err(failed)?;
        Ok(Self {
            encoder,
            width: width as usize,
            base: vec![[0; 4]; width as usize * height as usize],
            waiting: None,
            starts_clear: false,
            softened: false,
        })
    }

    fn push(&mut self, rows: Vec<u8>, delay: u16) -> Result<(), FilmError> {
        let mut softened = false;
        let pixels: Vec<Pixel> = rows
            .chunks_exact(4)
            .map(|p| {
                softened |= !matches!(p[3], 0 | 255);
                if p[3] < 128 {
                    [0; 4]
                } else {
                    [p[0], p[1], p[2], 255]
                }
            })
            .collect();
        self.softened |= softened;
        let Some((last, wait)) = self.waiting.take() else {
            self.starts_clear = pixels.iter().any(|pixel| pixel[3] == 0);
            self.waiting = Some((pixels, delay));
            return Ok(());
        };
        if last == pixels && wait.checked_add(delay).is_some() {
            self.waiting = Some((last, wait + delay));
            return Ok(());
        }
        // A GIF can only make solid pixels clear by wiping what was drawn last.
        let mut pairs = last.iter().zip(&pixels);
        let wipe = pairs.any(|(old, new)| old[3] > 0 && new[3] == 0);
        self.store(last, wait, wipe)?;
        self.waiting = Some((pixels, delay));
        Ok(())
    }

    fn store(&mut self, pixels: Vec<Pixel>, delay: u16, wipe: bool) -> Result<(), FilmError> {
        let height = pixels.len() / self.width;
        let area = if wipe {
            Some([0, 0, self.width, height])
        } else {
            changed(&self.base, &pixels, self.width)
        };
        // Something has to hold the time, even when nothing changed.
        let [left, top, right, bottom] = area.unwrap_or([0, 0, 1, 1]);
        let mut part = Vec::with_capacity((right - left) * (bottom - top));
        for y in top..bottom {
            for at in y * self.width + left..y * self.width + right {
                let same = pixels[at] == self.base[at];
                part.push(if same && !wipe { [0; 4] } else { pixels[at] });
            }
        }
        let (palette, buffer) = index(&part);
        let frame = Frame {
            delay,
            dispose: if wipe {
                DisposalMethod::Background
            } else {
                DisposalMethod::Keep
            },
            transparent: Some(CLEAR),
            left: left as u16,
            top: top as u16,
            width: (right - left) as u16,
            height: (bottom - top) as u16,
            palette: Some(palette),
            buffer: buffer.into(),
            ..Frame::default()
        };
        self.encoder.write_frame(&frame).map_err(failed)?;
        if wipe {
            self.base.fill([0; 4]);
        } else {
            self.base = pixels;
        }
        Ok(())
    }

    /// True when partly clear pixels had to become clear or solid.
    fn finish(mut self) -> Result<bool, FilmError> {
        if let Some((pixels, delay)) = self.waiting.take() {
            // The first frame follows this one, and needs an empty picture if it is partly clear.
            self.store(pixels, delay, self.starts_clear)?;
        }
        let mut out = self.encoder.into_inner().map_err(failed)?;
        out.flush()
            .map_err(|error| format!("Could not write: {error}"))?;
        Ok(self.softened)
    }
}

fn failed(error: ::gif::EncodingError) -> FilmError {
    FilmError::Failed(format!("Could not encode the GIF: {error}"))
}

/// Left, top, right and bottom around the pixels that differ.
fn changed(old: &[Pixel], new: &[Pixel], width: usize) -> Option<[usize; 4]> {
    let mut area: Option<[usize; 4]> = None;
    let rows = old.chunks_exact(width).zip(new.chunks_exact(width));
    for (y, (old, new)) in rows.enumerate() {
        let differs = |x: &usize| old[*x] != new[*x];
        let Some(first) = (0..width).find(differs) else {
            continue;
        };
        let last = (0..width).rev().find(differs).unwrap_or(first);
        let [left, top, right, _] = area.unwrap_or([first, y, last + 1, y + 1]);
        area = Some([left.min(first), top, right.max(last + 1), y + 1]);
    }
    area
}

/// A palette of 256 colors and the place of every pixel in it. Up to 255 colors stay exact.
fn index(pixels: &[Pixel]) -> (Vec<u8>, Vec<u8>) {
    let mut places: HashMap<Pixel, u8> = HashMap::new();
    let mut palette = Vec::with_capacity(256 * 3);
    let solid = || pixels.iter().filter(|pixel| pixel[3] > 0);
    let is_exact = solid().all(|pixel| {
        let next = places.len();
        if next < COLORS || places.contains_key(pixel) {
            places.entry(*pixel).or_insert_with(|| {
                palette.extend_from_slice(&pixel[..3]);
                next as u8
            });
            return true;
        }
        false
    });
    let quantizer = (!is_exact).then(|| {
        let samples: Vec<u8> = solid().flatten().copied().collect();
        places.clear();
        NeuQuant::new(SPEED, COLORS, &samples)
    });
    if let Some(quantizer) = &quantizer {
        palette = quantizer.color_map_rgb();
    }
    palette.resize(256 * 3, 0);
    let place = |pixel: &Pixel| {
        if pixel[3] == 0 {
            return CLEAR;
        }
        *places.entry(*pixel).or_insert_with(|| {
            let quantizer = quantizer.as_ref();
            quantizer.map_or(0, |colors| colors.index_of(pixel).min(COLORS - 1) as u8)
        })
    };
    let buffer = pixels.iter().map(place).collect();
    (palette, buffer)
}
