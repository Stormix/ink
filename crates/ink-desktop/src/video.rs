//! Video fills: reading files, finding their posters and playing them on the canvas.
//!
//! Rune's player only draws to the GPU, and Ink paints its canvas on the CPU, so playback asks for
//! stills in short runs that each decode straight through.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, OnceLock},
    thread,
};

use ink_model::{Asset, Document, is_video_mime, video_mime};
use ink_scene::{Image, Scene};
use rune::{MediaStream, Thumbnail, Thumbnails, probe_media};

/// More than this is refused before it is read, as for images.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
const POSTER_SIDE: u32 = 1920;

/// Videos that play at once. Others on the page keep showing their poster.
const MOST_CLIPS: usize = 4;
const MOST_RATE: f64 = 30.;
/// Frames in a run. Each clip holds the run that shows and the one after it.
const RUN: usize = 30;
/// The longest side of a frame, alone and next to other videos. Together with the limits above
/// this keeps decoded frames under about 220 MB.
const SIDE_ALONE: u32 = 960;
const SIDE_SHARED: u32 = 480;

pub struct Clip {
    pub asset: Asset,
    pub poster: Asset,
    pub size: [f32; 2],
}

/// Blocking.
pub fn read(path: &Path) -> Result<Clip, String> {
    let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !about.is_file() || about.len() > MOST_BYTES {
        return Err("Choose a video file up to 64 MB".into());
    }
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    let mime = video_mime(&data).ok_or("Ink can use MP4, MOV and WebM videos")?;
    let asset = Asset {
        mime: mime.into(),
        data: data.into(),
    };
    let (poster, still) = poster(&asset)?;
    let natural = probe_media(stream(&asset)).ok();
    let (width, height) = natural.and_then(|info| info.natural_size).unwrap_or(still);
    Ok(Clip {
        asset,
        poster,
        size: [width as f32, height as f32],
    })
}

/// Blocking. Replaces the placeholders an import left for videos without a poster, and describes
/// the videos this computer can't decode.
pub fn fill_posters(document: &mut Document) -> Vec<String> {
    let mut found = Vec::new();
    let mut failed = 0;
    for (id, asset) in &document.assets {
        let still = ink_pen::poster_id(id);
        let waits = document
            .assets
            .get(&still)
            .is_some_and(ink_pen::is_placeholder);
        if !is_video_mime(&asset.mime) || !waits {
            continue;
        }
        match poster(asset) {
            Ok((poster, _)) => found.push((still, poster)),
            Err(_) => failed += 1,
        }
    }
    document.assets.extend(found);
    match failed {
        0 => vec![],
        _ => vec![format!(
            "This computer couldn’t decode {failed} of the videos, so a placeholder stands in"
        )],
    }
}

/// The first frame, and its size.
fn poster(video: &Asset) -> Result<(Asset, (u32, u32)), String> {
    let batch = Thumbnails::request(stream(video))
        .at(0.)
        .max_size(POSTER_SIDE)
        .start();
    batch.wait();
    let frame = batch.frame(0).ok_or("The video has no pictures")?;
    if let Some(error) = frame.error() {
        return Err(format!("This computer can’t decode the video: {error}"));
    }
    let picture = frame.pixels().to_rgba();
    let (width, height, rgba) = picture.ok_or("The video has no pictures")?;
    let still = ink_scene::still(width, height, &rgba).ok_or("The video has no pictures")?;
    Ok((still, (width, height)))
}

fn stream(video: &Asset) -> MediaStream {
    let extension = match video.mime.as_str() {
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        _ => "mp4",
    };
    MediaStream::from_bytes(video.data.clone(), video.mime.clone(), extension)
}

/// The videos of a page while its motion plays. Dropping it stops the decoding.
#[derive(Default)]
pub struct Reel(BTreeMap<String, Playing>);

struct Playing {
    data: Arc<[u8]>,
    stream: MediaStream,
    /// Set once the file was read. `None` inside when it can't play.
    timing: Arc<OnceLock<Option<Timing>>>,
    /// Decoded or decoding frames by the number of their run.
    runs: BTreeMap<usize, Thumbnails>,
    shown: Option<(usize, Arc<Image>)>,
}

#[derive(Clone, Copy)]
struct Timing {
    frames: usize,
    rate: f64,
}

