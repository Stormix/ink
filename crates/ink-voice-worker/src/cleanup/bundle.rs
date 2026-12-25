//! The model's files, read from its archive into memory.

use std::fs;
use std::path::Path;

use rawzip::{CompressionMethod, ZipArchive, ZipVerification, crc32};

const MB: usize = 1024 * 1024;

pub struct Bundle {
    pub runtime: Vec<u8>,
    pub tokenizer: Vec<u8>,
    pub model: Vec<u8>,
}

impl Bundle {
    pub fn read(archive: &Path) -> Option<Self> {
        if fs::metadata(archive).ok()?.len() > 64 * MB as u64 {
            return None;
        }
        let file = fs::read(archive).ok()?;
        Some(Self {
            runtime: unpack(&file, "cleanup-v3/runtime.json", MB)?,
            tokenizer: unpack(&file, "cleanup-v3/tokenizer.json", 16 * MB)?,
            model: unpack(&file, "cleanup-v3/cleanup_tagger_v3.int8.onnx", 64 * MB)?,
        })
    }
}

fn unpack(file: &[u8], name: &str, limit: usize) -> Option<Vec<u8>> {
    let archive = ZipArchive::from_slice(file).ok()?;
    let entry = archive
        .entries()
        .map_while(Result::ok)
        .find(|entry| entry.file_path().as_bytes() == name.as_bytes())?;
    let packed = archive.get_entry(entry.wayfinder()).ok()?;
    let data = match entry.compression_method() {
        CompressionMethod::STORE if packed.data().len() <= limit => packed.data().to_vec(),
        CompressionMethod::DEFLATE => {
            miniz_oxide::inflate::decompress_to_vec_with_limit(packed.data(), limit).ok()?
        }
        _ => return None,
    };
    let found = ZipVerification {
        crc: crc32(&data),
        uncompressed_size: data.len() as u64,
    };
    packed.claim_verifier().valid(found).ok()?;
    Some(data)
}
