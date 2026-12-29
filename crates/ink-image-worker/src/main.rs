//! One CPU inference per process. stdin is 320² interleaved RGB, stdout is 320² alpha.

use std::io::{self, Read, Write};
use std::time::Duration;

use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use tract_onnx::prelude::*;

const SIDE: usize = 320;
const PIXELS: usize = SIDE * SIDE;
const MEMORY: usize = 512 * 1024 * 1024;
const SIZE: u64 = 4_574_861;
const SHA256: &str = "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8";

fn main() -> Result<()> {
    let _limit = limit_memory()?;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(30));
        std::process::exit(2);
    });
    let mut rgb = vec![0; PIXELS * 3];
    io::stdin().read_exact(&mut rgb)?;
    let path = std::env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::other("missing model"))?;
    let mut bytes = Vec::with_capacity(SIZE as usize);
    std::fs::File::open(path)?
        .take(SIZE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != SIZE || format!("{:x}", Sha256::digest(&bytes)) != SHA256 {
        std::process::exit(3);
    }

    let model = tract_onnx::onnx()
        .model_for_read(&mut bytes.as_slice())?
        .into_optimized()?
        .into_runnable()?;
    let output = model.run(tvec!(normalize(&rgb)?.into()))?;
    let mask = output[0].try_as_plain_ram()?;
    ensure!(mask.shape() == [1, 1, SIDE, SIDE]);
    let values = mask.as_slice::<f32>()?;
    ensure!(values.iter().all(|v| v.is_finite()));
    let alpha: Vec<u8> = values.iter().map(|v| (v * 255.).round() as u8).collect();
    io::stdout().write_all(&alpha)?;
    Ok(())
}

fn normalize(rgb: &[u8]) -> Result<Tensor> {
    // U²-Net's test transform scales by the brightest channel in the image.
    let peak = f32::from(rgb.iter().copied().max().unwrap_or(0).max(1));
    let mut input = vec![0.; PIXELS * 3];
    for (i, pixel) in rgb.chunks_exact(3).enumerate() {
        for channel in 0..3 {
            let value = f32::from(pixel[channel]) / peak;
            input[channel * PIXELS + i] =
                (value - [0.485, 0.456, 0.406][channel]) / [0.229, 0.224, 0.225][channel];
        }
    }
    Ok(Tensor::from_shape(&[1, 3, SIDE, SIDE], &input)?)
}

#[cfg(windows)]
fn limit_memory() -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: the job stays open for this process and the buffer matches the information class.
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(handle);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.ProcessMemoryLimit = MEMORY;
        if SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(handle, GetCurrentProcess()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}

#[cfg(unix)]
fn limit_memory() -> io::Result<()> {
    let limit = libc::rlimit {
        rlim_cur: MEMORY as _,
        rlim_max: MEMORY as _,
    };
    // SAFETY: limit points to a live rlimit for the duration of the call.
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
