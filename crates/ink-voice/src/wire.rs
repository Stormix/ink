//! What Ink and `ink-voice-worker` say to each other over stdin and stdout.
//!
//! A frame is one byte for its kind, its length as a little-endian u32, then its bytes.

use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::words::Word;

const JSON: u8 = 0;
const AUDIO: u8 = 1;
const LIMIT: u32 = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum Message {
    Command(Command),
    /// Sound of the current recording.
    Audio(Vec<i16>),
}

/// What to make of what was said.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Style {
    /// The user's dictionary.
    pub words: Vec<Word>,
    /// Leaves out fillers and false starts.
    pub tidy: bool,
}

/// The worker answers every message with one reply that is not [`Reply::Working`].
#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    Load {
        model: PathBuf,
        silence: PathBuf,
        cleanup: PathBuf,
        gpu: bool,
    },
    Begin(Style),
    Finish,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Done,
    /// Still busy with a message that takes a while.
    Working,
    Text(String),
    /// Nothing else follows.
    Failed(String),
    /// This processor lacks instructions the engine was built with. Nothing else follows.
    Unsupported,
}

pub fn send(out: &mut impl Write, message: &Message) -> io::Result<()> {
    match message {
        Message::Command(command) => write_json(out, command),
        Message::Audio(samples) => {
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            write(out, AUDIO, &bytes)
        }
    }
}

/// `None` once the other side has closed the pipe.
pub fn receive(input: &mut impl Read) -> io::Result<Option<Message>> {
    Ok(match read(input)? {
        None => None,
        Some((AUDIO, bytes)) => Some(Message::Audio(
            bytes
                .as_chunks()
                .0
                .iter()
                .map(|pair| i16::from_le_bytes(*pair))
                .collect(),
        )),
        Some((_, bytes)) => Some(Message::Command(parse(&bytes)?)),
    })
}

pub fn reply(out: &mut impl Write, reply: &Reply) -> io::Result<()> {
    write_json(out, reply)
}

/// `None` once the worker has ended.
pub fn receive_reply(input: &mut impl Read) -> io::Result<Option<Reply>> {
    read(input)?.map(|(_, bytes)| parse(&bytes)).transpose()
}

fn write_json(out: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    write(out, JSON, &serde_json::to_vec(value)?)
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    Ok(serde_json::from_slice(bytes)?)
}

fn write(out: &mut impl Write, kind: u8, bytes: &[u8]) -> io::Result<()> {
    let length = u32::try_from(bytes.len())
        .ok()
        .filter(|length| *length <= LIMIT)
        .ok_or(ErrorKind::InvalidInput)?;
    let mut frame = Vec::with_capacity(bytes.len() + 5);
    frame.push(kind);
    frame.extend(length.to_le_bytes());
    frame.extend(bytes);
    out.write_all(&frame)?;
    out.flush()
}

fn read(input: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut kind = [0];
    match input.read_exact(&mut kind) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        result => result?,
    }
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    if kind[0] > AUDIO || length > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length as usize];
    input.read_exact(&mut bytes)?;
    Ok(Some((kind[0], bytes)))
}
