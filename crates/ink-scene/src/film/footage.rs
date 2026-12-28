//! Plays video fills in step with an export, one picture for each frame.

use super::{
    FilmError, Guard, Scratch,
    clock::Clock,
    process::{Process, command},
};
use crate::{Image, Scene};
use ink_model::{Asset, Document};
use std::{
    fs,
    io::{self, BufReader, Read},
    path::Path,
    process::{ChildStdout, Stdio},
    sync::Arc,
};

/// The same limits as on the canvas, except that these are sharper.
const MOST_CLIPS: usize = 4;
const SIDE: u32 = 1920;

pub(super) struct Footage(Vec<Clip>);

struct Clip {
    asset: String,
    pictures: BufReader<ChildStdout>,
    ended: bool,
    shown: Option<Arc<Image>>,
    // Dropped before the file, which it reads.
    _process: Process,
    _file: Scratch,
}

impl Footage {
    /// Every video starts with the clock and loops. Each `step`th frame gets a picture.
    pub fn open(
        document: &Document,
        scene: &Scene,
        tool: Option<&Path>,
        clock: &Clock,
        step: u32,
        guard: &Guard,
        warnings: &mut Vec<String>,
    ) -> Result<Self, FilmError> {
        let videos = scene.videos();
        let mut clips = Vec::new();
        if videos.is_empty() {
            return Ok(Self(clips));
        }
        let Some(tool) = tool else {
            warnings.push("Videos show their first frame, because ffmpeg wasn’t found".into());
            return Ok(Self(clips));
        };
        if videos.len() > MOST_CLIPS {
            warnings.push(format!(
                "Only {MOST_CLIPS} videos can play at once. The others show their first frame"
            ));
        }
        for id in videos.iter().take(MOST_CLIPS) {
            if let Some(asset) = document.assets.get(id) {
                clips.push(Clip::open(id, asset, tool, clock, step, guard)?);
            }
        }
        Ok(Self(clips))
    }

    /// Moves every video on by one picture and puts it in a scene.
    pub fn show(&mut self, scene: &mut Scene) {
        for clip in &mut self.0 {
            clip.advance();
            if let Some(picture) = &clip.shown {
                scene.set_frame(&clip.asset, picture.clone());
            }
        }
    }

    pub fn report(&self, warnings: &mut Vec<String>) {
        if self.0.iter().any(|clip| clip.ended) {
            warnings.push("ffmpeg couldn’t read all of a video, so its last picture stays".into());
        }
    }
}

impl Clip {
    fn open(
        id: &str,
        asset: &Asset,
        tool: &Path,
        clock: &Clock,
        step: u32,
        guard: &Guard,
    ) -> Result<Self, FilmError> {
        let (extension, format) = match asset.mime.as_str() {
            "video/webm" => ("webm", "matroska"),
            _ => ("mp4", "mov"),
        };
        let file = Scratch::new(extension)?;
        fs::write(file.path(), &asset.data[..])
            .map_err(|error| format!("Could not copy a video: {error}"))?;
        let mut ffmpeg = command(tool);
        // The file comes from a design, so it may not name other files or addresses.
        ffmpeg
            .args(["-protocol_whitelist", "file", "-stream_loop", "-1"])
            .args(["-threads", "2", "-f", format, "-i"])
            .arg(file.path())
            .args([
                "-map",
                "0:v:0",
                "-ss",
                &format!("{:.4}", clock.start / 1000.),
            ])
            .arg("-vf")
            .arg(format!(
                "fps={}/{step},scale=w='min({SIDE},iw)':h='min({SIDE},ih)':\
                 force_original_aspect_ratio=decrease",
                clock.fps
            ))
            .args(["-f", "image2pipe", "-c:v", "ppm", "-pix_fmt", "rgb24"])
            .arg("pipe:1")
            .stdout(Stdio::piped());
        let mut process = Process::start(ffmpeg, guard, None)?;
        let pictures = process
            .stdout
            .take()
            .ok_or("ffmpeg has no output".to_owned())?;
        Ok(Self {
            asset: id.into(),
            pictures: BufReader::with_capacity(1 << 20, pictures),
            ended: false,
            shown: None,
            _process: process,
            _file: file,
        })
    }

    fn advance(&mut self) {
        if self.ended {
            return;
        }
        match picture(&mut self.pictures) {
            Some(picture) => self.shown = Some(Arc::new(picture)),
            None => self.ended = true,
        }
    }
}

/// The next picture of a stream in the PPM format, which starts each one with its size.
fn picture(from: &mut impl Read) -> Option<Image> {
    if word(from).ok()? != "P6" {
        return None;
    }
    let mut number = || word(from).ok()?.parse::<u32>().ok();
    let (width, height, most) = (number()?, number()?, number()?);
    if !(1..=SIDE).contains(&width) || !(1..=SIDE).contains(&height) || most != 255 {
        return None;
    }
    let mut rgb = vec![0; width as usize * height as usize * 3];
    from.read_exact(&mut rgb).ok()?;
    let rgba = rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]);
    Image::from_rgba(width, height, rgba.collect())
}

/// Reads up to the space after a word, and that space.
fn word(from: &mut impl Read) -> io::Result<String> {
    let mut word = String::new();
    loop {
        let mut byte = [0];
        from.read_exact(&mut byte)?;
        if !byte[0].is_ascii_whitespace() {
            word.push(char::from(byte[0]));
        } else if !word.is_empty() {
            return Ok(word);
        }
        if word.len() > 16 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}
