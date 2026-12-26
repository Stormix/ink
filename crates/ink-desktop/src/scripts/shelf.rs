//! Scripts to choose from: the presets that come with Ink and the user's own folder.

use std::{collections::HashMap, io::Write, path::PathBuf};

use ink_engine::Engine;
use ink_model::{Batch, DEFAULT_PAGE, Document};
use ink_owner::Library;
use ink_scene::deck::{Picture, Slide};
use ink_script::{Header, PRESETS, Preset, Request};
use rune::{FileDialogOptions, Pixels, Tx};

use super::{Form, run::read};
use crate::{settings::t, state::Ink};

/// The space a preview fits in, in points.
pub const BOX: [f32; 2] = [96., 64.];
const MAX_OWN: usize = 200;

#[derive(Default)]
pub struct Shelf {
    filled: bool,
    previews: HashMap<&'static str, Pixels>,
    pub own: Vec<Own>,
}

/// A script in the user's folder.
pub struct Own {
    pub name: String,
    pub path: PathBuf,
}

impl Shelf {
    pub fn preview(&self, id: &str) -> Option<&Pixels> {
        self.previews.get(id)
    }
}

/// `scripts` in Ink's data folder.
fn folder() -> Result<PathBuf, String> {
    Library::default_root()
        .map(|root| root.join("scripts"))
        .map_err(|error| error.to_string())
}

/// Draws the previews and lists the user's folder, once.
pub fn fill(s: &mut Ink, display: f32) {
    if std::mem::replace(&mut s.ext.scripts.shelf.filled, true) {
        return;
    }
    list(s);
    s.link.run(
        move || {
            PRESETS
                .iter()
                .filter_map(|preset| Some((preset.id, draw(preset, display)?)))
                .collect::<Vec<_>>()
        },
        |s, pictures, _| {
            for (id, picture) in pictures {
                let pixels = Pixels::from_shared(picture.width, picture.height, picture.rgba);
                s.ext.scripts.shelf.previews.insert(id, pixels);
            }
        },
    );
}

/// A preset with its default inputs, on a blank page.
fn draw(preset: &Preset, display: f32) -> Option<Picture> {
    let document = Document::default();
    let output = ink_script::run(Request::new(&document, DEFAULT_PAGE, preset.source)).ok()?;
    let mut engine = Engine::new(document).ok()?;
    let batch = Batch {
        author: "preview".into(),
        request_id: preset.id.into(),
        base_revision: engine.document().revision,
        label: String::new(),
        commands: output.commands,
    };
    engine.apply_on(DEFAULT_PAGE, batch).ok()?;
    let scene = ink_scene::resolve(engine.document());
    let slide = Slide::new(&scene, &output.frame?).ok()?;
    let scale = (BOX[0] / slide.width).min(BOX[1] / slide.height) * display;
    slide.picture(engine.document(), scale).ok()
}

pub fn list(s: &mut Ink) {
    s.link.run(
        || {
            let mut own: Vec<Own> = folder()
                .ok()
                .and_then(|folder| std::fs::read_dir(folder).ok())
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("js"))
                })
                .take(MAX_OWN)
                .filter_map(|path| {
                    let header = Header::parse(&read(&path).ok()?).ok()?;
                    let stem = path.file_stem()?.to_string_lossy().into_owned();
                    Some(Own {
                        name: header.name.unwrap_or(stem),
                        path,
                    })
                })
                .collect();
            own.sort_by_key(|script| script.name.to_lowercase());
            own
        },
        |s, own, _| s.ext.scripts.shelf.own = own,
    );
}

pub fn choose(s: &mut Ink, preset: &Preset, tx: &mut Tx) {
    let form = Form::new(preset.name.into(), preset.source.into(), None);
    show(s, form.map_err(|error| error.to_string()), tx);
}

fn show(s: &mut Ink, result: Result<Form, String>, tx: &mut Tx) {
    match result {
        Ok(form) => {
            let state = &mut s.ext.scripts;
            if matches!(state.other, Some(super::Other::Draft(_))) {
                state.other = None;
            }
            state.chosen = Some(form);
            crate::extensions::open_scripts(s);
            tx.scroll_to_instant("scripts", 0., 0.);
        }
        Err(error) => s.fail(t("The script couldn’t be opened"), error),
    }
}

/// Reads a script file and shows its inputs. It does not run.
pub fn open(s: &mut Ink, path: PathBuf) {
    let tab = s.tab_id;
    s.link.run(
        move || {
            let source = read(&path)?;
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            Ok((name, source, path))
        },
        move |s, result: Result<_, String>, tx| {
            if s.tab_id != tab {
                return;
            }
            let form = result.and_then(|(name, source, path)| {
                Form::new(name, source, Some(path)).map_err(|error| error.to_string())
            });
            show(s, form, tx);
        },
    );
}

pub fn open_file(_: &mut Ink, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t("Open script").into(),
        filters: vec![("JavaScript".into(), vec!["js".into()])],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |s: &mut Ink, answer, _| match answer {
        Ok(Some(path)) => open(s, path),
        Ok(None) => {}
        Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
    });
}

/// Copies a script into the user's folder, where it can be edited in any program.
pub fn keep(s: &mut Ink, name: String, source: String) {
    s.link.run(
        move || -> Result<PathBuf, String> {
            let folder = folder()?;
            std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
            let safe: String = name
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .take(60)
                .collect();
            let safe = match safe.trim_matches('-') {
                "" => "script",
                safe => safe,
            };
            for number in 1..1000 {
                let file = match number {
                    1 => format!("{safe}.js"),
                    number => format!("{safe} {number}.js"),
                };
                let path = folder.join(file);
                match std::fs::File::create_new(&path) {
                    Ok(mut file) => {
                        file.write_all(source.as_bytes())
                            .map_err(|error| error.to_string())?;
                        return Ok(path);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.to_string()),
                }
            }
            Err("There are too many scripts with this name".into())
        },
        |s, result, _| match result {
            Ok(path) => {
                s.say(t("Saved to your scripts"), path.display().to_string());
                list(s);
                open(s, path);
            }
            Err(error) => s.fail(t("The script couldn’t be saved"), error),
        },
    );
}
