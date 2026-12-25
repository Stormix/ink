//! Preferences, languages, and the action list behind the command palette, the shortcuts and the
//! shortcut reference. See `docs/settings.md`.

mod actions;
mod connect;
pub mod expr;
mod fr;
mod glyphs;
mod i18n;
pub mod navigate;
mod palette;
mod preferences;
mod prefs;
mod shortcuts;
mod themes;
pub mod toolbar;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rune::{ColorScheme, Cx, El, TextEdit, Tx};

use crate::{state::Ink, theme};

pub use actions::{Action, Group, MAC, press, ready, shortcut_label, show_tab};
pub use connect::{Text, connect_button, guide, picker, status};
pub use expr::number;
pub use glyphs::{COMPACT, DOWN, EXPAND, SEARCH, UP};
pub use i18n::{t, tf, tn};
use prefs::Motion;
pub use prefs::{
    INSPECTOR_WIDTH, LAYERS_WIDTH, Prefs, Theme, change, exist, flush, prefs, preview,
};

/// The inspector's width in its compact view.
const COMPACT_WIDTH: f32 = 232.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    About,
    Compare,
    Variations,
    Connect,
    Palette,
    Preferences,
    Themes,
    Shortcuts,
    Update,
}

/// What is open. The preferences themselves are shared by the whole process: see `prefs`.
#[derive(Default)]
pub struct State {
    open: Option<Panel>,
    connection: connect::Setup,
    /// What is typed in the palette or the shortcut reference.
    query: TextEdit,
    /// The highlighted palette row.
    cursor: usize,
    small: TextEdit,
    large: TextEdit,
    /// Languages found in the languages folder, as tag and name.
    languages: Vec<(String, String)>,
    glide: navigate::Glide,
    pub regions: navigate::Regions,
    scheme: Option<ColorScheme>,
    colours: Option<themes::Editor>,
    pub find: crate::layers::Find,
    pub listed: crate::layers::Listed,
}

/// Reads saved preferences. Call once, before the window opens.
pub fn load() {
    prefs::load();
    theme::apply(&prefs().colours.looks);
    let choice = prefs().language.clone();
    if i18n::is_added(&choice) {
        match i18n::load(&choice) {
            Ok(language) => return i18n::use_added(language),
            Err(error) => eprintln!("The language {choice} couldn’t be loaded: {error}"),
        }
    }
    i18n::use_language(&choice);
}

/// Puts the saved panel layout into a new window.
pub fn apply(s: &mut Ink) {
    let prefs = prefs();
    s.layers_open = prefs.layers_open;
    s.inspector_open = prefs.inspector_open;
}

static REDUCED: AtomicBool = AtomicBool::new(false);

/// Whether motion should be kept to a minimum, by preference or by the system's setting.
pub fn reduced_motion() -> bool {
    REDUCED.load(Relaxed)
}

/// Applies the theme and motion preferences. Call first in the view.
pub fn frame(s: &Ink, cx: &mut Cx<Ink>) {
    let prefs = prefs();
    let dark = match prefs.theme {
        Theme::System => cx.system_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    };
    theme::set_dark(
        s.ext
            .settings
            .colours
            .as_ref()
            .map_or(dark, |edit| edit.dark),
    );
    match prefs.motion {
        Motion::System => {}
        Motion::Reduced => cx.reduced_motion(true),
        Motion::Full => cx.reduced_motion(false),
    }
    REDUCED.store(cx.is_reduced_motion(), Relaxed);
}

/// Runs before every frame. True when something visible changed.
pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let scheme = match prefs().theme {
        Theme::System => ColorScheme::System,
        Theme::Light => ColorScheme::Light,
        Theme::Dark => ColorScheme::Dark,
    };
    if s.ext.settings.scheme != Some(scheme) {
        s.ext.settings.scheme = Some(scheme);
        tx.set_color_scheme(scheme);
    }
    let followed = crate::layers::follow(s, now, tx);
    navigate::step(s, now, tx) || followed
}

/// Draws whichever settings window is open.
pub fn overlays(s: &Ink, layer: &mut Vec<El>) {
    match s.ext.settings.open {
        Some(Panel::About) => crate::brand::about(layer),
        Some(Panel::Variations) => crate::requests::variations::build(s, layer),
        Some(Panel::Compare) => crate::compare::build(s, layer),
        Some(Panel::Connect) => connect::build(s, layer),
        Some(Panel::Palette) => palette::build(s, layer),
        Some(Panel::Preferences) => preferences::build(s, layer),
        Some(Panel::Themes) => themes::build(s, layer),
        Some(Panel::Shortcuts) => shortcuts::build(s, layer),
        Some(Panel::Update) => crate::updates::build(s, layer),
        None => {}
    }
}

