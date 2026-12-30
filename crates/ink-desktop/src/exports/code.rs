//! Copying and exporting the selection as HTML that is laid out like the design, with a stylesheet
//! or Tailwind classes. See `docs/export.md`.

use ink_scene::{CodeOptions, CodeStyle};
use rune::{ClipboardOffer, FileDialogOptions, Tx};

use super::{CLIPBOARD_LIMIT, Job, Report, clean, finish, with_ending, write_new};
use crate::{
    settings::{t, tf},
    state::Ink,
};

pub(super) fn name(style: CodeStyle) -> &'static str {
    match style {
        CodeStyle::Css => "HTML and CSS",
        CodeStyle::Tailwind => "Tailwind",
    }
}

/// The code for a selection. Components can be on other pages, so it reads the whole design.
fn write(
    design: &ink_model::Document,
    job: &Job,
    style: CodeStyle,
    page: bool,
) -> Result<(String, Report), String> {
    let options = CodeOptions {
        style,
        page,
        ..CodeOptions::default()
    };
    let code = ink_scene::code(design, &job.scene, &job.ids(), options)?;
    Ok((code.markup, job.report(code.warnings)))
}

/// Puts the styles and the markup on the clipboard as text, to paste into a project.
pub fn copy(s: &mut Ink, style: CodeStyle, _: &mut Tx) {
    let Some(job) = Job::new(s) else { return };
    let design = s.owner.snapshot().document;
    s.ext.exports.copies += 1;
    let copy = s.ext.exports.copies;
    s.link.run(
        move || {
            let (markup, report) = write(&design, &job, style, false)?;
            if markup.len() > CLIPBOARD_LIMIT {
                return Err(tf(
                    "It is larger than the {0} MB the clipboard can take. Export a file instead",
                    &[&(CLIPBOARD_LIMIT / 1024 / 1024).to_string()],
                ));
            }
            Ok((markup, report))
        },
        move |s, result: Result<(String, Report), String>, tx| {
            if s.ext.exports.copies != copy {
                return;
            }
            let (markup, report) = match result {
                Ok(done) => done,
                Err(error) => return s.fail(t("The selection couldn’t be copied"), error),
            };
            let done =
                move |s: &mut Ink, result: Result<(), rune::CopyError>, _: &mut Tx| match result {
                    Ok(()) => finish(s, tf("Copied as {0}", &[name(style)]), "", report),
                    Err(rune::CopyError::Superseded) => {}
                    Err(error) => {
                        s.fail(t("The selection couldn’t be copied"), error.to_string());
                    }
                };
            tx.copy_formats_then(ClipboardOffer::new().text(markup), done);
        },
    );
}

/// Asks for a new file and writes the selection to it as a page that opens in a browser.
pub fn export(s: &mut Ink, style: CodeStyle, tx: &mut Tx) {
    let Some(job) = Job::new(s) else { return };
    let design = s.owner.snapshot().document;
    let layer = match job.ids.as_slice() {
        [id] => s.committed().node(id).map(|node| node.name.clone()),
        _ => None,
    };
    let options = FileDialogOptions {
        title: tf("Export as {0}", &[name(style)]),
        file_name: Some(format!(
            "{}.html",
            clean(&layer.unwrap_or_else(|| job.document.name.clone()))
        )),
        filters: vec![(t("Web page").into(), vec!["html".into(), "htm".into()])],
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ending(path, &["html", "htm"]),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        s.link.run(
            move || {
                let (markup, report) = write(&design, &job, style, true)?;
                write_new(&path, markup.as_bytes())?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                Ok((name.into_owned(), report))
            },
            |s, result: Result<(String, Report), String>, _| match result {
                Ok((name, report)) => finish(s, t("Exported").into(), &name, report),
                Err(error) => s.fail(t("The selection couldn’t be exported"), error),
            },
        );
    });
}
