//! Finds open fonts for an imported design that names families this computer lacks.
//!
//! `catalog.tsv` ships with Ink and pins every file that may be downloaded. A family that is not in
//! it is never asked for, so the name of a private font stays on this computer. The app does the
//! downloading, and `tools/fonts/catalog.py` refreshes the list.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
    sync::LazyLock,
    time::{Duration, Instant},
};

use ink_model::{Asset, Command, Document, DocumentFont, Patch, families};
use ink_scene::text::{Fonts, inspect};
use serde_json::json;

use crate::report::Report;

/// Every address starts with this.
pub const SOURCE: &str = "https://raw.githubusercontent.com/google/fonts/";

/// The most one import downloads.
pub const FILES: usize = 32;
pub const TOTAL: usize = 32 * 1024 * 1024;
const TIME: Duration = Duration::from_secs(120);

const MISSING: &str = "These fonts are not on this computer, so another one stands in. Install \
                       them, or replace them under Document fonts";
const ADDED: &str = "Downloaded from Google Fonts and saved in this design";

/// A font file pinned to one version.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub family: &'static str,
    /// An SPDX identifier.
    pub license: &'static str,
    pub url: String,
    pub italic: bool,
    pub weights: RangeInclusive<u16>,
    pub size: usize,
    /// In lowercase hexadecimal.
    pub sha256: &'static str,
}

impl File {
    fn read(commit: &str, line: &'static str) -> Option<Self> {
        let mut fields = line.split('\t');
        let mut next = || fields.next();
        Some(Self {
            family: next()?,
            license: next()?,
            url: format!("{SOURCE}{commit}/{}", encode(next()?)),
            italic: next()? == "italic",
            weights: next()?.parse().ok()?..=next()?.parse().ok()?,
            size: next()?.parse().ok()?,
            sha256: next()?,
        })
    }

    /// How far this file is from a style. The right slant matters more than the weight.
    fn distance(&self, italic: bool, weight: u16) -> (bool, u16) {
        let nearest = weight.clamp(*self.weights.start(), *self.weights.end());
        (self.italic != italic, nearest.abs_diff(weight))
    }
}

fn encode(path: &str) -> String {
    path.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

static CATALOG: LazyLock<Vec<File>> = LazyLock::new(|| {
    let text = include_str!("fonts/catalog.tsv");
    let (head, rows) = text.split_once('\n').unwrap_or_default();
    let commit = head.trim_end().rsplit(' ').next().unwrap_or_default();
    rows.lines()
        .filter_map(|line| File::read(commit, line))
        .collect()
});

/// Every file that Ink may download.
pub fn catalog() -> &'static [File] {
    &CATALOG
}

/// What the downloads need from the app.
pub trait Host {
    /// Passes the file at `url` to `take` as it arrives, and stops when `take` fails.
    fn fetch(
        &self,
        url: &str,
        time: Duration,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String>;

    /// Whether the bytes have the size and SHA-256 of `file`.
    fn matches(&self, bytes: &[u8], file: &File) -> bool;
}

/// A file to download and the name that layers use for it.
#[derive(Clone, Debug)]
pub struct Want<'a> {
    pub file: &'a File,
    /// The family's own name, or another spelling of it such as `OpenSans`.
    pub family: String,
}

/// A downloaded file that was checked.
pub struct Font {
    url: String,
    id: String,
    asset: Asset,
    faces: Vec<DocumentFont>,
}

/// The longest font name that is looked up.
const NAME: usize = 128;

/// The catalog by family, spelled the way `compact` does.
static FAMILIES: LazyLock<BTreeMap<String, Vec<&'static File>>> = LazyLock::new(|| {
    let mut families: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for file in catalog() {
        families.entry(compact(file.family)).or_default().push(file);
    }
    families
});

fn compact(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// A weight and whether it is italic.
type Style = (u16, bool);

/// The files of the family that a name stands for, and the style if the name includes one, as in
/// `Poppins SemiBold` or `Poppins-BoldItalic`. Everything in the name has to be understood.
fn look_up(name: &str) -> Option<(&'static [&'static File], Option<Style>)> {
    if name.len() > NAME {
        return None;
    }
    let name = compact(name);
    if let Some(files) = FAMILIES.get(&name) {
        return Some((files.as_slice(), None));
    }
    let mut ends = name.char_indices().map(|(at, _)| at).rev();
    ends.find_map(|at| {
        let files = FAMILIES.get(&name[..at])?;
        Some((files.as_slice(), style(&name[at..])?))
    })
}

