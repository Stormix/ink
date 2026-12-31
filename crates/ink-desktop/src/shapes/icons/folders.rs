use crate::widgets::Button;
use ink_owner::icons::Store;
use ink_pen::svg::{IconFolder, icon_folder};
use rune::{El, FileDialogOptions, ScrollSpec, Shape, TextEdit, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize};

use super::{Picker, refresh};
use crate::{
    settings::{t, tf, tn},
    state::Ink,
    theme::kit,
};

#[derive(Default)]
pub(super) enum Panel {
    #[default]
    Grid,
    Licenses,
    Busy(&'static str),
    Review(IconFolder, bool),
    Remove(String),
    Error(String),
}

pub(super) fn load(s: &mut Ink) {
    let picker = &mut s.ext.shapes.icons;
    picker.generation += 1;
    let generation = picker.generation;
    s.link.run(
        || Store::local()?.load(),
        move |s, result, _| {
            let picker = &mut s.ext.shapes.icons;
            if generation != picker.generation {
                return;
            }
            match result {
                Ok(catalog) => {
                    picker.catalog = catalog;
                    if !picker
                        .catalog
                        .libraries()
                        .any(|lib| lib.id == picker.library)
                    {
                        picker.library.clear();
                    }
                    refresh(s);
                }
                Err(error) => picker.panel = Panel::Error(error.to_string()),
            }
        },
    );
}

fn browse(_: &mut Ink, tx: &mut Tx) {
    tx.open_folder(
        FileDialogOptions {
            title: t("Import icon folder").into(),
            ..Default::default()
        },
        |s: &mut Ink, answer, _| {
            let picker = &mut s.ext.shapes.icons;
            let path = match answer {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(error) => {
                    picker.panel = Panel::Error(error.to_string());
                    return;
                }
            };
            picker.generation += 1;
            let generation = picker.generation;
            picker.panel = Panel::Busy("Reading SVG files…");
            s.link.run(
                move || icon_folder(&path),
                move |s, result, _| {
                    let picker = &mut s.ext.shapes.icons;
                    if generation != picker.generation {
                        return;
                    }
                    picker.panel = match result {
                        Ok(folder) => {
                            let id = format!("local:{}", folder.name);
                            let replace = picker.catalog.libraries().any(|l| l.id == id);
                            Panel::Review(folder, replace)
                        }
                        Err(error) => Panel::Error(error),
                    };
                },
            );
        },
    );
}

fn confirm(s: &mut Ink) {
    let picker = &mut s.ext.shapes.icons;
    let action = std::mem::replace(&mut picker.panel, Panel::Busy("Updating icons…"));
    picker.generation += 1;
    let generation = picker.generation;
    s.link.run(
        move || {
            let store = Store::local()?;
            match action {
                Panel::Review(folder, replace) => {
                    let catalog = store.save(&folder.name, folder.paths, replace)?;
                    Ok((catalog, format!("local:{}", folder.name)))
                }
                Panel::Remove(name) => store.remove(&name).map(|catalog| (catalog, String::new())),
                _ => unreachable!(),
            }
        },
        move |s, result, _| {
            let picker = &mut s.ext.shapes.icons;
            if generation != picker.generation {
                return;
            }
            match result {
                Ok((catalog, library)) => {
                    picker.library = library;
                    picker.catalog = catalog;
                    picker.query = TextEdit::new("");
                    picker.panel = Panel::Grid;
                    refresh(s);
                }
                Err(error) => picker.panel = Panel::Error(error.to_string()),
            }
        },
    );
}

fn button(label: &'static str, variant: ButtonVariant, run: fn(&mut Ink)) -> El {
    Button::new(t(label))
        .variant(variant)
        .control_size(ControlSize::Regular)
        .on_press(run)
        .build(&crate::theme::action_kit(variant))
}

pub(super) fn footer(picker: &Picker) -> El {
    let k = &*kit();
    let count = tn(picker.found.len(), "{0} icon", "{0} icons");
    row()
        .w_full()
        .items_center()
        .gap(6.)
        .child(text(count).font(k.ty.small).color(k.c.text_muted).grow(1.))
        .child(button("Licences", ButtonVariant::Ghost, |s| {
            s.ext.shapes.icons.panel = Panel::Licenses
        }))
        .children(picker.library.starts_with("local:").then(|| {
            button("Remove family…", ButtonVariant::Ghost, |s| {
                let picker = &mut s.ext.shapes.icons;
                if let Some(name) = picker.library.strip_prefix("local:") {
                    picker.panel = Panel::Remove(name.to_owned());
                }
            })
            .key("remove-icon-family")
        }))
        .child(
            Button::new(t("Import icon folder…"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .on_press(browse)
                .build(k)
                .key("import-icon-folder"),
        )
}

fn cancel(s: &mut Ink) {
    s.ext.shapes.icons.panel = Panel::Grid;
}

pub(super) fn back() -> El {
    button("Back to icons", ButtonVariant::Neutral, cancel).key("back-to-icons")
}

pub(super) fn details(panel: &Panel, height: f32) -> (El, El) {
    let k = &*kit();
    let actions = |label, variant| {
        row()
            .gap(8.)
            .child(button("Cancel", ButtonVariant::Ghost, cancel).key("cancel-icon-family"))
            .child(button(label, variant, confirm).key("confirm-icon-family"))
    };
    let heading = |value: String| text(value).font(k.ty.ui_medium).color(k.c.text_base).wrap();
    let detail = |value: String| text(value).font(k.ty.ui).color(k.c.text_muted).wrap();
    let body = col().w_full().gap(8.);
    match panel {
        Panel::Review(folder, replace) => {
            let count = tn(folder.paths.len(), "{0} icon", "{0} icons");
            let title = tf(
                if *replace {
                    "Replace “{0}” with {1}?"
                } else {
                    "Import “{0}” with {1}?"
                },
                &[&folder.name, &count],
            );
            let samples = row()
                .gap(8.)
                .items_center()
                .children(folder.paths.iter().take(12).map(|(name, data)| {
                    let shape = Shape::new()
                        .fill_svg(data, k.c.text_base)
                        .view_box(24., 24.);
                    row()
                        .size(42., 42.)
                        .center()
                        .help(name.clone())
                        .child(el().size(24., 24.).shape(shape))
                }));
            let mut body = body.child(heading(title)).child(samples).child(detail(
                t("Ink saves a local copy. Scripts and connected agents can use these icons.")
                    .into(),
            ));
            if *replace {
                body = body.child(detail(
                    t("This replaces the whole family. Icons already in designs stay as they are.")
                        .into(),
                ));
            }
            if !folder.skipped.is_empty() {
                let skipped = tn(
                    folder.skipped.len(),
                    "{0} file skipped",
                    "{0} files skipped",
                );
                let list = col()
                    .gap(6.)
                    .children(
                        folder
                            .skipped
                            .iter()
                            .take(100)
                            .map(|message| detail(message.clone())),
                    )
                    .children(
                        (folder.skipped.len() > 100)
                            .then(|| detail(t("Showing the first 100 skipped files.").into())),
                    );
                let rows = (folder.skipped.len().min(6) as f32 * 24.).min(height);
                body = body.child(heading(skipped)).child(
                    k.scroll_bar(
                        col()
                            .key("skipped-icons")
                            .h(rows)
                            .scroll(ScrollSpec::default())
                            .child(list),
                    ),
                );
            }
            (
                body,
                actions(
                    if *replace {
                        "Replace family"
                    } else {
                        "Import icons"
                    },
                    ButtonVariant::Contrast,
                ),
            )
        }
        Panel::Remove(name) => (
            body.child(heading(tf("Remove “{0}” from Ink?", &[name])))
                .child(detail(
                    t("The original SVGs and icons already placed in designs stay as they are.")
                        .into(),
                )),
            actions("Remove family", ButtonVariant::Danger),
        ),
        Panel::Busy(message) => (body.child(detail(t(message).into())), el()),
        Panel::Error(message) => (
            body.child(heading(t("Couldn’t update icons").into()))
                .child(detail(message.clone())),
            back(),
        ),
        _ => unreachable!(),
    }
}
