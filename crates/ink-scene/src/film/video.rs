//! MP4 and WebM, encoded by ffmpeg from frames that go straight to it.

use super::{
    FilmError, FilmFormat, FilmLimits, Scratch,
    frames::{Reel, Stage},
    process::{Process, command},
};
use std::{io::Write, path::Path, process::Stdio};

pub(super) const MISSING: &str = "MP4 and WebM need ffmpeg, which Ink couldn’t find on this \
                                  computer. Install it, or choose GIF or Lottie";

/// Encoders and their settings, best first.
const MP4: &[(&str, &[&str])] = &[
    ("libx264", &["-preset", "medium", "-crf", "18"]),
    ("h264_videotoolbox", &["-q:v", "70"]),
    ("h264_mf", &["-rate_control", "quality", "-quality", "85"]),
    ("libopenh264", &["-b:v", "12M"]),
];
const WEBM: &[(&str, &[&str])] = &[
    (
        "libvpx-vp9",
        &[
            "-crf",
            "24",
            "-b:v",
            "0",
            "-row-mt",
            "1",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
            "-auto-alt-ref",
            "0",
        ],
    ),
    (
        "libvpx",
        &["-crf", "10", "-b:v", "12M", "-auto-alt-ref", "0"],
    ),
];

pub(super) fn write(
    tool: &Path,
    format: FilmFormat,
    stage: &Stage,
    reel: &mut Reel,
    limits: &FilmLimits,
    progress: &(dyn Fn(u32, u32) + Sync),
    file: &Scratch,
) -> Result<(), FilmError> {
    let (encoder, settings) = encoder(tool, format)?;
    let [width, height] = stage.size.map(|side| side as usize);
    let [wide, high] = [width, height].map(|side| side.next_multiple_of(2));
    let is_clear = format == FilmFormat::WebM && stage.background.is_none();
    let pixels = if is_clear { "yuva420p" } else { "yuv420p" };
    let threads = std::thread::available_parallelism().map_or(2, usize::from);

    let mut ffmpeg = command(tool);
    ffmpeg
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{wide}x{high}"))
        .args(["-r", &reel.clock.fps.to_string(), "-i", "pipe:0", "-an"])
        .args(["-c:v", encoder])
        .args(settings)
        .args(["-threads", &threads.clamp(1, 8).to_string()])
        .arg("-vf")
        .arg(format!(
            "scale=out_color_matrix=bt709:out_range=tv,format={pixels}"
        ))
        .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
        .args(["-color_trc", "bt709", "-color_range", "tv"]);
    if format == FilmFormat::Mp4 {
        ffmpeg.args(["-movflags", "+faststart", "-f", "mp4"]);
    } else {
        ffmpeg.args(["-f", "webm"]);
    }
    ffmpeg.arg("-y").arg(file.path()).stdin(Stdio::piped());

    let output = (file.path().to_owned(), limits.bytes);
    let mut process = Process::start(ffmpeg, reel.guard, Some(output))?;
    let mut pipe = process.stdin.take();
    let total = reel.clock.frames;
    // ffmpeg closes the pipe when something is wrong, and `finish` has the reason.
    let mut closed = false;
    let drawn = reel.run(
        1,
        |scene| stage.draw(scene).map(|rows| even(rows, width, height)),
        |frame, rows| {
            closed = pipe
                .as_mut()
                .is_none_or(|pipe| pipe.write_all(&rows).is_err());
            if closed {
                return Err(FilmError::Failed("ffmpeg stopped early".into()));
            }
            progress(frame + 1, total);
            Ok(())
        },
    );
    drop(pipe);
    match drawn {
        Err(error) if !closed => Err(error),
        Err(error) => process.finish().and(Err(error)),
        Ok(()) => process.finish(),
    }
}

/// Repeats the last row and column of an odd size, since these codecs share color between pairs.
fn even(rows: Vec<u8>, width: usize, height: usize) -> Vec<u8> {
    if width % 2 == 0 && height % 2 == 0 {
        return rows;
    }
    let mut out = Vec::with_capacity((width + 1) * (height + 1) * 4);
    for row in rows.chunks_exact(width * 4) {
        out.extend_from_slice(row);
        if width % 2 == 1 {
            out.extend_from_slice(&row[row.len() - 4..]);
        }
    }
    if height % 2 == 1 {
        let stride = width.next_multiple_of(2) * 4;
        out.extend_from_within(out.len() - stride..);
    }
    out
}

fn encoder(
    tool: &Path,
    format: FilmFormat,
) -> Result<(&'static str, &'static [&'static str]), FilmError> {
    let list = command(tool)
        .arg("-encoders")
        .stdout(Stdio::piped())
        .output()
        .map_err(|error| format!("ffmpeg could not start: {error}"))?;
    let list = String::from_utf8_lossy(&list.stdout);
    let names: Vec<_> = list
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    let (known, codec) = match format {
        FilmFormat::WebM => (WEBM, "VP9 or VP8"),
        _ => (MP4, "H.264"),
    };
    let found = known.iter().find(|(name, _)| names.contains(name));
    found.copied().ok_or_else(|| {
        FilmError::Failed(format!(
            "The ffmpeg at {} can’t write {codec}. Install a full build, or choose another format",
            tool.display()
        ))
    })
}
