//! Font files stored in the document. Nothing here installs a font in Windows.

use std::{collections::BTreeSet, path::PathBuf};

use ink_model::{Command, Patch, TextSpan, families};
use rune::{FileDialogOptions, Tx};
use serde::Deserialize;
use serde_json::json;

use super::with_family;
use crate::{
    settings::{t, tf, tn},
    state::{Ink, new_id, patch},
};

mod files;
pub use files::is_font;
use files::{Addition, KINDS, Read, addition, read, store};

/// Attaches the font files among dropped `paths` and returns the others.
pub fn take_fonts(s: &mut Ink, paths: &[PathBuf]) -> Vec<PathBuf> {
    let (fonts, others): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(|path| is_font(path));
    if !fonts.is_empty() {
        let tab = s.tab_id;
        attach(s, tab, fonts);
    }
    others
}

pub fn choose_files(s: &mut Ink, tx: &mut Tx) {
    let tab = s.tab_id;
    let kinds = KINDS.iter().map(|kind| kind.to_string()).collect();
    let options = FileDialogOptions {
        title: t("Add fonts to this document").into(),
        filters: vec![(t("Fonts").into(), kinds)],
        ..FileDialogOptions::default()
    };
    tx.open_files(options, move |s: &mut Ink, answer, _| match answer {
        Ok(Some(paths)) => attach(s, tab, paths),
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), format!("{error:?}")),
    });
}

/// Adds files to the design in a tab, which can be in the background once they are read.
fn attach(s: &mut Ink, tab: u64, paths: Vec<PathBuf>) {
    s.link.run(
        move || {
            paths
                .iter()
                .map(|path| read(path))
                .collect::<Vec<Result<Read, String>>>()
        },
        move |s, files, _| {
            crate::tabs::with(s, tab, |s| add(s, files));
        },
    );
}

fn add(s: &mut Ink, files: Vec<Result<Read, String>>) {
    let Addition {
        commands,
        errors,
        added,
        names,
    } = addition(&s.committed().document, files, || new_id("font"));
    if !commands.is_empty() && !s.apply("Add fonts", commands) {
        return;
    }
    let list = names.into_iter().collect::<Vec<_>>().join(", ");
    if !errors.is_empty() {
        s.fail(
            tn(
                errors.len(),
                "{0} font couldn’t be added",
                "{0} fonts couldn’t be added",
            ),
            errors.join("\n"),
        );
    } else if added == 0 {
        s.say(
            t("Nothing to add"),
            t("These fonts are already in the document"),
        );
    } else {
        s.say(tn(added, "{0} style added", "{0} styles added"), list);
    }
}

/// Takes a file and every face in it out of the document's fonts.
pub fn remove(s: &mut Ink, asset: &str) {
    s.finish_drafts();
    let mut fonts = s.committed().document.fonts.clone();
    fonts.retain(|font| font.asset != asset);
    s.apply("Remove font", vec![store(&fonts)]);
}

pub fn remove_family(s: &mut Ink, family: &str) {
    s.finish_drafts();
    let document = s.committed().document.clone();
    let files: BTreeSet<&str> = document
        .fonts
        .iter()
        .filter(|font| font.family == family)
        .map(|font| font.asset.as_str())
        .collect();
    let fonts: Vec<_> = document
        .fonts
        .iter()
        .filter(|font| !files.contains(font.asset.as_str()))
        .cloned()
        .collect();
    s.apply("Remove font", vec![store(&fonts)]);
}

/// `spans` with `family` where they ask for `missing`, or `None` when none does.
fn swap_spans(spans: &[TextSpan], missing: &str, family: &str) -> Option<Patch> {
    let mut spans = spans.to_vec();
    let mut changed = false;
    for list in spans
        .iter_mut()
        .filter_map(|span| span.font_family.as_mut())
    {
        if families(list).next() == Some(missing) {
            *list = with_family(list, family);
            changed = true;
        }
    }
    changed.then(|| patch([("typography", json!({ "spans": spans }))]))
}

/// Uses `family` wherever a layer, a span or an instance override asks for `missing`, on every
/// page.
pub fn replace(s: &mut Ink, missing: &str, family: &str) {
    s.finish_drafts();
    let asks = |list: &str| families(list).next() == Some(missing);
    let swap = |list: &str| patch([("font_family", json!(with_family(list, family)))]);
    let list = |patch: &Patch| Some(patch.get("font_family")?.as_str()?.to_owned());
    let mut commands = vec![];
    let mut styles = Patch::new();
    for (name, style) in &s.full().design.styles {
        let own = style.text.as_ref().map(|look| look.font_family.as_str());
        let bound = style.bindings.contains_key("font_family");
        if let Some(own) = own.filter(|own| !bound && asks(own)) {
            let mut style = style.clone();
            let next = ink_model::Term::Text(with_family(own, family));
            if style.set("font_family", &next).is_ok() {
                styles.insert(name.clone(), json!(style));
            }
        }
    }
    if !styles.is_empty() {
        commands.push(ink_model::set_design(json!({ "styles": styles })));
    }
    for node in s.committed().document.nodes.values() {
        let design = &node.design;
        // Its style decides the font, and was changed above.
        let styled = design.styles.contains_key(&ink_model::StyleKind::Text)
            && design.local.get("font_family") != Some(&true);
        let mut fields = swap_spans(&node.typography.spans, missing, family).unwrap_or_default();
        if !styled && node.family().is_some_and(|own| own == missing) {
            fields.extend(swap(&node.font_family));
        }
        if !fields.is_empty() {
            commands.push(Command::Update {
                id: node.id.clone(),
                patch: fields,
            });
        }
        for (target, fields) in &node.overrides {
            let spans = fields.get("typography").and_then(|kind| kind.get("spans"));
            let spans = spans.and_then(|spans| Vec::<TextSpan>::deserialize(spans).ok());
            let mut changed =
                swap_spans(&spans.unwrap_or_default(), missing, family).unwrap_or_default();
            if let Some(list) = list(fields).filter(|list| asks(list)) {
                changed.extend(swap(&list));
            }
            if !changed.is_empty() {
                commands.push(Command::Override {
                    id: node.id.clone(),
                    target: target.clone(),
                    patch: changed,
                });
            }
        }
    }
    if commands.is_empty() {
        s.say(
            tf("{0} comes from a variable", &[missing]),
            t("Change the variable’s value to replace the font"),
        );
        return;
    }
    let count = commands.len();
    // The layers can be on any page.
    commands.push(Command::DocumentScope);
    if s.apply("Replace font", commands) {
        s.say(
            tf("{0} replaced with {1}", &[missing, family]),
            tn(count, "{0} layer changed", "{0} layers changed"),
        );
    }
}

/// Gives Rune the attached fonts, so the caret of the field being typed in matches the canvas.
/// Fonts it already has cost nothing.
pub fn load(s: &Ink, tx: &mut Tx) {
    let document = &s.committed().document;
    let files: BTreeSet<&str> = document
        .fonts
        .iter()
        .map(|font| font.asset.as_str())
        .collect();
    for id in files {
        if let Some(asset) = document.assets.get(id) {
            tx.add_font(asset.data.clone());
        }
    }
}
