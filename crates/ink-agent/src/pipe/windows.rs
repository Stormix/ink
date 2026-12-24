//! Named pipes that only the current Windows user can open.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;
use std::time::Duration;

use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_PIPE_BUSY, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, OWNER_SECURITY_INFORMATION, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const ROOT: &str = r"\\.\pipe\";

pub type Incoming = NamedPipeServer;

/// All users share one list of pipes, so the names say whose they are.
pub fn scope() -> io::Result<String> {
    Ok(format!("ink.{}.", user_sid()?))
}

pub fn address(prefix: &str) -> io::Result<String> {
    Ok(format!("{ROOT}{prefix}{}", uuid::Uuid::new_v4().simple()))
}

pub fn list(prefix: &str) -> io::Result<Vec<String>> {
    Ok(std::fs::read_dir(ROOT)?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with(prefix))
        .map(|name| format!("{ROOT}{name}"))
        .collect())
}

pub struct Listener {
    name: String,
    next: NamedPipeServer,
}

impl Listener {
    /// Call it inside a Tokio runtime.
    pub fn bind(name: &str) -> io::Result<Self> {
        Ok(Self {
            name: name.to_owned(),
            next: listen(name, true)?,
        })
    }

    pub async fn accept(&mut self) -> Incoming {
        loop {
            let connected = self.next.connect().await;
            // Listen again before serving this client, so the name never disappears.
            let replacement = loop {
                match listen(&self.name, false) {
                    Ok(pipe) => break pipe,
                    Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
                }
            };
            let current = std::mem::replace(&mut self.next, replacement);
            if connected.is_ok() {
                return current;
            }
        }
    }
}

fn listen(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    let sid = user_sid()?;
    let sddl = wide(&format!("O:{sid}D:P(A;;GA;;;{sid})"));
    let mut descriptor = Local(null_mut());
    // SAFETY: `sddl` is NUL-terminated and `descriptor` owns the returned allocation.
    let parsed = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor.0,
            null_mut(),
        )
    };
    if parsed == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY: `attributes` and its descriptor outlive the call, which copies them.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
    }
}

pub async fn connect(name: &str) -> io::Result<NamedPipeClient> {
    let client = loop {
        match ClientOptions::new().open(name) {
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            result => break result?,
        }
    };
    // Another account can create a pipe with a matching name, so check who owns it.
    if owner_sid(client.as_raw_handle())? != user_sid()? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the pipe belongs to another Windows user",
        ));
    }
    Ok(client)
}

fn owner_sid(handle: HANDLE) -> io::Result<String> {
    let mut owner: PSID = null_mut();
    let mut descriptor = Local(null_mut());
    // SAFETY: `handle` is open, and `owner` points into `descriptor`, which outlives its use.
    unsafe {
        let status = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor.0,
        );
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        sid_string(owner)
    }
}

fn user_sid() -> io::Result<String> {
    // SAFETY: the token is closed on every path, and `buffer` is aligned for TOKEN_USER
    // and large enough for the size the first call reports.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Token(token);
        let mut size = 0;
        GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut size);
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        if GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        sid_string((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// # Safety
/// `sid` must point to a valid security identifier.
unsafe fn sid_string(sid: PSID) -> io::Result<String> {
    let mut text: *mut u16 = null_mut();
    // SAFETY: the caller guarantees `sid`; the result is NUL-terminated and freed by `Local`.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let _owned = Local(text.cast());
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        Ok(String::from_utf16_lossy(std::slice::from_raw_parts(
            text, length,
        )))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from an API that documents LocalFree as its release.
            unsafe { LocalFree(self.0) };
        }
    }
}

struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the token handle.
        unsafe { CloseHandle(self.0) };
    }
}
