//! Preferences and the action list behind the command palette, the shortcuts and the shortcut
//! reference. See `docs/settings.md`.

mod about;
mod actions;
pub(crate) mod connect;
pub mod expr;
mod glyphs;
mod i18n;
pub mod navigate;
mod news;
mod palette;
mod preferences;
mod prefs;
mod providers;
mod shortcuts;
mod show;
mod themes;
pub mod toolbar;
mod voice;
mod window;
mod workspace;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use rune::{ColorScheme, Cx, El, TextEdit, Tx};

use crate::{state::Ink, theme};

pub use actions::{Action, Group, MAC, ready, shortcut_label, show_tab};
pub(crate) use connect::default_access;
pub use connect::{Text, connect_button, guide, picker, status};
pub use expr::number;
pub use glyphs::{COMPACT, DOWN, EXPAND, SEARCH, UP};
pub use i18n::{t, tf, tn};
use prefs::Motion;
pub use prefs::{INSPECTOR_WIDTH, Prefs, Shortcut, Theme, change, exist, flush, prefs, preview};
pub(crate) use shortcuts::preset_picker;
pub(crate) use shortcuts::{capture, shortcut_modifiers};

/// The inspector's width in its compact view.
const COMPACT_WIDTH: f32 = 232.;

/// A page of the settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Appearance,
    Canvas,
    Files,
    Agents,
    Voice,
    Shortcuts,
    Updates,
    News,
    About,
}

impl Section {
    /// As listed, with a line between the groups.
    pub const GROUPS: [&[Section]; 3] = [
        &[Self::Appearance, Self::Canvas, Self::Files],
        &[Self::Agents, Self::Voice, Self::Shortcuts],
        &[Self::Updates, Self::News, Self::About],
    ];
    pub fn all() -> impl Iterator<Item = Section> {
        Self::GROUPS.into_iter().flatten().copied()
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Canvas => "canvas",
            Self::Files => "files",
            Self::Agents => "agents",
            Self::Voice => "voice",
            Self::Shortcuts => "shortcuts",
            Self::Updates => "updates",
            Self::News => "news",
            Self::About => "about",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Canvas => "Canvas",
            Self::Files => "Files",
            Self::Agents => "Agents",
            Self::Voice => "Voice",
            Self::Shortcuts => "Shortcuts",
            Self::Updates => "Updates",
            Self::News => "What’s new",
            Self::About => "About",
        }
    }

    fn glyph(self) -> &'static rune::Icon {
        use crate::icons;
        match self {
            Self::Appearance => &icons::APPEARANCE,
            Self::Canvas => &icons::FRAME,
            Self::Files => &icons::OPEN,
            Self::Agents => &icons::AGENT,
            Self::Voice => &icons::MICROPHONE,
            Self::Shortcuts => &icons::KEYBOARD,
            Self::Updates => &icons::UPDATES,
            Self::News => &icons::NEWS,
            Self::About => &icons::INFO,
        }
    }

    /// The command that opens this section.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::Appearance => "settings-appearance",
            Self::Canvas => "settings-canvas",
            Self::Files => "settings-files",
            Self::Agents => "providers",
            Self::Voice => "voice-settings",
            Self::Shortcuts => "shortcuts",
            Self::Updates => "settings-updates",
            Self::News => "news",
            Self::About => "about",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Ready,
    Compare,
    CompareBuild,
    CompareScreenshot,
    Variations,
    Connect,
    Palette,
    Settings(Section),
    Update,
}

/// What is open. The preferences themselves are shared by the whole process: see `prefs`.
#[derive(Default)]
pub struct State {
    open: Option<Panel>,
    connection: connect::Setup,
    providers: providers::Editor,
    voice: voice::Editor,
    pub t3: crate::chat::t3::State,
    /// What is typed in the palette or the shortcut reference.
    query: TextEdit,
    /// The highlighted palette row.
    cursor: usize,
    preview: palette::Preview,
    name_style: rune_kit::SelectState,
    custom_names: TextEdit,
    pub renaming_agent: Option<String>,
    pub access_menu: Option<String>,
    pub(crate) access_refresh: crate::chrome::GrantClock,
    pub agent_name: TextEdit,
    small: TextEdit,
    large: TextEdit,
    glide: navigate::Glide,
    pub regions: navigate::Regions,
    scheme: Option<ColorScheme>,
    themes: themes::State,
    /// What is typed to find a setting.
    search: TextEdit,
    /// The section that Settings opens on.
    section: Section,
    colors_open: bool,
    finding: bool,
    sidebar_collapsed: bool,
    motion: rune_kit::SelectState,
    pub(crate) preset: rune_kit::SelectState,
    shortcut_dialog: Option<shortcuts::Editor>,
    bindings: Option<actions::Bindings>,
    wheel: rune_kit::SelectState,
    direction: rune_kit::SelectState,
    activity: window::Activity,
    show: show::Show,
    wash: workspace::Wash,
    writes_finished: usize,
    /// Whether this window has said that Ink was updated.
    greeted: bool,
    /// Settings comes back when its child window closes.
    back: bool,
    back_to_agents: bool,
    pub find: crate::layers::Find,
    pub listed: crate::layers::Listed,
    /// The chat card is open for now, in a window too short to keep it so.
    pub card_open: bool,
    /// Moves the message box once the input method is done with the word in it.
    after_word: Option<fn(&mut Ink, &mut Tx)>,
}

