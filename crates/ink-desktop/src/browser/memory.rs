//! How much memory the computer has left for pages.

/// Megabytes that programs can still get without pushing others out, or `None` if nobody says.
pub fn free() -> Option<u64> {
    platform::free().map(|bytes| bytes / (1024 * 1024))
}

#[cfg(windows)]
mod platform {
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        length: u32,
        load: u32,
        total: u64,
        available: u64,
        total_page_file: u64,
        available_page_file: u64,
        total_virtual: u64,
        available_virtual: u64,
        available_extended: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }

    pub fn free() -> Option<u64> {
        let mut status = Status {
            length: size_of::<Status>() as u32,
            ..Status::default()
        };
        // SAFETY: the structure is the one Windows documents, and says its own size.
        let found = unsafe { GlobalMemoryStatusEx(&mut status) };
        (found != 0).then_some(status.available)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{CStr, c_char, c_int, c_void};

    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            value: *mut c_void,
            size: *mut usize,
            new: *mut c_void,
            new_size: usize,
        ) -> c_int;
    }

    fn number(name: &CStr) -> Option<u64> {
        let mut value = 0u64;
        let mut size = size_of::<u64>();
        // SAFETY: `value` has room for `size` bytes, and the system writes at most that many.
        let found = unsafe {
            sysctlbyname(
                name.as_ptr(),
                (&raw mut value).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        (found == 0).then_some(value)
    }

    /// Free pages, and those the system gives up as soon as someone asks.
    pub fn free() -> Option<u64> {
        let pages = number(c"vm.page_free_count")?
            + number(c"vm.page_speculative_count").unwrap_or(0)
            + number(c"vm.page_purgeable_count").unwrap_or(0)
            + number(c"vm.page_pageable_external_count").unwrap_or(0);
        Some(pages * number(c"hw.pagesize")?)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn free() -> Option<u64> {
        None
    }
}
