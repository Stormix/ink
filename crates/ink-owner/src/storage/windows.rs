use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

const SHARE_READ: u32 = 1;
const SHARE_DELETE: u32 = 4;
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;

pub const BUSY: &[i32] = &[SHARING_VIOLATION, LOCK_VIOLATION];
/// The drive is not ready, is unplugged, or its network share does not answer.
pub const UNREACHABLE: &[i32] = &[21, 53, 55, 59, 64, 67, 1167, 1222, 1231];
pub const DENIED: &str =
    "Windows refused access. The file may be read-only or in use by another program.";

/// Stored in recovery files and the library, so its meaning must not change.
pub fn modified(meta: &Metadata) -> u64 {
    meta.last_write_time()
}

/// Opens a file so that nobody can write into it while the handle is held.
pub fn hold(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ | SHARE_DELETE)
        .open(path)
}

/// Whether trying again shortly may work.
pub fn may_pass(error: &io::Error) -> bool {
    error.raw_os_error() == Some(SHARING_VIOLATION) || error.kind() == ErrorKind::PermissionDenied
}
