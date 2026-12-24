//! Unix domain sockets in a folder that only the current user can enter.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::{UnixListener, UnixStream};

const LOCK: &str = ".lock";

pub type Incoming = UnixStream;

/// The folder already belongs to one user, so names need nothing more.
pub fn scope() -> io::Result<String> {
    Ok(String::new())
}

pub fn address(prefix: &str) -> io::Result<String> {
    // macOS allows 103 bytes for the whole path, and the folder takes 53 of them.
    let id = uuid::Uuid::new_v4().simple().to_string();
    let path = folder()?.join(format!("{prefix}{}", &id[..16]));
    path.into_os_string()
        .into_string()
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "the socket folder is not UTF-8"))
}

pub fn list(prefix: &str) -> io::Result<Vec<String>> {
    Ok(fs::read_dir(folder()?)?
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(prefix) && !name.ends_with(LOCK))
        })
        .filter_map(|entry| entry.path().into_os_string().into_string().ok())
        .collect())
}

/// A socket's file outlives a process that crashes. The locked file beside it does not stay locked,
/// which tells a later start that both can go.
pub struct Listener {
    socket: UnixListener,
    name: String,
    _lock: File,
}

impl Listener {
    /// Call it inside a Tokio runtime.
    pub fn bind(name: &str) -> io::Result<Self> {
        sweep(&folder()?);
        let lock = File::create_new(lock_of(name))?;
        lock.try_lock()?;
        let listener = Self {
            socket: UnixListener::bind(name)?,
            name: name.to_owned(),
            _lock: lock,
        };
        fs::set_permissions(name, Permissions::from_mode(0o600))?;
        Ok(listener)
    }

    pub async fn accept(&mut self) -> Incoming {
        loop {
            match self.socket.accept().await {
                // The folder keeps other accounts out, except for root.
                Ok((stream, _)) if is_ours(&stream).unwrap_or(false) => return stream,
                Ok(_) => {}
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.name);
        let _ = fs::remove_file(lock_of(&self.name));
    }
}

pub async fn connect(name: &str) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(name).await?;
    if !is_ours(&stream)? {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "the socket belongs to another user",
        ));
    }
    Ok(stream)
}

fn is_ours(stream: &UnixStream) -> io::Result<bool> {
    Ok(stream.peer_cred()?.uid() == user())
}

fn user() -> u32 {
    // SAFETY: it has no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

/// Refuses a folder that anyone else could enter, rather than repairing it.
fn folder() -> io::Result<PathBuf> {
    let folder = cache()?.join("ink");
    match DirBuilder::new().mode(0o700).create(&folder) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    let meta = fs::symlink_metadata(&folder)?;
    if !meta.is_dir() || meta.uid() != user() || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            format!("{} is not private to the current user", folder.display()),
        ));
    }
    Ok(folder)
}

/// The user's own cache folder. Harnesses change TMPDIR and HOME, but every process of the user gets
/// the same answer from the system.
fn cache() -> io::Result<PathBuf> {
    let mut path = vec![0_u8; libc::PATH_MAX as usize];
    // SAFETY: `path` is valid for writes of the length passed with it.
    let length = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            path.as_mut_ptr().cast(),
            path.len(),
        )
    };
    if length == 0 || length > path.len() {
        return Err(io::Error::last_os_error());
    }
    // The length counts the final zero.
    path.truncate(length - 1);
    Ok(OsString::from_vec(path).into())
}

fn lock_of(name: &str) -> PathBuf {
    format!("{name}{LOCK}").into()
}

/// Removes what crashed owners left behind.
fn sweep(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(name) = path.to_str().and_then(|path| path.strip_suffix(LOCK)) else {
            continue;
        };
        if let Ok(lock) = File::open(&path)
            && lock.try_lock().is_ok()
        {
            let _ = fs::remove_file(name);
            let _ = fs::remove_file(&path);
        }
    }
}
