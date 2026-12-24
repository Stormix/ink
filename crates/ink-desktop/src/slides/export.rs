//! The deck as a PDF, one page per slide.

use ink_scene::{SvgOptions, deck};
use rune::{FileDialogOptions, Tx};

use crate::{
    exports::{changes, with_ending, write_new},
    settings::{t, tn},
    state::Ink,
};

pub fn all(s: &mut Ink, tx: &mut Tx) {
    super::refresh(s);
    let slides = s
        .ext
        .slides
        .deck
        .as_ref()
        .map_or(vec![], |deck| deck.visible());
    save(s, slides, tx);
}

/// Exports the slides picked in the list, in deck order.
pub fn selected(s: &mut Ink, tx: &mut Tx) {
    super::refresh(s);
    let state = &s.ext.slides;
    let slides = state.deck.as_ref().map_or(vec![], |deck| {
        let mut slides = deck.visible();
        slides.retain(|id| state.picked.contains(id));
        slides
    });
    save(s, slides, tx);
}

fn save(s: &mut Ink, slides: Vec<String>, tx: &mut Tx) {
    if s.ext.slides.exporting || !s.finish_drafts() {
        return;
    }
    // Finishing a draft can commit an edit.
    super::refresh(s);
    let Some(deck) = &s.ext.slides.deck else {
        return;
    };
    if slides.is_empty() {
        s.say(t("No visible slides to export"), "");
        return;
    }
    let (document, scene) = (deck.document.clone(), deck.scene.clone());
    let file = s.file_name();
    let name: String = file
        .strip_suffix(".ink")
        .unwrap_or(&file)
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c })
        .collect();
    let options = FileDialogOptions {
        title: t("Export slides").into(),
        file_name: Some(format!("{name}.pdf")),
        filters: vec![(t("PDF document").into(), vec!["pdf".into()])],
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ending(path, &["pdf"]),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        s.ext.slides.exporting = true;
        let scale = SvgOptions::default().raster_scale;
        s.link.run(
            move || {
                let pdf = deck::pdf(&document, &scene, &slides, scale)?;
                write_new(&path, &pdf.bytes)?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                Ok((name.into_owned(), slides.len(), pdf.warnings))
            },
            |s, result: Result<(String, usize, Vec<String>), String>, _| {
                s.ext.slides.exporting = false;
                match result {
                    Ok((name, count, warnings)) => {
                        let slides = tn(count, "{0} slide", "{0} slides");
                        let mut detail = format!("{name} · {slides}");
                        if !warnings.is_empty() {
                            detail += &format!(" · {}", changes(&warnings));
                        }
                        s.say(t("Exported"), detail);
                    }
                    Err(error) => s.fail(t("The slides couldn’t be exported"), error),
                }
            },
        );
    });
}