/// Reads saved preferences. Call once, before the window opens.
pub fn load() {
    prefs::load();
    theme::apply(&prefs().colours.looks);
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
    theme::set_dark(dark);
    match prefs.motion {
        Motion::System => {}
        Motion::Reduced => cx.reduced_motion(true),
        Motion::Full => cx.reduced_motion(false),
    }
    REDUCED.store(cx.is_reduced_motion(), Relaxed);
    let room = s.place().right_most.max(INSPECTOR_WIDTH[0]);
    INSPECTOR_ROOM.store(room.to_bits(), Relaxed);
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
    if !s.chat.is_composing()
        && let Some(run) = s.ext.settings.after_word.take()
    {
        run(s, tx);
    }
    let greeted = greet(s);
    let followed = crate::layers::follow(s, now, tx);
    let due = s.ext.settings.access_refresh.poll(&s.access);
    let writes = prefs::writes_finished();
    let saved = std::mem::replace(&mut s.ext.settings.writes_finished, writes) != writes
        && matches!(s.ext.settings.open, Some(Panel::Settings(_)));
    crate::wet::voice(crate::voice::level(s));
    let feedback = crate::canvas::feedback::poll(s, now, tx);
    let animated = (feedback && !crate::chrome::refresh_canvas(s))
        | crate::wet::poll(now, tx)
        | workspace::poll(s, now, tx)
        | crate::path::poll(s, now, tx)
        | toolbar::poll(s, now, tx)
        | show::poll(s, now, tx);
    navigate::step(s, now, tx) || followed || greeted || due || saved || animated
}

/// Says once in this window that the last run crashed, or else that Ink was updated.
fn greet(s: &mut Ink) -> bool {
    if std::mem::replace(&mut s.ext.settings.greeted, true) {
        return false;
    }
    if !crate::crash::greet(s) {
        about::greet(s);
    }
    s.notice.is_some()
}

/// Draws whichever settings window is open.
pub fn overlays(s: &Ink, layer: &mut Vec<El>) {
    match s.ext.settings.open {
        Some(Panel::Variations) => crate::requests::variations::build(s, layer),
        Some(Panel::Compare) => crate::compare::build(s, layer),
        Some(Panel::Ready) => crate::compare::handoff::build(s, layer),
        Some(Panel::CompareBuild) => crate::compare::proof::build(s, layer),
        Some(Panel::CompareScreenshot) => crate::compare::screenshot::build(s, layer),
        Some(Panel::Connect) => connect::build(s, layer),
        Some(Panel::Palette) => palette::build(s, layer),
        Some(Panel::Settings(section)) => window::build(s, section, layer),
        Some(Panel::Update) => crate::updates::build(s, layer),
        None => {}
    }
}

pub fn showing(s: &Ink) -> Option<Panel> {
    s.ext.settings.open
}

pub(crate) fn with_tabs(s: &Ink) -> bool {
    matches!(showing(s), Some(Panel::Settings(_)))
        && theme::ink().wet.is_some()
        && !window::narrow(s)
}

pub(crate) fn with_composer(s: &Ink) -> bool {
    with_tabs(s)
        && !s.ext.settings.sidebar_collapsed
        && s.view.size[1] >= 600.
        && crate::chat::composer_shown(s)
}

pub fn workspace_wash(s: &Ink) -> Option<El> {
    workspace::view(s)
}

pub fn is_open(s: &Ink) -> bool {
    s.ext.settings.open.is_some()
}

pub(crate) fn design_switched(s: &mut Ink) {
    s.ext.settings.activity = window::Activity::Ready;
}

pub fn press(s: &mut Ink, e: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if crate::extensions::permissions_open(s) {
        return false;
    }
    actions::press(s, e, tx)
}

/// Opens Settings where it was last.
pub fn open_settings(s: &mut Ink, tx: &mut Tx) {
    open(s, Panel::Settings(s.ext.settings.section), tx);
}

