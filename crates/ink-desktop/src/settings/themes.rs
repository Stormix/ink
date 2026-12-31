//! The palettes the editor can wear, one for dark and one for light.

use std::{fs::File, io::Read, path::Path, sync::Arc};

use crate::widgets::Button;
use rune::{El, FileDialogOptions, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Kit};
use serde::{Deserialize, Serialize};

use super::{Theme, change, preferences, prefs, t, tf};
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
    #[serde(default)]
    wet: bool,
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
        if saved.wet {
            book.looks.dark = Look::Wet;
        } else if saved.blume {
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
            wet: self.looks.dark == Look::Wet,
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
        Look::Wet => t("Wet ink"),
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

const CARD: f32 = 244.;
const PICTURE: f32 = 112.;

fn card_key(dark: bool, id: &str) -> String {
    let mode = if dark { "dark" } else { "light" };
    format!("colours/{mode}/{id}")
}

fn corners(w: f32, h: f32, arm: f32, stroke: f32, color: rune::Color) -> El {
    let mut marks = el().size(w, h).a11y_hidden();
    for x in [0., w - arm] {
        for y in [0., h - arm] {
            marks = marks
                .child(
                    el().absolute(x, if y == 0. { 0. } else { h - stroke })
                        .size(arm, stroke)
                        .fill(color),
                )
                .child(
                    el().absolute(if x == 0. { 0. } else { w - stroke }, y)
                        .size(stroke, arm)
                        .fill(color),
                );
        }
    }
    marks
}

// The two posters keep their colors when the surrounding editor changes theme.
fn thumbnail(of: &Kit, width: f32) -> El {
    let scale = width / 352.;
    let tokens = of.extensions.get::<theme::Ink>().expect("Ink kit");
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        el().absolute(x * scale, y * scale)
            .size(w * scale, h * scale)
    };
    let poster = |x: f32, source: [f32; 4]| {
        let [left, top, w, h] = source;
        let sx = scale * 81. / w;
        let sy = scale * 121.5 / h;
        rect(x, 32., 81., 121.5).clip_soft(0.).child(
            crate::onboarding::editor(true, 1440. * sx, 900. * sy).absolute(-left * sx, -top * sy),
        )
    };
    let mut view = el()
        .size(width, width / 2.)
        .fill(tokens.canvas)
        .clip_soft(0.)
        .a11y_hidden()
        .child(rect(0., 0., 64., 176.).fill(of.c.bg_base))
        .child(rect(286., 0., 66., 176.).fill(of.c.bg_base))
        .child(rect(64., 0., 1., 176.).fill(of.c.border_muted))
        .child(rect(285., 0., 1., 176.).fill(of.c.border_muted))
        .child(rect(8., 20., 22., 8.).fill(of.c.layer_02))
        .child(rect(0., 60., 64., 8.).fill(of.c.layer_02))
        .child(rect(0., 152., 64., 24.).fill(tokens.context.ask))
        .child(rect(53., 166., 6., 6.).fill(of.c.text_base))
        .child(rect(140., 6., 72., 9.).fill(of.c.layer_01))
        .child(rect(70., 54., 9., 62.).fill(of.c.layer_01))
        .child(rect(292., 20., 18., 18.).fill(of.c.layer_01))
        .child(rect(312., 20., 34., 18.).fill(of.c.layer_01))
        .child(rect(292., 48., 54., 30.).fill(tokens.context.cell))
        .child(rect(292., 164., 42., 7.).fill(of.c.text_base))
        .child(poster(106., [329., 148., 192., 288.]))
        .child(poster(206., [575., 172., 312., 504.]))
        .child(
            corners(87. * scale, 127.5 * scale, 6., 1., tokens.selection)
                .absolute(203. * scale, 29. * scale),
        );
    for (x, y, w) in [
        (10., 40., 28.),
        (14., 50., 22.),
        (10., 70., 30.),
        (14., 80., 18.),
        (18., 90., 26.),
    ] {
        view = view.child(rect(x, y, w, 3.).fill(of.c.border_strong));
    }
    for (i, pair) in tokens.presence.iter().take(3).enumerate() {
        view = view.child(rect(8. + i as f32 * 7., 8., 4., 4.).fill(pair[0]));
    }
    if let Some(wet) = tokens.wet {
        view = view.child(
            rect(0., 152., 64., 14.)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [(0., wet.deep), (0.62, wet.blue), (1., wet.edge)],
                )
                .mask_fade_y(0., 1.),
        );
    }
    view
}

