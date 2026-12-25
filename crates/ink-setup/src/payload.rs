//! The files appended to setup's executable: an index, then each file compressed on its own, so
//! that progress is real and a cancelled install stops within one block.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use rune_update::win_install::{SetupMeta, append_overlay, read_overlay_from_path};
use serde::{Deserialize, Serialize};

use crate::{
    product::{DOCUMENT_ICON, Places, RECEIPT, TOOLS, UNINSTALLER, is_plain, spec},
    receipt::{Installed, hash},
    swap::{Swap, explain},
    task::{Stop, Task},
    words::t,
};

const INCOMPLETE: &str = "This copy of setup is incomplete or damaged. Download it again.";
const BLOCK: usize = 256 * 1024;

const EXTRAS: &[(&str, &[u8])] = &[
    (DOCUMENT_ICON, include_bytes!("../assets/ink-document.ico")),
    ("LICENSE", include_bytes!("../../../LICENSE")),
    (
        "THIRD-PARTY-NOTICES.md",
        include_bytes!("../../../THIRD-PARTY-NOTICES.md"),
    ),
];

#[derive(Serialize, Deserialize)]
struct Item {
    name: String,
    size: u64,
    packed: u64,
}

pub struct Payload {
    file: File,
    items: Vec<Item>,
    /// Where setup's own program ends and the payload starts.
    program: u64,
    /// Where the first file starts.
    data: u64,
}

impl Payload {
    /// Opens the running setup's payload after checking it against its digest.
    pub fn open() -> Result<Self, String> {
        let path = std::env::current_exe().map_err(|error| error.to_string())?;
        let overlay = read_overlay_from_path(&path)
            .ok()
            .flatten()
            .ok_or_else(|| t(INCOMPLETE))?;
        let program = overlay.footer.payload_offset;
        let read = || -> std::io::Result<(File, Vec<Item>, u64)> {
            let mut file = File::open(&path)?;
            file.seek(SeekFrom::Start(program))?;
            let mut length = [0; 4];
            file.read_exact(&mut length)?;
            let mut index = vec![];
            (&mut file)
                .take(u32::from_le_bytes(length).into())
                .read_to_end(&mut index)?;
            let data = file.stream_position()?;
            Ok((file, serde_json::from_slice(&index)?, data))
        };
        let (file, items, data) = read().map_err(|_| t(INCOMPLETE))?;
        let names: HashSet<_> = items.iter().map(|item| item.name.to_lowercase()).collect();
        let complete = names.len() == items.len()
            && items.iter().all(|item| is_plain(&item.name))
            && TOOLS.iter().all(|tool| names.contains(*tool))
            && !names.contains(UNINSTALLER)
            && !names.contains(RECEIPT);
        if !complete {
            return Err(t(INCOMPLETE).into());
        }
        Ok(Self {
            file,
            items,
            program,
            data,
        })
    }

    pub fn size(&self) -> u64 {
        self.items.iter().map(|item| item.size).sum::<u64>() + self.program
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.items
            .iter()
            .map(|item| item.name.as_str())
            .chain([UNINSTALLER])
    }

    /// Writes every file to the staging folder.
    pub fn unpack(mut self, swap: &Swap, task: &Task) -> Result<Vec<Installed>, Stop> {
        let total = self.size();
        task.report(|progress| progress.total = total);
        let mut written = vec![];
        let mut start = self.data;
        for item in &self.items {
            self.file
                .seek(SeekFrom::Start(start))
                .map_err(|_| t(INCOMPLETE).to_owned())?;
            let packed = DeflateDecoder::new((&mut self.file).take(item.packed));
            written.push(copy(packed, &item.name, item.size, swap, task)?);
            start += item.packed;
        }
        let path = std::env::current_exe().map_err(|error| error.to_string())?;
        let program = File::open(&path).map_err(|error| explain(&error, &path))?;
        written.push(copy(
            program.take(self.program),
            UNINSTALLER,
            self.program,
            swap,
            task,
        )?);
        Ok(written)
    }
}

fn copy(
    mut from: impl Read,
    name: &str,
    size: u64,
    swap: &Swap,
    task: &Task,
) -> Result<Installed, Stop> {
    let path = swap.staged(name);
    let failed = |error: std::io::Error| Stop::Failed(explain(&error, &path));
    task.report(|progress| progress.file = name.into());
    let mut to = File::create_new(&path).map_err(failed)?;
    let mut block = vec![0; BLOCK];
    let mut done = 0;
    loop {
        task.check()?;
        let read = from
            .read(&mut block)
            .map_err(|_| t(INCOMPLETE).to_owned())?;
        if read == 0 {
            break;
        }
        to.write_all(&block[..read]).map_err(failed)?;
        done += read as u64;
        task.report(|progress| progress.done += read as u64);
    }
    if done != size {
        return Err(t(INCOMPLETE).to_owned().into());
    }
    to.sync_all().map_err(failed)?;
    drop(to);
    Ok(Installed {
        name: name.into(),
        sha256: hash(&path)?,
    })
}

/// Makes a complete setup from this program and a folder with everything to install.
pub fn pack(folder: &Path, out: &Path) -> Result<(), String> {
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for entry in fs::read_dir(folder).map_err(|error| explain(&error, folder))? {
        let path = entry.map_err(|error| explain(&error, folder))?.path();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if !path.is_file() || !is_plain(&name) {
            return Err(format!("{} is not a plain file", path.display()));
        }
        files.push((
            name,
            fs::read(&path).map_err(|error| explain(&error, &path))?,
        ));
    }
    for tool in TOOLS {
        if !files.iter().any(|(name, _)| name == tool) {
            return Err(format!("{} has no {tool}", folder.display()));
        }
    }
    for (name, bytes) in EXTRAS {
        if !files
            .iter()
            .any(|(there, _)| there.eq_ignore_ascii_case(name))
        {
            files.push(((*name).into(), bytes.to_vec()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let packed: Vec<(Item, Vec<u8>)> = std::thread::scope(|scope| {
        let work: Vec<_> = files
            .iter()
            .map(|(name, bytes)| {
                scope.spawn(move || {
                    let mut encoder = DeflateEncoder::new(vec![], Compression::best());
                    encoder.write_all(bytes)?;
                    let packed = encoder.finish()?;
                    let item = Item {
                        name: name.clone(),
                        size: bytes.len() as u64,
                        packed: packed.len() as u64,
                    };
                    Ok::<_, std::io::Error>((item, packed))
                })
            })
            .collect();
        work.into_iter()
            .map(|work| {
                work.join()
                    .expect("compression doesn’t panic")
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<_, _>>()
    })?;
    let (items, data): (Vec<_>, Vec<_>) = packed.into_iter().unzip();
    let index = serde_json::to_vec(&items).map_err(|error| error.to_string())?;
    let mut payload = (index.len() as u32).to_le_bytes().to_vec();
    payload.extend(index);
    data.iter().for_each(|data| payload.extend(data));

    let me = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut program = fs::read(&me).map_err(|error| explain(&error, &me))?;
    if let Some(overlay) = read_overlay_from_path(&me)? {
        program.truncate(overlay.footer.payload_offset as usize);
    }
    let places = Places::system()?;
    append_overlay(
        &mut program,
        &payload,
        &SetupMeta::from_product(&spec(&places)),
    )?;
    fs::write(out, program).map_err(|error| explain(&error, out))
}