pub fn showing(s: &Ink) -> Option<Panel> {
    s.ext.settings.open
}

pub fn is_open(s: &Ink) -> bool {
    s.ext.settings.open.is_some()
}

pub fn open(s: &mut Ink, panel: Panel, tx: &mut Tx) {
    if s.ext.settings.open == Some(Panel::Themes) {
        themes::finish(s, false);
    }
    let from_prefs = s.ext.settings.open == Some(Panel::Preferences);
    if from_prefs {
        preferences::commit_nudges(s);
    }
    s.finish_drafts();
    s.open = None;
    let state = &mut s.ext.settings;
    state.open = Some(panel);
    state.query = TextEdit::new("");
    state.cursor = 0;
    match panel {
        Panel::About => crate::brand::load_type(tx),
        Panel::Variations => {}
        Panel::Compare => crate::compare::opened(s),
        Panel::Connect => {
            crate::brand::load_type(tx);
            state.connection.refresh();
        }
        Panel::Palette => tx.focus(palette::INPUT, false),
        Panel::Shortcuts => tx.focus(shortcuts::INPUT, false),
        Panel::Preferences => preferences::opened(s),
        Panel::Update => {}
        Panel::Themes => state.colours = Some(themes::Editor::new(from_prefs)),
    }
}

pub fn close(s: &mut Ink) {
    match s.ext.settings.open.take() {
        Some(Panel::Connect) if crate::requests::variations::resume(s) => {
            s.ext.settings.open = Some(Panel::Variations)
        }
        Some(Panel::Variations) => crate::requests::variations::closed(s),
        Some(Panel::Preferences) => preferences::commit_nudges(s),
        Some(Panel::Themes) => themes::finish(s, false),
        _ => {}
    }
}

pub fn nudge_step(large: bool) -> f32 {
    let prefs = prefs();
    if large {
        prefs.nudge_large
    } else {
        prefs.nudge_small
    }
}

pub fn layers_width() -> f32 {
    prefs().layers_width
}

pub fn inspector_width() -> f32 {
    let prefs = prefs();
    if prefs.compact {
        COMPACT_WIDTH
    } else {
        prefs.inspector_width
    }
}

fn remember_panels(s: &Ink) {
    let (layers, inspector) = (s.layers_open, s.inspector_open);
    change(|p| (p.layers_open, p.inspector_open) = (layers, inspector));
}

pub fn toggle_layers(s: &mut Ink) {
    s.layers_open = !s.layers_open;
    remember_panels(s);
}

pub fn toggle_inspector(s: &mut Ink) {
    let visible = s.inspector_open || crate::extensions::history_open(s);
    crate::chrome::show_design(s);
    s.inspector_open = !visible;
    remember_panels(s);
}

pub fn toggle_panels(s: &mut Ink) {
    let history = crate::extensions::history_open(s);
    crate::chrome::show_design(s);
    let open = !(s.layers_open || s.inspector_open || history);
    (s.layers_open, s.inspector_open) = (open, open);
    remember_panels(s);
}

/// Shows the inspector in its other size, opening it if it was closed.
pub fn toggle_compact(s: &mut Ink) {
    crate::chrome::show_design(s);
    let compact = s.inspector_open && !prefs().compact;
    change(|p| p.compact = compact);
    s.inspector_open = true;
    remember_panels(s);
}

/// The dark palette in use.
pub fn dark_look() -> theme::Look {
    prefs().colours.looks.dark.clone()
}

pub fn use_dark_look(look: theme::Look) {
    change(|p| std::sync::Arc::make_mut(&mut p.colours).looks.dark = look);
    theme::apply(&prefs().colours.looks);
}

/// Looks for the adapter beside the editor, for `guide`.
pub fn prepare_guide(s: &mut Ink) {
    s.ext.settings.connection.refresh();
}

/// Changes the interface language. An added one is read first, and kept only if it loads.
pub fn choose_language(s: &mut Ink, choice: &str) {
    let choice = choice.to_owned();
    if !i18n::is_added(&choice) {
        i18n::use_language(&choice);
        change(|p| p.language = choice);
        return;
    }
    let tag = choice.clone();
    s.link.run(
        move || i18n::load(&tag),
        move |s, result, _| match result {
            Ok(language) => {
                i18n::use_added(language);
                change(|p| p.language = choice);
            }
            Err(error) => s.fail(t("That language couldn’t be loaded"), error),
        },
    );
}
