//! The palettes the editor can wear, one for dark and one for light.

use std::{fs::File, io::Read, path::Path, sync::Arc};

use rune::{El, FileDialogOptions, Tx, col, el, row, text};
use rune_kit::Kit;
use serde::{Deserialize, Serialize};

use super::{change, preferences, prefs, t, tf};
use crate::{
    icons,
    state::Ink,
    theme::{self, Imported, Look, Looks, ThemeError, ink, kit},
    widgets::mini,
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
    #[serde(default)]
    blume: bool,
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
        if saved.blume {
            book.looks.dark = Look::Blume;
        } else if saved.classic {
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
            blume: self.looks.dark == Look::Blume,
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
        Look::Standard if dark => t("Ink Dark"),
        Look::Blume => "Blume Soft",
        Look::Standard => t("Ink Light"),
        Look::Classic => t("Ink Classic"),
        Look::Imported(file) => file.name(),
    }
}

/// An import that is on its way, and what went wrong with the last one.
#[derive(Default)]
pub(super) struct State {
    loading: Option<Arc<()>>,
    error: Option<String>,
}

impl State {
    fn is_loading(&self, request: &Arc<()>) -> bool {
        self.loading
            .as_ref()
            .is_some_and(|id| Arc::ptr_eq(id, request))
    }
}

fn edit(edit: impl FnOnce(&mut Book)) {
    change(|p| edit(Arc::make_mut(&mut p.colours)));
    theme::apply(&prefs().colours.looks);
}

fn choose(look: Look, dark: bool) {
    edit(|book| {
        if dark {
            book.looks.dark = look;
        } else {
            book.looks.light = look;
        }
    });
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

/// Adds a theme and wears it in the appearance on screen, or in the only one it has.
fn add(file: Imported, tx: &mut Tx) {
    let file = Arc::new(file);
    let dark = if file.has(theme::is_dark()) {
        theme::is_dark()
    } else {
        !theme::is_dark()
    };
    let mut index = 0;
    edit(|book| {
        index = book
            .imports
            .iter()
            .position(|item| item == &file)
            .unwrap_or_else(|| {
                book.imports.push(file.clone());
                book.imports.len() - 1
            });
        let look = Look::Imported(file.clone());
        if dark {
            book.looks.dark = look;
        } else {
            book.looks.light = look;
        }
    });
    tx.scroll_into_view(card_key(dark, &format!("imported/{index}")));
}

fn import(s: &mut Ink, tx: &mut Tx) {
    let request = Arc::new(());
    let state = &mut s.ext.settings.themes;
    state.loading = Some(request.clone());
    state.error = None;
    let options = FileDialogOptions {
        title: t("Import T3 theme").into(),
        filters: vec![(t("T3 theme").into(), vec!["json".into()])],
        ..FileDialogOptions::default()
    };
    tx.open_files(options, move |s: &mut Ink, answer, tx| {
        let state = &mut s.ext.settings.themes;
        if !state.is_loading(&request) {
            return;
        }
        let path = match answer {
            Ok(paths) => paths.and_then(|paths| paths.into_iter().next()),
            Err(error) => {
                state.error = Some(error.to_string());
                tx.scroll_into_view("colours/error");
                None
            }
        };
        let Some(path) = path else {
            state.loading = None;
            return;
        };
        s.link.run(
            move || load(&path),
            move |s, result, tx| {
                let state = &mut s.ext.settings.themes;
                if !state.is_loading(&request) {
                    return;
                }
                state.loading = None;
                match result {
                    Ok(file) => add(file, tx),
                    Err(error) => {
                        state.error = Some(error);
                        tx.scroll_into_view("colours/error");
                    }
                }
            },
        );
    });
}

fn remove(file: &Arc<Imported>) {
    edit(|book| {
        book.imports.retain(|entry| entry != file);
        for look in [&mut book.looks.dark, &mut book.looks.light] {
            if matches!(look, Look::Imported(entry) if entry == file) {
                *look = Look::Standard;
            }
        }
    });
}

const CARD: f32 = 148.;
const PICTURE: f32 = 92.;

fn card_key(dark: bool, id: &str) -> String {
    let mode = if dark { "dark" } else { "light" };
    format!("colours/{mode}/{id}")
}

/// The editor in one palette, small: layers, a frame with a selection, and the inspector.
fn picture(of: &Kit, selected: bool) -> El {
    let k = &*kit();
    let tokens = *of
        .extensions
        .get::<theme::Ink>()
        .expect("every kit carries Ink's tokens");
    let part = |x: f32, y: f32, w: f32, h: f32| el().size(w, h).absolute(x, y);
    let (edge, width) = if selected {
        (ink().selection, 2.)
    } else {
        (k.c.border_base, 1.)
    };
    el().size(CARD, PICTURE)
        .shrink_by(0.)
        .fill(tokens.canvas)
        .clip_rounded(k.radius.md)
        .border(width, edge)
        .a11y_hidden()
        .child(part(6., 6., 34., 80.).fill(of.c.bg_base))
        .child(part(10., 14., 22., 3.).fill(of.c.text_muted))
        .child(part(9., 21., 28., 8.).fill(tokens.row))
        .child(part(10., 34., 18., 3.).fill(of.c.text_muted))
        .child(part(10., 42., 24., 3.).fill(of.c.text_muted))
        .child(part(52., 20., 44., 52.).fill(of.c.white))
        .child(part(57., 27., 34., 22.).border(3.5, theme::opposite(tokens.selection)))
        .child(part(58., 28., 32., 20.).border(1.5, tokens.selection))
        .child(part(108., 6., 34., 80.).fill(of.c.bg_base))
        .child(part(112., 14., 26., 6.).fill(of.c.border_base))
        .child(part(112., 24., 26., 6.).fill(of.c.border_base))
        .child(part(112., 70., 26., 10.).fill(of.c.bg_accent))
}

fn card(id: &str, look: Look, dark: bool, book: &Book) -> El {
    let k = &*kit();
    let selected = book.look(dark) == &look;
    let label = name(&look, dark).to_owned();
    let preview = theme::preview(&look, dark, book.looks.near_black);
    let (font, color) = if selected {
        (k.ty.ui_medium, k.c.text_base)
    } else {
        (k.ty.ui, k.c.text_muted)
    };
    let mut title = row()
        .w_full()
        .min_h(22.)
        .items_center()
        .gap(4.)
        .child(text(&label).font(font).color(color).truncate().grow(1.));
    if let Look::Imported(file) = &look {
        let file = file.clone();
        title = title.child(mini(
            card_key(dark, &format!("{id}/remove")),
            &icons::TRASH,
            "Remove imported theme",
            move |_, _| remove(&file),
        ));
    }
    let choice = k
        .interactive(
            col()
                .key(card_key(dark, id))
                .radius(k.radius.md)
                .role("radio")
                .label(&label)
                .checked(selected)
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 2., k.c.border_focus),
        )
        .on_press(move |s: &mut Ink, _: &mut Tx| {
            s.ext.settings.themes.error = None;
            choose(look.clone(), dark);
        })
        .child(picture(&preview, selected));
    col().w(CARD).shrink_by(0.).gap(4.).child(choice).child(title)
}