/// Reads what follows a family name. The inner `None` is a variable font, which has every style.
fn style(name: &str) -> Option<Option<Style>> {
    if matches!(name, "variable" | "variablefont" | "vf") {
        return Some(None);
    }
    let (weight, italic) = match name.strip_suffix("italic") {
        Some(weight) => (weight, true),
        None => (name, false),
    };
    let weight = match weight {
        "" | "regular" => 400,
        "thin" => 100,
        "extralight" | "ultralight" => 200,
        "light" => 300,
        "medium" => 500,
        "semibold" | "demibold" => 600,
        "bold" => 700,
        "extrabold" | "ultrabold" => 800,
        "black" | "heavy" => 900,
        _ => return None,
    };
    Some(Some((weight, italic)))
}

/// The files that make a family look right in the styles that layers use.
fn choose(family: &str, styles: &BTreeSet<(bool, u16)>) -> Vec<&'static File> {
    let Some((files, named)) = look_up(family) else {
        return vec![];
    };
    if styles.is_empty() {
        return vec![];
    }
    let Some((weight, italic)) = named else {
        let closest = styles.iter().filter_map(|&(italic, weight)| {
            let files = files.iter().copied();
            files.min_by_key(|file| file.distance(italic, weight))
        });
        return closest.collect();
    };
    // A variable file draws the weight of the layer, whatever weight the name promises.
    let agrees = styles.iter().all(|&(_, used)| used == weight);
    let mut files = files.iter().copied();
    files
        .find(|file| {
            let fixed = file.weights.start() == file.weights.end();
            file.italic == italic && file.weights.contains(&weight) && (fixed || agrees)
        })
        .into_iter()
        .collect()
}

/// The files that cover the missing families of a document, those with the most layers first.
/// `only` leaves out families that are not in it.
pub fn wanted(document: &Document, only: Option<&BTreeSet<String>>) -> Vec<Want<'static>> {
    let Ok(expanded) = document.expanded() else {
        return vec![];
    };
    let mut missing: Vec<_> = Fonts::of(document)
        .missing(&expanded)
        .into_iter()
        .filter(|(family, _)| only.is_none_or(|only| only.contains(*family)))
        .collect();
    missing.sort_by_key(|(_, layers)| Reverse(layers.len()));
    let mut out: Vec<Want> = vec![];
    let mut total = 0;
    for (family, layers) in missing {
        if look_up(family).is_none() {
            continue;
        }
        let styles: BTreeSet<_> = layers
            .iter()
            .filter_map(|id| expanded.nodes.get(*id))
            .flat_map(|node| {
                let parts = node.segments().into_iter().map(|(_, style)| style);
                parts.chain([node.text_style()])
            })
            .filter(|style| families(style.family).next() == Some(family))
            .map(|style| (style.italic, style.weight))
            .collect();
        for file in choose(family, &styles) {
            let same =
                |want: &Want| want.file.url == file.url && want.family.eq_ignore_ascii_case(family);
            if !out.iter().any(same) && out.len() < FILES && total + file.size <= TOTAL {
                total += file.size;
                let family = if family.eq_ignore_ascii_case(file.family) {
                    file.family
                } else {
                    family
                };
                out.push(Want {
                    file,
                    family: family.to_owned(),
                });
            }
        }
    }
    out
}

/// Blocking. Leaves out files that arrive damaged, and stops at the first one that can't be
/// reached, such as when this computer is offline. A file with two names is fetched once.
pub fn download(wants: &[Want], host: &impl Host) -> Vec<Font> {
    let deadline = Instant::now() + TIME;
    let mut fonts: Vec<Font> = vec![];
    for want in wants {
        let known = fonts.iter().find(|font| font.url == want.file.url);
        let bytes = match known {
            Some(font) => Some(font.asset.data.to_vec()),
            None => match fetch(want.file, deadline, host) {
                Ok(bytes) => bytes,
                Err(_) => break,
            },
        };
        fonts.extend(bytes.and_then(|bytes| check(want, bytes)));
    }
    fonts
}

