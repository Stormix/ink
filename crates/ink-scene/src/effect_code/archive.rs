//! A zip file without compression, which every system can open.

use super::EffectFile;

/// 1 January 1980, the first day a zip can hold. A fixed date keeps equal exports equal.
const DATE: u16 = 0x21;

fn checksum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    })
}

/// The part both headers of a file share.
fn entry(file: &EffectFile) -> Vec<u8> {
    let size = file.text.len() as u32;
    let mut out = Vec::new();
    // Version 1.0, UTF-8 names, stored as it is, midnight.
    for value in [10u16, 0x800, 0, 0, DATE] {
        out.extend(value.to_le_bytes());
    }
    for value in [checksum(file.text.as_bytes()), size, size] {
        out.extend(value.to_le_bytes());
    }
    out.extend((file.path.len() as u16).to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

pub(super) fn zip(folder: &str, files: &[EffectFile]) -> Vec<u8> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for file in files {
        let file = EffectFile {
            path: format!("{folder}/{}", file.path),
            text: file.text.clone(),
        };
        let entry = entry(&file);
        let start = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&entry);
        out.extend(file.path.as_bytes());
        out.extend(file.text.as_bytes());

        index.extend(b"PK\x01\x02");
        index.extend(10u16.to_le_bytes());
        index.extend(&entry);
        // No comment, first disk, no attributes.
        index.extend([0; 10]);
        index.extend(start.to_le_bytes());
        index.extend(file.path.as_bytes());
    }
    let start = out.len() as u32;
    let count = files.len() as u16;
    out.extend(&index);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}
