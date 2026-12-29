use std::{collections::BTreeSet, io::Read as _, path::Path};

use ink_model::{Asset, Command, Document, DocumentFont};
use ink_scene::text::{MAX_FONT_BYTES, decode_font};
use serde_json::json;

pub(super) const KINDS: &[&str] = &["ttf", "otf", "ttc", "otc", "woff2"];

pub(super) struct Read {
    asset: Asset,
    faces: Vec<DocumentFont>,
}

pub fn is_font(path: &Path) -> bool {
    let kind = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    KINDS.contains(&kind.as_str()) || kind == "woff"
}

pub(super) fn read(path: &Path) -> Result<Read, String> {
    let file = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let read = || {
        let mut source = std::fs::File::open(path).map_err(|error| error.to_string())?;
        let size = source.metadata().map_err(|error| error.to_string())?.len();
        if size > MAX_FONT_BYTES as u64 {
            return Err("Choose a font file up to 64 MiB.".into());
        }
        let mut data = vec![0; size as usize];
        source
            .read_exact(&mut data)
            .map_err(|error| error.to_string())?;
        if source.read(&mut [0]).map_err(|error| error.to_string())? != 0 {
            return Err("The file changed while Ink was reading it. Try again.".into());
        }
        let (asset, mut faces) = decode_font(data)?;
        for face in &mut faces {
            face.file.clone_from(&file);
        }
        Ok(Read { asset, faces })
    };
    read().map_err(|error: String| format!("{file}: {error}"))
}

pub(super) struct Addition {
    pub commands: Vec<Command>,
    pub errors: Vec<String>,
    pub added: usize,
    pub names: BTreeSet<String>,
}

pub(super) fn addition(
    document: &Document,
    files: Vec<Result<Read, String>>,
    mut new_id: impl FnMut() -> String,
) -> Addition {
    let mut fonts = document.fonts.clone();
    let mut commands = vec![];
    let (mut errors, mut added, mut names) = (vec![], 0, BTreeSet::new());
    let mut known: Vec<_> = document
        .fonts
        .iter()
        .filter_map(|font| Some(document.assets.get(&font.asset)?.data.clone()))
        .collect();
    for file in files {
        let Read { asset, faces } = match file {
            Ok(file) => file,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        if known.contains(&asset.data) {
            continue;
        }
        known.push(asset.data.clone());
        let existing = document.assets.iter().find(|(_, other)| *other == &asset);
        let id = existing
            .map(|(id, _)| id.clone())
            .unwrap_or_else(&mut new_id);
        for face in faces {
            // A newer file of the same style takes over from the old one.
            let single = |font: &DocumentFont| {
                fonts
                    .iter()
                    .filter(|other| other.asset == font.asset)
                    .count()
                    == 1
            };
            let old = fonts.iter().position(|font| {
                font.family == face.family
                    && font.style == face.style
                    && font.weight == face.weight
                    && font.italic == face.italic
                    && font.asset != id
                    && single(font)
            });
            if let Some(old) = old {
                fonts.remove(old);
            }
            names.insert(face.family.clone());
            added += 1;
            fonts.push(DocumentFont {
                asset: id.clone(),
                ..face
            });
        }
        if existing.is_none() {
            commands.push(Command::PutAsset { id, asset });
        }
    }
    if added > 0 {
        commands.push(store(&fonts));
    }
    Addition {
        commands,
        errors,
        added,
        names,
    }
}

pub(super) fn store(fonts: &[DocumentFont]) -> Command {
    Command::SetDocument {
        patch: [("fonts".into(), json!(fonts))].into_iter().collect(),
    }
}