impl Timing {
    fn frame(self, seconds: f64) -> usize {
        (seconds.max(0.) * self.rate) as usize % self.frames
    }
}

impl Reel {
    /// Puts the frames of this moment in a scene. Every video starts with the clock and loops.
    /// Late frames are skipped, so a slow decoder never slows the clock down.
    pub fn show(&mut self, scene: &mut Scene, document: &Document, ms: f64) {
        let wanted: Vec<_> = scene
            .videos()
            .iter()
            .filter_map(|id| Some((id.clone(), document.assets.get(id)?)))
            .take(MOST_CLIPS)
            .collect();
        self.0.retain(|id, clip| {
            let mut same = wanted.iter().filter(|(wanted, _)| wanted == id);
            same.any(|(_, asset)| Arc::ptr_eq(&asset.data, &clip.data))
        });
        let side = if wanted.len() > 1 {
            SIDE_SHARED
        } else {
            SIDE_ALONE
        };
        for (id, asset) in wanted {
            let clip = self
                .0
                .entry(id.clone())
                .or_insert_with(|| Playing::new(asset));
            if let Some(frame) = clip.frame(ms / 1000., side) {
                scene.set_frame(&id, frame);
            }
        }
    }
}

impl Reel {
    /// Whether the frames of this moment are still being decoded.
    pub fn is_late(&self, ms: f64) -> bool {
        self.0.values().any(|clip| clip.is_late(ms / 1000.))
    }
}

impl Playing {
    fn is_late(&self, seconds: f64) -> bool {
        let Some(timing) = self.timing.get() else {
            return true;
        };
        timing.is_some_and(|timing| {
            let shown = self.shown.as_ref().map(|(frame, _)| *frame);
            shown != Some(timing.frame(seconds))
        })
    }

    fn new(asset: &Asset) -> Self {
        let stream = stream(asset);
        let timing = Arc::new(OnceLock::new());
        let (source, out) = (stream.clone(), timing.clone());
        let probe = move || {
            out.set(measure(source)).ok();
        };
        if thread::Builder::new()
            .name("video details".into())
            .spawn(probe)
            .is_err()
        {
            timing.set(None).ok();
        }
        Self {
            data: asset.data.clone(),
            stream,
            timing,
            runs: BTreeMap::new(),
            shown: None,
        }
    }

    /// The newest decoded frame that is due, or the last one while the decoder catches up.
    fn frame(&mut self, seconds: f64, side: u32) -> Option<Arc<Image>> {
        let timing = (*self.timing.get()?)?;
        let at = timing.frame(seconds);
        let (run, slot) = (at / RUN, at % RUN);
        let next = (run + 1) % timing.frames.div_ceil(RUN);
        self.runs.retain(|known, _| *known == run || *known == next);
        for wanted in [run, next] {
            self.runs.entry(wanted).or_insert_with(|| {
                let first = wanted * RUN;
                let frames = first..(first + RUN).min(timing.frames);
                // The middle of a frame can't round into the one before it.
                let times = frames.map(|frame| (frame as f64 + 0.5) / timing.rate);
                Thumbnails::request(self.stream.clone())
                    .times(times)
                    .max_size(side)
                    .start()
            });
        }
        let frames = self.runs.get(&run)?.frames();
        let due = frames.iter().enumerate().take(slot + 1);
        let ready = due.rev().find(|(_, frame)| frame.is_ready());
        if let Some((slot, frame)) = ready {
            let number = run * RUN + slot;
            if self
                .shown
                .as_ref()
                .is_none_or(|(shown, _)| *shown != number)
                && let Some(picture) = picture(frame)
            {
                self.shown = Some((number, Arc::new(picture)));
            }
        }
        self.shown.as_ref().map(|(_, picture)| picture.clone())
    }
}

fn measure(source: MediaStream) -> Option<Timing> {
    let info = probe_media(source).ok()?;
    let rate = info
        .frame_duration
        .map_or(MOST_RATE, |seconds| 1. / seconds)
        .clamp(1., MOST_RATE);
    let frames = (info.duration? * rate).round().max(1.) as usize;
    Some(Timing { frames, rate })
}

fn picture(frame: &Thumbnail) -> Option<Image> {
    let (width, height, rgba) = frame.pixels().to_rgba()?;
    Image::from_rgba(width, height, rgba)
}
