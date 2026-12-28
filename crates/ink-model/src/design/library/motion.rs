//! Motion styles that come with a library. The library's version always wins, because its copies
//! have no history to compare.

use super::super::motion_styles::mention;
use super::*;

impl Names<'_> {
    /// Renames the styles that a copied layer follows to what they are called here.
    pub(super) fn motion(&self, motion: &mut Animations) {
        for entry in motion.values_mut() {
            if let Some(mut link) = MotionLink::of(entry) {
                link.style = self.shared(&link.style);
                *entry = Open::Later(json!(link));
            }
        }
    }
}

/// The library's motion styles by the names they have here.
pub(super) fn copied(library: &Document, names: &Names) -> MotionStyles {
    let styles = library.design.motion_styles.iter();
    styles
        .map(|(name, style)| (names.shared(name), style.clone()))
        .collect()
}

/// What changes about the copies. One that the library dropped stays while `layers`, which are
/// this document's own, follow it.
pub(super) fn changes<'a>(
    doc: &Document,
    names: &Names,
    wanted: &MotionStyles,
    layers: impl Iterator<Item = &'a Node>,
) -> Patch {
    let here = &doc.design.motion_styles;
    let new = wanted
        .iter()
        .filter(|(name, style)| here.get(*name) != Some(*style));
    let mut out: Patch = new
        .map(|(name, style)| (name.clone(), json!(style)))
        .collect();
    let prefix = names.shared("");
    let gone = here.keys().filter(|name| name.starts_with(&prefix));
    let gone: Vec<&String> = gone.filter(|name| !wanted.contains_key(*name)).collect();
    if gone.is_empty() {
        return out;
    }
    let mut used = Vec::new();
    for node in layers {
        mention(node, "", &mut used);
    }
    for name in gone {
        if !used.iter().any(|(style, _)| style == name) {
            out.insert(name.clone(), Value::Null);
        }
    }
    out
}