/// The bytes of a file, or `None` when they are not the ones in the catalog.
fn fetch(file: &File, deadline: Instant, host: &impl Host) -> Result<Option<Vec<u8>>, String> {
    let slow = || "The fonts took too long to download".to_owned();
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(slow());
    }
    let mut bytes = Vec::with_capacity(file.size);
    let mut too_long = false;
    let fetched = host.fetch(&file.url, left, &mut |part| {
        too_long = bytes.len() + part.len() > file.size;
        if too_long {
            return Err("The font is larger than expected".into());
        }
        if Instant::now() >= deadline {
            return Err(slow());
        }
        bytes.extend_from_slice(part);
        Ok(())
    });
    if too_long {
        return Ok(None);
    }
    fetched?;
    let intact = bytes.len() == file.size && host.matches(&bytes, file);
    Ok(intact.then_some(bytes))
}

fn check(want: &Want, bytes: Vec<u8>) -> Option<Font> {
    let Want { file, family } = want;
    let mut faces = inspect(&bytes).ok()?;
    let mut id = format!("font-{}", file.sha256);
    if family != file.family {
        // Each name needs its own copy, because a file goes by one name in a document.
        id = format!("{id}-{}", family.to_ascii_lowercase().replace(' ', "."));
    }
    let name = file.url.rsplit('/').next().unwrap_or_default();
    let name = name
        .replace("%5B", "[")
        .replace("%5D", "]")
        .replace("%2C", ",");
    for face in &mut faces {
        if !face.family.eq_ignore_ascii_case(file.family) {
            return None;
        }
        face.family.clone_from(family);
        face.asset.clone_from(&id);
        face.file.clone_from(&name);
    }
    let asset = Asset {
        mime: ink_model::font_mime(&bytes)?.into(),
        data: bytes.into(),
    };
    Some(Font {
        url: file.url.clone(),
        id,
        asset,
        faces,
    })
}

/// The edit that saves fonts in a document, and the families it adds. Leaves out families that
/// were attached or replaced while the fonts were on their way.
pub fn attach(document: &Document, fonts: &[Font]) -> Option<(Vec<Command>, Vec<String>)> {
    let expanded = document.expanded().ok()?;
    let missing: BTreeSet<String> = Fonts::of(document)
        .missing(&expanded)
        .into_keys()
        .map(str::to_ascii_lowercase)
        .collect();
    let mut faces = document.fonts.clone();
    let mut commands = vec![];
    let mut families = BTreeMap::new();
    for font in fonts {
        let family = &font.faces.first()?.family;
        let key = family.to_ascii_lowercase();
        if !missing.contains(&key) {
            continue;
        }
        families.insert(key, family.clone());
        faces.extend(font.faces.iter().cloned());
        commands.push(Command::PutAsset {
            id: font.id.clone(),
            asset: font.asset.clone(),
        });
    }
    if commands.is_empty() {
        return None;
    }
    commands.push(Command::SetDocument {
        patch: Patch::from_iter([("fonts".to_owned(), json!(faces))]),
    });
    Some((commands, families.into_values().collect()))
}

pub(crate) fn report_missing(document: &Document, expanded: &Document, report: &mut Report) {
    for family in Fonts::of(document).missing(expanded).into_keys() {
        report.missing(MISSING, family);
    }
}

/// Import notes once `added` families are in the document.
pub fn update_notes(notes: &[String], document: &Document, added: &[String]) -> Vec<String> {
    let mut report = Report::default();
    if notes.iter().any(|note| note.starts_with(MISSING))
        && let Ok(expanded) = document.expanded()
    {
        report_missing(document, &expanded, &mut report);
    }
    for family in added {
        report.add(ADDED, family);
    }
    let mut lines = report.lines();
    let rest = notes.iter().filter(|note| !note.starts_with(MISSING));
    let at = lines.len() - usize::from(!added.is_empty());
    lines.splice(at..at, rest.cloned());
    lines
}