fn cards(s: &Ink, dark: bool) -> El {
    let k = &*kit();
    let book = &*prefs().colours;
    let mut list = row().w_full().gap(12.).flex_wrap().pt(2.).pb(4.);
    list = list.child(card("standard", Look::Standard, dark, book));
    if dark {
        list = list.child(card("blume", Look::Blume, dark, book));
        list = list.child(card("classic", Look::Classic, dark, book));
    }
    for (i, theme) in book.imports.iter().enumerate() {
        if theme.has(dark) {
            let look = Look::Imported(theme.clone());
            list = list.child(card(&format!("imported/{i}"), look, dark, book));
        }
    }
    if !dark {
        return list;
    }
    let busy = s.ext.settings.themes.loading.is_some();
    let label = t(if busy {
        "Loading…"
    } else {
        "Import T3 theme…"
    });
    let well = row()
        .size(CARD, PICTURE)
        .center()
        .radius(k.radius.md)
        .fill(ink().field)
        .child(icons::icon(&icons::PLUS, 20.).color(k.c.icon_muted));
    let add = k
        .interactive(
            col()
                .key("colours/import")
                .keyboard_focus_only()
                .focus_ring(2., 2., k.c.border_focus)
                .radius(k.radius.md)
                .role("button")
                .label(label),
        )
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if s.ext.settings.themes.loading.is_none() {
                import(s, tx);
            }
        })
        .child(well);
    let title = row()
        .min_h(22.)
        .items_center()
        .child(text(label).font(k.ty.ui).color(k.c.text_muted));
    list.child(col().w(CARD).shrink_by(0.).gap(4.).child(add).child(title))
}

/// The two rows of palettes, with what belongs to an imported one.
pub(super) fn rows(s: &Ink) -> Vec<El> {
    let k = &*kit();
    let book = &*prefs().colours;
    let mut out = vec![
        preferences::heading("Other colors"),
        preferences::heading("Dark"),
        cards(s, true),
    ];
    if matches!(book.looks.dark, Look::Imported(_)) {
        out.push(
            preferences::toggle(
                "Lift pure black to near-black",
                "",
                book.looks.near_black,
                |_, on| edit(|book| book.looks.near_black = on),
                None,
            )
            .key("colours/near-black"),
        );
    }
    out.push(preferences::heading("Light"));
    out.push(cards(s, false));
    if let Some(error) = &s.ext.settings.themes.error {
        out.push(
            text(error)
                .key("colours/error")
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap(),
        );
    }
    out
}
