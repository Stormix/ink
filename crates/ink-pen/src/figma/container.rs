//! Unpacks a `.fig` file or a Figma clipboard buffer within fixed limits.

use base64::{Engine, engine::general_purpose::STANDARD};
use open_pencil_fig::kiwi::{BYTE, DefinitionKind, Reader, Schema, Span};
use open_pencil_fig::{Canvas, Document, Kind};
use std::collections::HashMap;

const MAX_FILE: usize = 256 * 1024 * 1024;
const MAX_SCHEMA: usize = 16 * 1024 * 1024;
const MAX_MESSAGE: usize = 384 * 1024 * 1024;
const MAX_IMAGE: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;

type Wayfinder = rawzip::ZipArchiveEntryWayfinder;

struct Entry {
    place: Wayfinder,
    size: u64,
    method: rawzip::CompressionMethod,
}

pub struct Archive {
    pub document: Document,
    pub kind: Kind,
    /// Geometry and other binary data that records refer to by position.
    blobs: Vec<Span>,
    file: Vec<u8>,
    images: HashMap<String, Entry>,
}

fn archive_error(error: rawzip::Error) -> String {
    format!("The .fig archive cannot be read: {error}")
}

impl Archive {
    pub fn open(file: Vec<u8>) -> Result<Self, String> {
        if file.len() > MAX_FILE {
            return Err("The Figma file is larger than 256 MB".into());
        }
        if kind(&file).is_some() {
            let canvas = canvas(&file)?;
            return Self::new(canvas, vec![], HashMap::new());
        }
        let mut entries = HashMap::new();
        {
            let archive = rawzip::ZipArchive::from_slice(&file)
                .map_err(|_| "This is not a Figma file".to_owned())?;
            for entry in archive.entries() {
                let entry = entry.map_err(archive_error)?;
                if entries.len() >= MAX_ENTRIES {
                    return Err("The .fig archive has too many files".into());
                }
                let name = String::from_utf8_lossy(entry.file_path().as_bytes()).into_owned();
                entries.insert(
                    name,
                    Entry {
                        place: entry.wayfinder(),
                        size: entry.uncompressed_size_hint(),
                        method: entry.compression_method(),
                    },
                );
            }
        }
        let main = entries
            .get("canvas.fig")
            .or_else(|| entries.get("canvas"))
            .ok_or("The archive has no Figma canvas")?;
        let packed = unpack(&file, main, MAX_FILE)?;
        let canvas = canvas(&packed)?;
        let images = entries
            .into_iter()
            .filter_map(|(name, entry)| {
                let hash = name.strip_prefix("images/")?.to_lowercase();
                Some((hash, entry))
            })
            .collect();
        Self::new(canvas, file, images)
    }

    /// Reads the buffer Figma puts in clipboard HTML. `None` when the HTML has none.
    pub fn from_html(html: &str) -> Result<Option<Self>, String> {
        let part = |name: &str| {
            let (_, rest) = html.split_once(&format!("({name})"))?;
            Some(rest.split_once(&format!("(/{name})"))?.0)
        };
        let (Some(buffer), Some(_)) = (part("figma"), part("figmeta")) else {
            return Ok(None);
        };
        if buffer.len() > MAX_FILE {
            return Err("The copied Figma layers are larger than 256 MB".into());
        }
        let buffer: Vec<u8> = buffer
            .bytes()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        let data = STANDARD
            .decode(buffer)
            .map_err(|_| "The copied Figma layers are damaged")?;
        Self::new(canvas(&data)?, vec![], HashMap::new()).map(Some)
    }

    fn new(canvas: Canvas, file: Vec<u8>, images: HashMap<String, Entry>) -> Result<Self, String> {
        let kind = canvas.kind;
        let document = Document::from_canvas(canvas)
            .map_err(|error| format!("The Figma file cannot be read: {error}"))?;
        let blobs = blobs(&document.schema, &document.message)
            .ok_or("The Figma file's geometry cannot be read")?;
        Ok(Self {
            document,
            kind,
            blobs,
            file,
            images,
        })
    }

