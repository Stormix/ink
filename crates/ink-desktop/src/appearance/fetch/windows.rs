use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};

use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

use super::{ADDRESS, INSECURE, REDIRECTED, REDIRECTS, SLOW, STEP, TOTAL, UNKNOWN, UNREACHABLE};
use crate::settings::tf;

const CHUNK: usize = 64 * 1024;

pub struct Address {
    secure: bool,
    host: Vec<u16>,
    port: u16,
    /// The path and query.
    path: Vec<u16>,
}

impl Address {
    pub fn parse(url: &str) -> Result<Self, String> {
        // The part after # is for browsers and is never sent.
        let url = url.trim().split('#').next().unwrap_or_default();
        if url.contains(char::is_control) {
            return Err(ADDRESS.into());
        }
        let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
        // A length of u32::MAX asks for a pointer into `url` instead of a copy.
        let mut parts = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as u32,
            dwHostNameLength: u32::MAX,
            dwUrlPathLength: u32::MAX,
            dwExtraInfoLength: u32::MAX,
            ..URL_COMPONENTS::default()
        };
        // SAFETY: `url` ends with a zero, and `parts` is a valid structure of the stated size.
        let parsed = unsafe { WinHttpCrackUrl(url.as_ptr(), 0, ICU_REJECT_USERPWD, &mut parts) };
        let web = [WINHTTP_INTERNET_SCHEME_HTTP, WINHTTP_INTERNET_SCHEME_HTTPS];
        if parsed == 0 || !web.contains(&parts.nScheme) || parts.dwHostNameLength == 0 {
            return Err(ADDRESS.into());
        }
        // SAFETY: WinHttpCrackUrl set these pointers and lengths to parts of `url`, still alive.
        let (host, path, query) = unsafe {
            (
                part(parts.lpszHostName, parts.dwHostNameLength),
                part(parts.lpszUrlPath, parts.dwUrlPathLength),
                part(parts.lpszExtraInfo, parts.dwExtraInfoLength),
            )
        };
        let slash = (!path.starts_with(&[u16::from(b'/')])).then_some(u16::from(b'/'));
        Ok(Self {
            secure: parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS,
            host: host.iter().copied().chain([0]).collect(),
            port: parts.nPort,
            path: slash
                .into_iter()
                .chain(path.iter().chain(query).copied())
                .chain([0])
                .collect(),
        })
    }
}

