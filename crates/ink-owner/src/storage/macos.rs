use std::fs::{File, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const EBUSY: i32 = 16;

pub const BUSY: &[i32] = &[EBUSY];
/// The drive was unplugged, or its network share does not answer: ENXIO, ENODEV, ENETDOWN,
/// ENETUNREACH, ENOTCONN, ETIMEDOUT, EHOSTDOWN, EHOSTUNREACH and ESTALE.
pub const UNREACHABLE: &[i32] = &[6, 19, 50, 51, 57, 60, 64, 65, 70];
pub const DENIED: &str = "macOS refused access. The file may be read-only, or Ink may need permission for its folder in System Settings, under Privacy & Security.";

/// Nanoseconds since 1970. Stored in recovery files and the library, so its meaning must not change.
pub fn modified(meta: &Metadata) -> u64 {
    (meta.mtime() as u64)
        .wrapping_mul(1_000_000_000)
        .wrapping_add(meta.mtime_nsec() as u64)
}

/// Opens a file. macOS cannot keep other programs from writing into it.
pub fn hold(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Whether trying again shortly may work.
pub fn may_pass(error: &io::Error) -> bool {
    error.raw_os_error() == Some(EBUSY)
}
