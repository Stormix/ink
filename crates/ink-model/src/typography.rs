mod edit;
mod rich;

pub use rich::*;

use crate::{Asset, Document, Kind, Node};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Where lines sit across the text box. `Start` follows the direction of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Start,
    Left,
    Center,
    Right,
    Justify,
}

/// Where the block of lines sits in a box taller than it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Type settings beyond family, size and weight. They cover the whole layer, apart from `spans` and
/// `lists`. Files only name the later ones when they are in use, so older versions of Ink can open
/// the rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Typography {
    /// A multiple of the font size. `None` uses the font's own line height.
    pub line_height: Option<f32>,
    /// Extra space after each character, in document units.
    pub letter_spacing: f32,
    pub align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    /// An http, https or mailto address.
    pub link: Option<String>,
    /// Lowercase letters as small capitals. Drawn from scaled capitals if the font has none.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub small_caps: bool,
    /// Extra space between paragraphs, in document units.
    #[serde(skip_serializing_if = "is_zero")]
    pub paragraph_spacing: f32,
    /// Settings of a variable font, such as `wdth`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub axes: Axes,
    /// OpenType features, such as `tnum`. 0 turns one off.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub features: Features,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<TextSpan>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<TextList>,
}

fn is_zero(value: &f32) -> bool {
    *value == 0.
}

impl Typography {
    /// Resizes the settings measured in document units.
    pub fn scale(&mut self, by: f32) {
        self.letter_spacing *= by;
        self.scale_rich(by);
    }

    pub fn validate(&self) -> Result<(), String> {
        if self
            .line_height
            .is_some_and(|value| !(0.1..=100.).contains(&value))
        {
            return Err("line height must be between 0.1 and 100 times the font size".into());
        }
        if !(-4096. ..=4096.).contains(&self.letter_spacing) {
            return Err("letter spacing must be between -4096 and 4096".into());
        }
        if self.link.as_deref().is_some_and(|link| !is_link(link)) {
            return Err("a link must be an http, https or mailto address".into());
        }
        self.validate_rich()
    }
}

/// Whether a layer may link to an address.
pub fn is_link(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once(':') else {
        return false;
    };
    let rest = match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.strip_prefix("//").unwrap_or_default(),
        "mailto" => rest,
        _ => return false,
    };
    !rest.is_empty()
        && address.len() <= 2048
        && !address.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// One face of a font file attached to the document. The file is the asset it names, and a
/// collection has an entry for each of its faces.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DocumentFont {
    pub asset: String,
    /// The face's position in a collection, and 0 for other files.
    pub index: u32,
    /// The name layers use in `font_family`.
    pub family: String,
    /// The face's own name, such as `Bold Italic`.
    pub style: String,
    pub weight: u16,
    pub italic: bool,
    /// The name of the file it came from.
    pub file: String,
}

impl DocumentFont {
    pub fn validate(&self, assets: &BTreeMap<String, Asset>) -> Result<(), String> {
        let label = |text: &str| text.len() <= 256 && !text.contains(char::is_control);
        if self.family.trim().is_empty()
            || self.family.contains([',', '"', '\''])
            || !label(&self.family)
            || !label(&self.style)
            || !label(&self.file)
            || !(1..=1000).contains(&self.weight)
        {
            return Err(format!("invalid font {}", self.family));
        }
        if !assets
            .get(&self.asset)
            .is_some_and(|asset| is_font_mime(&asset.mime))
        {
            return Err(format!("missing font file for {}", self.family));
        }
        Ok(())
    }
}

/// Checks every attached face and that none is listed twice.
pub fn validate_fonts(
    fonts: &[DocumentFont],
    assets: &BTreeMap<String, Asset>,
) -> Result<(), String> {
    if fonts.len() > 1024 {
        return Err("a document can have at most 1024 font faces".into());
    }
    let mut seen = BTreeSet::new();
    for font in fonts {
        font.validate(assets)?;
        if !seen.insert((&font.asset, font.index)) {
            return Err(format!("font face listed twice: {}", font.family));
        }
    }
    Ok(())
}

/// The asset type of a font file, or `None` when it is not one Ink can read.
pub fn font_mime(data: &[u8]) -> Option<&'static str> {
    match data.get(..4)? {
        [0, 1, 0, 0] | b"true" => Some("font/ttf"),
        b"OTTO" => Some("font/otf"),
        b"ttcf" => Some("font/collection"),
        _ => None,
    }
}

pub fn is_font_mime(mime: &str) -> bool {
    matches!(mime, "font/ttf" | "font/otf" | "font/collection")
}

/// The names in a comma-separated family list, in order of preference.
pub fn families(list: &str) -> impl Iterator<Item = &str> {
    list.split(',')
        .map(|name| name.trim().trim_matches(['"', '\'']).trim())
        .filter(|name| !name.is_empty())
}

impl Node {
    /// The first family a text layer asks for.
    pub fn family(&self) -> Option<&str> {
        (self.kind == Kind::Text)
            .then(|| families(&self.font_family).next())
            .flatten()
    }

    /// The first family of the layer and of each span that names its own.
    pub fn font_families(&self) -> BTreeSet<&str> {
        let spans = self.typography.spans.iter();
        let own = spans.filter_map(|span| families(span.font_family.as_deref()?).next());
        let own = own.filter(|_| self.kind == Kind::Text);
        self.family().into_iter().chain(own).collect()
    }
}

impl Document {
    /// The first family of every text layer and span, with the layers that use it. Instances are
    /// included when the document is expanded.
    pub fn font_usage(&self) -> BTreeMap<&str, Vec<&str>> {
        let mut usage: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for node in self.nodes.values() {
            for family in node.font_families() {
                usage.entry(family).or_default().push(&node.id);
            }
        }
        usage
    }
}