/// # Safety
/// A `text` that is not null must point to `length` characters that outlive the result.
unsafe fn part<'a>(text: *const u16, length: u32) -> &'a [u16] {
    if text.is_null() {
        return &[];
    }
    // SAFETY: the caller guarantees it.
    unsafe { std::slice::from_raw_parts(text, length as usize) }
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() {
            return Err(failure());
        }
        Ok(Self(handle))
    }

    fn set(&self, option: u32, value: u32) -> Result<(), String> {
        // SAFETY: every option used here takes a u32, which WinHTTP copies.
        check(unsafe {
            WinHttpSetOption(
                self.0,
                option,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this is the only owner, and no call is using the handle.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(succeeded: i32) -> Result<(), String> {
    if succeeded == 0 {
        return Err(failure());
    }
    Ok(())
}

/// Explains the WinHTTP call that just failed on this thread.
fn failure() -> String {
    // SAFETY: only reads this thread's last error.
    match unsafe { GetLastError() } {
        ERROR_WINHTTP_TIMEOUT => SLOW.into(),
        ERROR_WINHTTP_NAME_NOT_RESOLVED => UNKNOWN.into(),
        ERROR_WINHTTP_CANNOT_CONNECT | ERROR_WINHTTP_CONNECTION_ERROR => UNREACHABLE.into(),
        ERROR_WINHTTP_REDIRECT_FAILED => REDIRECTED.into(),
        ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_CHANNEL_ERROR
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_INVALID_CERT => INSECURE.into(),
        code => tf("The download failed (error {0})", &[&code.to_string()]),
    }
}

pub fn download(
    address: &Address,
    accept: &[&str],
    deadline: Instant,
    take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    request(address, accept, 0, deadline, take).map(|_| ())
}

pub fn file(
    address: &Address,
    from: u64,
    time: Duration,
    take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<bool, String> {
    request(address, &["*/*"], from, Instant::now() + time, take)
}

fn request(
    address: &Address,
    accept: &[&str],
    from: u64,
    deadline: Instant,
    take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<bool, String> {
    // Handles close in reverse order: the request, then the connection, then the session.
    // SAFETY: the agent is a static string, and the automatic proxy takes no names.
    let session = Handle::new(unsafe {
        WinHttpOpen(
            windows_sys::w!("Ink"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    })?;
    // SAFETY: the session is open.
    check(unsafe {
        WinHttpSetTimeouts(
            session.0,
            STEP.as_millis() as i32,
            STEP.as_millis() as i32,
            STEP.as_millis() as i32,
            TOTAL.as_millis() as i32,
        )
    })?;
    // SAFETY: the session is open, and the host ends with a zero.
    let connection =
        Handle::new(unsafe { WinHttpConnect(session.0, address.host.as_ptr(), address.port, 0) })?;
    let accept: Vec<Vec<u16>> = accept
        .iter()
        .map(|kind| kind.encode_utf16().chain([0]).collect())
        .collect();
    let accept: Vec<*const u16> = accept
        .iter()
        .map(|kind| kind.as_ptr())
        .chain([null()])
        .collect();
    // SAFETY: the connection is open, the path ends with a zero and the list with a null. A null
    // version means HTTP/1.1, and a null referrer sends none.
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connection.0,
            windows_sys::w!("GET"),
            address.path.as_ptr(),
            null(),
            null(),
            accept.as_ptr(),
            if address.secure {
                WINHTTP_FLAG_SECURE
            } else {
                0
            },
        )
    })?;
    request.set(
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
    )?;
    request.set(
        WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    )?;
    request.set(WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, REDIRECTS)?;

    let range: Vec<u16> = match from {
        0 => vec![0],
        _ => format!("Range: bytes={from}-\0").encode_utf16().collect(),
    };
    // SAFETY: the request is open, the headers end with a zero, and there is no body.
    check(unsafe { WinHttpSendRequest(request.0, range.as_ptr(), u32::MAX, null(), 0, 0, 0) })?;
    // SAFETY: the request was sent.
    check(unsafe { WinHttpReceiveResponse(request.0, null_mut()) })?;
    match status(&request)? {
        200 if from > 0 => Ok(false),
        200 | 206 => read(&request, deadline, take).map(|()| true),
        code => Err(tf("The server answered {0}", &[&code.to_string()])),
    }
}

fn status(request: &Handle) -> Result<u32, String> {
    let mut code = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: with FLAG_NUMBER the result is a u32, which `code` holds and `size` states.
    check(unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut code).cast(),
            &mut size,
            null_mut(),
        )
    })?;
    Ok(code)
}

fn read(
    request: &Handle,
    deadline: Instant,
    take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let mut chunk = vec![0_u8; CHUNK];
    loop {
        if Instant::now() >= deadline {
            return Err(SLOW.into());
        }
        // Asking first keeps the read from waiting until the whole chunk is full.
        let mut ready = 0;
        // SAFETY: the response has arrived, and `ready` is valid for writes.
        check(unsafe { WinHttpQueryDataAvailable(request.0, &mut ready) })?;
        let mut count = 0;
        if ready > 0 {
            // SAFETY: the length never exceeds the chunk, and `count` is valid for writes.
            check(unsafe {
                WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast(),
                    ready.min(CHUNK as u32),
                    &mut count,
                )
            })?;
        }
        if count == 0 {
            return Ok(());
        }
        take(&chunk[..count as usize])?;
    }
}
