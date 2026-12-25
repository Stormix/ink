//! Preview colours without writing drafts to the preferences store.

use std::{fs::File, io::Read, path::Path, sync::Arc};

use rune::{El, FileDialogOptions, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, RadioGroup, RadioItem, SegmentedControl};
use serde::{Deserialize, Serialize};

use super::{Panel, change, close, prefs, t, tf};
use crate::{
    state::Ink,
    theme::{self, Imported, Look, Looks, ThemeError, kit},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Book {
    pub looks: Looks,
    imports: Vec<Arc<Imported>>,
}

// Keep both selections and their palettes in one atomic preference. Store only
// the colours we use, never file paths, CSS or embedded images.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    dark: Option<usize>,
    light: Option<usize>,
    classic: bool,
    near_black: bool,
    themes: Vec<String>,
}

impl Book {
    pub fn read(value: &str) -> Self {
        let Ok(saved) = serde_json::from_str::<Saved>(value) else {
            return Self::default();
        };
        let mut book = Self::default();
        book.looks.near_black = saved.near_black;
        if saved.classic {
            book.looks.dark = Look::Classic;
        }
        for (index, json) in saved.themes.iter().enumerate() {
            let Ok(import) = Imported::parse(json) else {
                continue;
            };
            let import = Arc::new(import);
            if saved.dark == Some(index) && import.has(true) {
                book.looks.dark = Look::Imported(import.clone());
            }
            if saved.light == Some(index) && import.has(false) {
                book.looks.light = Look::Imported(import.clone());
            }
            book.imports.push(import);
        }
        book
    }

    pub fn encode(&self) -> String {
        let index = |look: &Look| match look {
            Look::Imported(theme) => self.imports.iter().position(|item| item == theme),
            _ => None,
        };
        serde_json::to_string(&Saved {
            dark: index(&self.looks.dark),
            light: index(&self.looks.light),
            classic: self.looks.dark == Look::Classic,
            near_black: self.looks.near_black,
            themes: self.imports.iter().map(|theme| theme.to_json()).collect(),
        })
        .expect("colour preferences contain only strings, indices and flags")
    }

    fn look(&self, dark: bool) -> &Look {
        if dark {
            &self.looks.dark
        } else {
            &self.looks.light
        }
    }
}

fn name(look: &Look, dark: bool) -> &str {
    match look {
        Look::Standard if dark => "Blume Soft",
        Look::Standard => t("Ink Light"),
        Look::Classic => t("Ink Classic"),
        Look::Imported(file) => file.name(),
    }
}

pub(super) fn current(book: &Book) -> &str {
    let dark = theme::is_dark();
    name(book.look(dark), dark)
}

pub(super) struct Editor {
    book: Book,
    pub dark: bool,
    from_prefs: bool,
    loading: Option<Arc<()>>,
    error: Option<String>,
}

impl Editor {
    pub fn new(from_prefs: bool) -> Self {
        Self {
            book: (*prefs().colours).clone(),
            dark: theme::is_dark(),
            from_prefs,
            loading: None,
            error: None,
        }
    }

    fn choose(&mut self, look: Look) {
        if self.dark {
            self.book.looks.dark = look;
        } else {
            self.book.looks.light = look;
        }
        self.error = None;
        theme::apply(&self.book.looks);
    }

    fn add(&mut self, file: Imported, tx: &mut Tx) {
        let file = Arc::new(file);
        let index = self
            .book
            .imports
            .iter()
            .position(|item| item == &file)
            .unwrap_or_else(|| {
                self.book.imports.push(file.clone());
                self.book.imports.len() - 1
            });
        if !file.has(self.dark) {
            self.dark = !self.dark;
        }
        self.choose(Look::Imported(file));
        tx.scroll_into_view(format!("colours/imported/{index}"));
    }

    fn is_loading(&self, request: &Arc<()>) -> bool {
        self.loading
            .as_ref()
            .is_some_and(|id| Arc::ptr_eq(id, request))
    }
}