pub(super) fn appearances(width: f32, mut reset: Option<El>) -> El {
    let k = &*kit();
    let p = prefs();
    let book = &p.colours;
    let w = (width - 48.) / 3.;
    let h = w / 2.;
    let render = |dark| {
        thumbnail(
            &theme::preview(book.look(dark), dark, book.looks.near_black),
            w,
        )
    };
    let mut group = row().w_full().gap(24.).role("radiogroup").label(t("Theme"));
    for (mode, label) in [
        (Theme::Dark, "Dark"),
        (Theme::Light, "Light"),
        (Theme::System, "System"),
    ] {
        let chosen = p.theme == mode;
        let mut picture = render(mode != Theme::Light);
        if mode == Theme::System {
            picture = picture
                .child(
                    el().size(w / 2., h)
                        .clip_soft(0.)
                        .absolute(w / 2., 0.)
                        .child(render(false).absolute(-w / 2., 0.)),
                )
                .child(el().size(2., h).absolute(w / 2. - 1., 0.).fill(k.c.white));
        }
        let mut preview = el().size(w, h).hover_group().child(picture).child(
            el().size(w, h)
                .absolute(0., 0.)
                .border(1., k.c.border_muted)
                .group_border(k.c.border_strong),
        );
        if chosen {
            preview = preview
                .child(corners(w + 12., h + 12., 12., 1.5, ink().selection).absolute(-6., -6.));
        }
        let label = t(label);
        let button = k
            .interactive(preview)
            .key(format!("settings/appearance/{}", mode.name()))
            .role("radio")
            .label(label)
            .checked(chosen)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., 2., k.c.border_focus)
            .on_press(move |_: &mut Ink, _: &mut Tx| change(|p| p.theme = mode));
        let mut card = col().w(w).gap(8.).child(button);
        let mut caption = row()
            .h(20.)
            .items_center()
            .gap(8.)
            .child(text(label).font(k.ty.ui_medium));
        if chosen {
            card = card.key("choice/Theme");
            caption = caption.children(reset.take());
        }
        group = group.child(card.child(caption));
    }
    group
}

pub(super) fn show_colors(s: &mut Ink, tx: &mut Tx) {
    super::open(s, super::Panel::Settings(super::Section::Appearance), tx);
    s.ext.settings.colors_open = true;
}

pub(super) fn other_colors() -> El {
    Button::new(t("Other colors"))
        .variant(ButtonVariant::Ghost)
        .on_press(show_colors)
        .build(&kit())
        .key("settings/colors")
        .w(120.)
}

pub(super) fn import_button(s: &Ink) -> El {
    let busy = s.ext.settings.themes.loading.is_some();
    Button::new(t(if busy {
        "Loading…"
    } else {
        "Import T3 theme…"
    }))
    .variant(ButtonVariant::Neutral)
    .disabled(busy)
    .on_press(import)
    .build(&kit())
    .key("colours/import")
    .w(164.)
}

fn picture(of: &Kit, selected: bool, tinted: bool) -> El {
    let wet = of.ext::<theme::Ink>().wet.is_some();
    let editor = if wet {
        thumbnail(of, CARD).absolute(0., -5.)
    } else {
        crate::onboarding::editor(of.dark, CARD, CARD * 0.625).absolute(0., -20.)
    };
    let mut picture = el()
        .size(CARD, PICTURE)
        .shrink_by(0.)
        .clip_soft(0.)
        .a11y_hidden()
        .child(editor);
    if tinted && !wet {
        picture = picture.child(
            el().size(CARD, PICTURE)
                .absolute(0., 0.)
                .fill(of.c.bg_base.alpha(0.35)),
        );
    }
    let border = el().size(CARD, PICTURE).absolute(0., 0.);
    picture.child(if selected {
        border.border(2., ink().selection)
    } else {
        border
            .border(1., rune::Color::TRANSPARENT)
            .group_border(kit().c.border_strong)
    })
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
            &icons::CLOSE,
            "Remove imported theme",
            move |_, _| remove(&file),
        ));
    }
    let picture = picture(&preview, selected, look != Look::Standard);
    let choice = k
        .interactive(
            col()
                .key(card_key(dark, id))
                .hover_group()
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
        .child(picture);
    col()
        .w(CARD)
        .shrink_by(0.)
        .gap(8.)
        .child(choice)
        .child(title)
}

fn cards(dark: bool) -> El {
    let book = &*prefs().colours;
    let mut list = row().w_full().gap(22.).flex_wrap().pt(9.).pb(10.);
    list = list.child(card("standard", Look::Standard, dark, book));
    if dark {
        list = list.child(card("wet", Look::Wet, dark, book));
        list = list.child(card("blume", Look::Blume, dark, book));
        list = list.child(card("classic", Look::Classic, dark, book));
    }
    for (i, theme) in book.imports.iter().enumerate() {
        if theme.has(dark) {
            let look = Look::Imported(theme.clone());
            list = list.child(card(&format!("imported/{i}"), look, dark, book));
        }
    }
    list
}

/// The two rows of palettes, with what belongs to an imported one.
pub(super) fn rows(s: &Ink) -> Vec<El> {
    let k = &*kit();
    let book = &*prefs().colours;
    let mut out = vec![preferences::heading("Dark colors").pt(18.), cards(true)];
    if matches!(book.looks.dark, Look::Imported(_)) {
        out.push(
            preferences::toggle(
                "Lift pure black to near-black",
                "Applies to the imported dark theme.",
                book.looks.near_black,
                |_, on| edit(|book| book.looks.near_black = on),
                None,
            )
            .key("colours/near-black"),
        );
    }
    out.push(preferences::heading("Light colors").pt(42.));
    out.push(cards(false));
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
