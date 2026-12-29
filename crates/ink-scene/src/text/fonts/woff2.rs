use super::MAX_FONT_BYTES;

const INVALID: &str = "Ink couldn’t read this WOFF2 file. Try another copy.";
const LARGE: &str = "Choose a font that fits in 64 MiB after decompression.";

fn length(input: &mut &[u8]) -> Result<u64, &'static str> {
    let mut value = 0u64;
    for _ in 0..5 {
        let (&byte, rest) = input.split_first().ok_or(INVALID)?;
        *input = rest;
        value = (value << 7) | u64::from(byte & 127);
        if byte < 128 {
            return Ok(value);
        }
    }
    Err(INVALID)
}

// Wuff's fixed Brotli buffer is sized from the directory, not totalSfntSize. Its
// own 128 MiB limit also exceeds Ink's, and transformed tables can grow on rebuild.
fn check(data: &[u8]) -> Result<(), &'static str> {
    let header = data.get(..48).ok_or(INVALID)?;
    match &header[4..8] {
        b"ttcf" => return Err("Choose a single WOFF2 face or a TTC or OTC collection."),
        b"OTTO" | [0, 1, 0, 0] | b"true" => {}
        _ => return Err(INVALID),
    }
    let word = |at: usize| u32::from_be_bytes(header[at..at + 4].try_into().unwrap()) as u64;
    let tables = u16::from_be_bytes([header[12], header[13]]);
    if word(8) != data.len() as u64 || !(1..=4095).contains(&tables) {
        return Err(INVALID);
    }
    let limit = MAX_FONT_BYTES as u64;
    if word(16) > limit {
        return Err(LARGE);
    }
    let mut directory = &data[48..];
    let mut stream = 0;
    let mut declared = 12 + 16 * u64::from(tables);
    let mut rebuilt = declared;
    for _ in 0..tables {
        let (&flags, rest) = directory.split_first().ok_or(INVALID)?;
        directory = rest;
        let tag: &[u8] = match flags & 63 {
            3 => b"hmtx",
            10 => b"glyf",
            11 => b"loca",
            63 => {
                let (tag, rest) = directory.split_at_checked(4).ok_or(INVALID)?;
                directory = rest;
                tag
            }
            _ => b"",
        };
        let original = length(&mut directory)?;
        let padded = original.next_multiple_of(4);
        declared += padded;
        let (stored, bound) = match (tag, flags >> 6) {
            (b"glyf", 0) => {
                let size = length(&mut directory)?;
                // A point takes at least two bytes and expands to at most five,
                // a contour count to two. Allow header and padding per glyph.
                (size, (size * 5).div_ceil(2) + 15 * u64::from(u16::MAX))
            }
            (b"loca", 0) => (length(&mut directory)?, 4 * 65536),
            (b"hmtx", 1) => (length(&mut directory)?, 4 * 65536),
            (b"glyf" | b"loca", 3) | (_, 0) => (original, padded),
            _ => return Err(INVALID),
        };
        stream += stored;
        rebuilt += bound;
        if stream.max(declared).max(rebuilt) > limit {
            return Err(LARGE);
        }
    }
    if word(20) > directory.len() as u64 || word(16) != declared {
        return Err(INVALID);
    }
    Ok(())
}

pub(super) fn decode(data: &[u8]) -> Result<Vec<u8>, String> {
    check(data)?;
    let bytes = std::panic::catch_unwind(|| wuff::decompress_woff2(data))
        .map_err(|_| INVALID)?
        .map_err(|_| INVALID)?;
    if bytes.len() > MAX_FONT_BYTES {
        return Err(LARGE.into());
    }
    Ok(bytes)
}