pub(super) fn finish(s: &mut Ink, save: bool) {
    let Some(editor) = s.ext.settings.colours.take() else {
        return;
    };
    if save {
        change(|p| p.colours = Arc::new(editor.book));
    }
    theme::apply(&prefs().colours.looks);
    s.ext.settings.open = editor.from_prefs.then_some(Panel::Preferences);
}

fn explain(error: ThemeError) -> String {
    match error {
        ThemeError::TooLarge => t("Choose a theme file up to 1 MB.").into(),
        ThemeError::NotJson => t("Choose a valid JSON file.").into(),
        ThemeError::Version => t("Ink supports T3 theme version 1.").into(),
        ThemeError::Name => t("Use a single-line theme name of 1 to 48 characters.").into(),
        ThemeError::Appearance => t("The theme needs a dark or light appearance.").into(),
        ThemeError::NoColors => t("No usable theme colours were found.").into(),
        ThemeError::Color { role, value } => tf("Invalid colour for {0} — {1}", &[&role, &value]),
    }
}

fn load(path: &Path) -> Result<Imported, String> {
    let read = || -> std::io::Result<_> {
        let file = File::open(path)?;
        let mut bytes = vec![];
        file.take(theme::MAX_THEME_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(|e| tf("Couldn’t read this theme. {0}", &[&e.to_string()]))?;
    if bytes.len() > theme::MAX_THEME_BYTES {
        return Err(explain(ThemeError::TooLarge));
    }
    let json = std::str::from_utf8(&bytes).map_err(|_| explain(ThemeError::NotJson))?;
    Imported::parse(json).map_err(explain)
}

fn import(s: &mut Ink, tx: &mut Tx) {
    let Some(editor) = &mut s.ext.settings.colours else {
        return;
    };
    let request = Arc::new(());
    editor.loading = Some(request.clone());
    editor.error = None;
    let options = FileDialogOptions {
        title: t("Import T3 theme").into(),
        filters: vec![(t("T3 theme").into(), vec!["json".into()])],
        ..FileDialogOptions::default()
    };
    tx.open_files(options, move |s: &mut Ink, answer, tx| {
        let Some(editor) = &mut s.ext.settings.colours else {
            return;
        };
        if !editor.is_loading(&request) {
            return;
        }
        let path = match answer {
            Ok(paths) => paths.and_then(|paths| paths.into_iter().next()),
            Err(error) => {
                editor.error = Some(error.to_string());
                tx.scroll_into_view("colours/error");
                None
            }
        };
        let Some(path) = path else {
            editor.loading = None;
            return;
        };
        s.link.run(
            move || load(&path),
            move |s, result, tx| {
                let Some(editor) = &mut s.ext.settings.colours else {
                    return;
                };
                if !editor.is_loading(&request) {
                    return;
                }
                editor.loading = None;
                match result {
                    Ok(file) => editor.add(file, tx),
                    Err(error) => {
                        editor.error = Some(error);
                        tx.scroll_into_view("colours/error");
                    }
                }
            },
        );
    });
}

fn remove(s: &mut Ink) {
    let Some(editor) = &mut s.ext.settings.colours else {
        return;
    };
    let book = &mut editor.book;
    let Look::Imported(file) = book.look(editor.dark).clone() else {
        return;
    };
    book.imports.retain(|entry| entry != &file);
    for look in [&mut book.looks.dark, &mut book.looks.light] {
        if matches!(look, Look::Imported(entry) if *entry == file) {
            *look = Look::Standard;
        }
    }
    theme::apply(&book.looks);
}

fn choices(editor: &Editor) -> El {
    let dark = editor.dark;
    let selected = editor.book.look(dark);
    let item = |key: &str, look: Look, detail: &str| {
        RadioItem::new(name(&look, dark), &look == selected)
            .key(key)
            .description(t(detail))
            .on_select(move |s: &mut Ink| {
                if let Some(editor) = &mut s.ext.settings.colours {
                    editor.choose(look.clone());
                }
            })
    };
    let mut group = RadioGroup::new()
        .key("colours/list")
        .label(t("Colour themes"))
        .hide_label()
        .item(item(
            "colours/standard",
            Look::Standard,
            if dark {
                "Near-black with violet accents"
            } else {
                "White with blue accents"
            },
        ));
    if dark {
        group = group.item(item(
            "colours/classic",
            Look::Classic,
            "Graphite with blue accents",
        ));
    }
    for (i, theme) in editor.book.imports.iter().enumerate() {
        if theme.has(dark) {
            group = group.item(item(
                &format!("colours/imported/{i}"),
                Look::Imported(theme.clone()),
                "T3 theme",
            ));
        }
    }
    group.build(&kit())
}

pub(super) fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(editor) = &s.ext.settings.colours else {
        return;
    };
    let k = &*kit();
    let tokens = theme::ink();
    let mode = SegmentedControl::new(&[t("Dark"), t("Light")], Some(usize::from(!editor.dark)))
        .key("colours/mode")
        .label(t("Preview appearance"))
        .on_pick(|s: &mut Ink, index, _| {
            if let Some(editor) = &mut s.ext.settings.colours {
                editor.dark = index == 0;
            }
        })
        .build(k);
    let swatches = [
        tokens.canvas,
        k.c.bg_base,
        tokens.field,
        tokens.selection,
        k.c.text_base,
    ];
    let mut body = col()
        .w_full()
        .px(16.)
        .pt(6.)
        .pb(16.)
        .gap(14.)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(5.)
                .child(mode)
                .child(el().grow(1.))
                .children(
                    swatches.map(|c| crate::widgets::dot(c, 16.).border(1., k.c.border_base)),
                ),
        )
        .child(choices(editor));
    if let Look::Imported(file) = editor.book.look(editor.dark) {
        let both = editor.book.look(!editor.dark) == &Look::Imported(file.clone());
        if editor.dark {
            let near_black = editor.book.looks.near_black;
            body = body.child(
                super::preferences::toggle(
                    "Lift pure black to near-black",
                    "",
                    near_black,
                    |s, on| {
                        if let Some(editor) = &mut s.ext.settings.colours {
                            let looks = &mut editor.book.looks;
                            looks.near_black = on;
                            theme::apply(looks);
                        }
                    },
                )
                .key("colours/near-black"),
            );
        }
        body = body.child(
            row().child(
                Button::new(t(if both {
                    "Remove from both appearances"
                } else {
                    "Remove imported theme"
                }))
                .variant(ButtonVariant::Neutral)
                .on_press(remove)
                .build(k)
                .key("colours/remove"),
            ),
        );
    }
    if let Some(error) = &editor.error {
        body = body.child(
            text(error)
                .key("colours/error")
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap(),
        );
    }
    let busy = editor.loading.is_some();
    let footer = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(
            Button::new(t(if busy {
                "Loading…"
            } else {
                "Import T3 theme…"
            }))
            .variant(ButtonVariant::Neutral)
            .disabled(busy)
            .on_press(import)
            .build(k)
            .key("colours/import"),
        )
        .child(el().grow(1.))
        .child(
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Neutral)
                .on_press(close)
                .build(k)
                .key("colours/cancel"),
        )
        .child(
            Button::new(t("Save"))
                .variant(ButtonVariant::Contrast)
                .disabled(busy)
                .on_press(|s: &mut Ink| finish(s, true))
                .build(k)
                .key("colours/save"),
        );
    // Fixed for each case, so picking a theme never moves the choices under the pointer.
    let height = if editor.book.imports.is_empty() && editor.error.is_none() {
        302.
    } else {
        442.
    };
    Dialog::new("colour-themes", t("Colour themes"))
        .open(true)
        .width(448.)
        .height((s.view.size[1] - 72.).clamp(300., height))
        .description(t("Choose separate colours for light and dark. Previewing keeps your current mode setting."))
        .body_scrollable(true)
        .child(body)
        .footer(footer)
        .on_close(close)
        .build(k, layer);
}