pub fn open(s: &mut Ink, panel: Panel, tx: &mut Tx) {
    s.ext.settings.access_menu = None;
    let before = s.ext.settings.open;
    if matches!(before, Some(Panel::Settings(_))) {
        window::activity::cancel(s);
        preferences::commit_fields(s);
    }
    s.ext.settings.back_to_agents =
        panel == Panel::Connect && before.is_none() && s.open == Some(crate::state::Open::Activity);
    s.finish_drafts();
    s.open = None;
    let state = &mut s.ext.settings;
    state.back = matches!(panel, Panel::Update | Panel::Connect)
        && matches!(before, Some(Panel::Settings(_)));
    state.open = Some(panel);
    state.shortcut_dialog = None;
    state.query = TextEdit::new("");
    state.cursor = 0;
    match panel {
        Panel::Variations => {}
        Panel::Compare => crate::compare::opened(s),
        Panel::Ready => crate::compare::handoff::opened(s),
        Panel::CompareBuild => crate::compare::proof::opened(s, tx),
        Panel::CompareScreenshot => crate::compare::screenshot::opened(s, tx),
        Panel::Connect => {
            crate::brand::load_type(tx);
            state.connection.refresh();
            state.connection.look(&s.pipe);
        }
        Panel::Palette => {
            state.preview.opened();
            tx.focus(palette::INPUT, false);
        }
        Panel::Update => {}
        Panel::Settings(section) => {
            state.section = section;
            state.search = TextEdit::new("");
            state.finding = false;
            state.colors_open = false;
            state.motion = Default::default();
            state.preset.close();
            state.wheel = Default::default();
            state.direction = Default::default();
            if !matches!(before, Some(Panel::Settings(_))) {
                state.sidebar_collapsed = false;
                state.name_style = Default::default();
                state.custom_names = TextEdit::new(&prefs().custom_names);
                state.themes = Default::default();
                preferences::fill_nudges(s);
            }
            if before == Some(panel) {
                return;
            }
            match section {
                Section::Canvas | Section::Files if theme::ink().wet.is_some() => {
                    show::opened(s, tx)
                }
                Section::Agents => {
                    s.ext.settings.providers = providers::Editor::default();
                    crate::chat::t3::refresh(s);
                }
                Section::Voice => {
                    if theme::ink().wet.is_some() {
                        show::opened(s, tx);
                    }
                    voice::opened(s);
                }
                Section::Shortcuts => tx.focus(shortcuts::initial_focus(), false),
                Section::About => crate::brand::load_type(tx),
                _ => {}
            }
        }
    }
}

/// Closes whatever is open without going back to Settings, for when Ink is about to quit.
pub fn dismiss(s: &mut Ink) {
    s.ext.settings.back = false;
    s.ext.settings.back_to_agents = false;
    close(s);
}

fn back(s: &mut Ink) {
    if !connect::back(s) {
        close(s);
    }
}

pub fn close(s: &mut Ink) {
    s.ext.settings.access_menu = None;
    s.ext.settings.preset.close();
    s.ext.settings.shortcut_dialog = None;
    match s.ext.settings.open.take() {
        Some(Panel::Connect) if crate::requests::variations::resume(s) => {
            s.ext.settings.open = Some(Panel::Variations)
        }
        Some(Panel::Variations) => crate::requests::variations::closed(s),
        Some(Panel::Connect) if std::mem::take(&mut s.ext.settings.back_to_agents) => {
            crate::chrome::open_agents(s);
        }
        Some(Panel::Settings(_)) => {
            window::activity::cancel(s);
            preferences::commit_fields(s);
        }
        Some(Panel::Update | Panel::Connect) => {
            let state = &mut s.ext.settings;
            if std::mem::take(&mut state.back) {
                state.open = Some(Panel::Settings(state.section));
            }
        }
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

/// The room the window has for the inspector, as `f32` bits.
static INSPECTOR_ROOM: AtomicU32 = AtomicU32::new(f32::MAX.to_bits());

/// How wide the inspector is, which a small window can limit.
pub fn inspector_width() -> f32 {
    let room = f32::from_bits(INSPECTOR_ROOM.load(Relaxed));
    saved_inspector_width().min(room)
}

pub fn saved_inspector_width() -> f32 {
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

/// Whether `run` has to wait, because a message box that moves would end a word halfway.
pub fn waits_for_word(s: &mut Ink, run: fn(&mut Ink, &mut Tx)) -> bool {
    let waits = s.chat.is_composing();
    if waits {
        s.ext.settings.after_word = Some(run);
    }
    waits
}

pub fn toggle_layers(s: &mut Ink) {
    if waits_for_word(s, |s, _| toggle_layers(s)) {
        return;
    }
    let before = s.insets();
    s.layers_open = !s.layers_visible();
    if s.layers_open && !s.layers_visible() {
        crate::browser::panel::put_away(s);
        crate::extensions::close_drawer(s);
    }
    s.refit_if_needed(before);
    remember_panels(s);
}

pub fn toggle_inspector(s: &mut Ink) {
    let before = s.insets();
    let covered = crate::browser::panel::is_open(s);
    let visible = !covered && (s.inspector_open || crate::extensions::drawer_open(s));
    crate::browser::panel::put_away(s);
    crate::chrome::show_design(s);
    s.inspector_open = !visible;
    s.refit_if_needed(before);
    remember_panels(s);
}

pub fn toggle_panels(s: &mut Ink) {
    if waits_for_word(s, |s, _| toggle_panels(s)) {
        return;
    }
    let before = s.insets();
    let drawer = crate::extensions::drawer_open(s);
    crate::chrome::show_design(s);
    let open = !(s.layers_open || s.inspector_open || drawer);
    (s.layers_open, s.inspector_open) = (open, open);
    s.refit_if_needed(before);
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