    pub fn blob(&self, index: u32) -> Option<&[u8]> {
        let span = self.blobs.get(index as usize)?;
        self.document.message.get(span.range())
    }

    /// An image stored in the file. `None` when the file refers to it without holding it.
    pub fn image(&self, hash: &str) -> Option<Result<Vec<u8>, String>> {
        let entry = self.images.get(hash)?;
        Some(unpack(&self.file, entry, MAX_IMAGE))
    }
}

fn unpack(file: &[u8], entry: &Entry, limit: usize) -> Result<Vec<u8>, String> {
    if entry.size > limit as u64 {
        return Err("A file in the .fig archive is too large".into());
    }
    let archive = rawzip::ZipArchive::from_slice(file).map_err(archive_error)?;
    let data = archive.get_entry(entry.place).map_err(archive_error)?;
    let data = data.data();
    match entry.method {
        rawzip::CompressionMethod::STORE => Ok(data.to_vec()),
        rawzip::CompressionMethod::DEFLATE => inflate(data, limit),
        _ => Err("The .fig archive uses an unknown compression".into()),
    }
}

fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(data, limit)
        .map_err(|_| "Data in the Figma file is damaged or too large".into())
}

fn kind(bytes: &[u8]) -> Option<Kind> {
    match bytes.get(..8)? {
        b"fig-kiwi" => Some(Kind::Design),
        b"fig-jam." => Some(Kind::Board),
        b"fig-deck" => Some(Kind::Slides),
        _ => None,
    }
}

fn canvas(bytes: &[u8]) -> Result<Canvas, String> {
    let kind = kind(bytes).ok_or("This is not a Figma file")?;
    let word = |at: usize| -> Result<usize, String> {
        let bytes = bytes.get(at..at + 4).ok_or("The Figma file ends early")?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
    };
    let chunk = |at: usize| -> Result<&[u8], String> {
        let end = (at + 4)
            .checked_add(word(at)?)
            .filter(|end| *end <= bytes.len())
            .ok_or("The Figma file ends early")?;
        Ok(&bytes[at + 4..end])
    };
    let version = word(8)? as u32;
    let schema = chunk(12)?;
    let message = chunk(16 + schema.len())?;
    let message = if message.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        zrip_decode::decompress_with_limit(message, MAX_MESSAGE)
            .map_err(|_| "Data in the Figma file is damaged or too large")?
    } else {
        inflate(message, MAX_MESSAGE)?
    };
    Ok(Canvas {
        kind,
        version,
        schema: inflate(schema, MAX_SCHEMA)?,
        message,
    })
}

/// Finds the message's binary blobs without copying them.
fn blobs(schema: &Schema, message: &[u8]) -> Option<Vec<Span>> {
    let whole = schema.definition("Message")?;
    let Some(list) = schema.field(Some(whole), "blobs") else {
        return Some(vec![]);
    };
    let blob = usize::try_from(schema.definitions[whole].fields[list].ty).ok()?;
    let definition = schema.definitions.get(blob)?;
    let bytes = schema.field(Some(blob), "bytes")?;
    let mut out = Vec::new();
    let mut read = |reader: &mut Reader<'_>| {
        let length = reader.varuint()?;
        out.push(Span {
            start: reader.position as u32,
            length,
        });
        reader.position = reader
            .position
            .checked_add(length as usize)
            .filter(|end| *end <= message.len())
            .ok_or(open_pencil_fig::kiwi::Malformed)?;
        Ok(())
    };
    Reader::new(message)
        .message(schema, whole, |reader, field| {
            if field != list {
                return Ok(false);
            }
            reader.array(|reader| match definition.kind {
                DefinitionKind::Message => reader.message(schema, blob, |reader, field| {
                    if field != bytes {
                        return Ok(false);
                    }
                    read(reader).map(|()| true)
                }),
                _ => definition
                    .fields
                    .iter()
                    .enumerate()
                    .try_for_each(|(index, field)| {
                        if index == bytes && field.is_array && field.ty == BYTE {
                            read(reader)
                        } else {
                            reader.skip_field(schema, field)
                        }
                    }),
            })?;
            Ok(true)
        })
        .ok()?;
    Some(out)
}
