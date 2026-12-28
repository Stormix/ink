//! Video files, which are assets that an image paint can use together with a poster.

/// The asset type of a video, or `None` for any other file. The first 12 bytes are enough.
pub fn video_mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some("video/webm");
    }
    if data.get(4..8)? != b"ftyp" {
        return None;
    }
    // Photos and sound use the same container under brands of their own.
    match data.get(8..12)? {
        b"qt  " => Some("video/quicktime"),
        b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" | b"avif"
        | b"avis" | b"crx " | b"M4A " | b"M4B " => None,
        _ => Some("video/mp4"),
    }
}

pub fn is_video_mime(mime: &str) -> bool {
    matches!(mime, "video/mp4" | "video/quicktime" | "video/webm")
}
