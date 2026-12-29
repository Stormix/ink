//! The icon in the Windows notification area. It sums up every open tab.

use std::collections::HashMap;

use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};

use crate::{
    settings::{self, Panel, t, tf},
    state::Ink,
    tabs, theme,
};

/// How long the icon shows an agent's edit.
const EDIT_SHOWN: f64 = 3.;
/// The small icon at 100% to 300% scale.
const SIZES: [u32; 6] = [16, 20, 24, 32, 40, 48];

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Ready,
    /// An agent is editing, with its place in the presence colours.
    Editing(usize),
    Attention,
    Disconnected,
}

#[derive(Clone, PartialEq)]
struct Face {
    mood: Mood,
    dark: bool,
    label: String,
}

struct Edit {
    color: usize,
    name: String,
    until: f64,
}

#[derive(Default)]
pub struct State {
    tray: Option<Tray>,
    dark: bool,
    shown: Option<Face>,
    /// The last revision seen of each tab.
    seen: HashMap<u64, u64>,
    edit: Option<Edit>,
}

/// Adds the icon from a thread of its own, so the window never waits for the taskbar.
pub fn start(app: AppHandle<Ink>) {
    std::thread::spawn(move || {
        let dark = rune::tray::taskbar_dark().unwrap_or(true);
        let events = app.clone();
        let spec = TraySpec::new("dev.ink.editor", "Ink", image(Mood::Disconnected, dark))
            .tooltip("Ink")
            .menu(menu("Ink"));
        match Tray::new(spec, move |event| on_event(&events, event)) {
            Ok(tray) => app.update_if(move |s, tx| {
                s.ext.brand.tray.tray = Some(tray);
                s.ext.brand.tray.dark = dark;
                tx.request_poll();
                false
            }),
            Err(error) => eprintln!("Ink has no tray icon: {error}"),
        }
    });
}

fn image(mood: Mood, dark: bool) -> TrayIcon {
    macro_rules! art {
        ($name:literal) => {
            include_str!(concat!("../../assets/brand/tray/", $name, ".svg"))
        };
    }
    let svg = match mood {
        Mood::Ready => art!("ready"),
        Mood::Editing(_) => art!("editing"),
        Mood::Attention => art!("attention"),
        Mood::Disconnected => art!("disconnected"),
    };
    let svg = match mood {
        Mood::Editing(slot) => {
            let [tip, body] = theme::presence(dark)[slot];
            svg.replace("#b8d2ff", &format!("#{tip:06x}"))
                .replace("#f4f4f7", &format!("#{body:06x}"))
        }
        Mood::Attention => {
            let [paper, dim] = theme::brand_colors(dark);
            svg.replace("#f2a59b", &dim.hex()[..7])
                .replace("#f4f4f7", &paper.hex()[..7])
        }
        Mood::Ready | Mood::Disconnected => super::on_surface(svg, dark),
    };
    let draw =
        |side| rune::image::svg_rgba(svg.as_bytes(), side).expect("Ink's own tray icons are valid");
    let (w, h, rgba) = draw(SIZES[0]);
    SIZES[1..]
        .iter()
        .fold(TrayIcon::rgba(w, h, rgba), |image, &side| {
            let (w, h, rgba) = draw(side);
            image.with_rgba(w, h, rgba)
        })
}

fn menu(status: &str) -> Vec<TrayItem> {
    vec![
        TrayItem::action("status", status).enabled(false),
        TrayItem::Separator,
        TrayItem::action("show", t("Show Ink")),
        TrayItem::action("new", t("New design")),
        TrayItem::action("connect", t("Connect an agent")),
        TrayItem::Separator,
        TrayItem::action("quit", t("Quit Ink")),
    ]
}

/// Runs on the tray's thread.
fn on_event(app: &AppHandle<Ink>, event: TrayEvent) {
    match event {
        TrayEvent::Activate { .. } => app.open(),
        TrayEvent::ThemeChanged(dark) => app.update_if(move |s, tx| {
            s.ext.brand.tray.dark = dark;
            tx.request_poll();
            false
        }),
        TrayEvent::Menu(id) => {
            // Quitting can ask about unsaved edits, so it shows the window too.
            app.open();
            app.update(move |s, tx| match id.as_str() {
                "quit" if tabs::can_close_immediately(s) => tx.close_window(),
                "quit" => tabs::quit(s),
                _ if s.confirm.is_some() => {}
                "new" => {
                    settings::close(s);
                    tabs::new(s, tx);
                }
                "connect" => settings::open(s, Panel::Connect, tx),
                _ => {}
            });
        }
        _ => {}
    }
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) {
    if s.ext.brand.tray.tray.is_none() || tabs::is_quitting(s) {
        return;
    }
    let mut seen = HashMap::new();
    let mut edit = None;
    let mut served = false;
    let mut trouble = s.confirm.is_some() || s.notice.as_ref().is_some_and(|n| n.error);
    for tab in tabs::briefs(s) {
        served |= tab.served;
        trouble |= tab.trouble;
        let revision = tab.owner.revision();
        seen.insert(tab.id, revision);
        let before = s.ext.brand.tray.seen.get(&tab.id);
        if before.is_none_or(|before| *before == revision) {
            continue;
        }
        let snapshot = tab.owner.snapshot();
        let author = snapshot.changes.last().map(|change| &change.author);
        let agent = snapshot
            .presence
            .iter()
            .find(|other| !other.human && Some(&other.session) == author);
        if let Some(agent) = agent
            && let Some(color) = tab.owner.session_slot(&agent.session)
        {
            edit = Some(Edit {
                color,
                name: agent.name.clone(),
                until: now + EDIT_SHOWN,
            });
        }
    }

    let state = &mut s.ext.brand.tray;
    state.seen = seen;
    state.edit = edit.or(state.edit.take()).filter(|edit| now < edit.until);
    if let Some(edit) = &state.edit {
        tx.wake_at(edit.until);
    }
    let (mood, label) = match &state.edit {
        _ if trouble => (Mood::Attention, t("Ink needs your attention").to_owned()),
        Some(edit) => (
            Mood::Editing(edit.color),
            tf("{0} is editing", &[&edit.name]),
        ),
        None if served => (Mood::Ready, t("Ready for connections").to_owned()),
        None if state.seen.is_empty() => (
            Mood::Disconnected,
            t("Open a design to accept connections").to_owned(),
        ),
        None => (Mood::Disconnected, t("Agents can’t connect").to_owned()),
    };
    let dark = state.dark;
    let face = Face { mood, dark, label };
    if state.shown.as_ref() == Some(&face) {
        return;
    }
    let Some(tray) = &state.tray else { return };
    let shown = state.shown.as_ref();
    let redrawn = shown.is_none_or(|old| (old.mood, old.dark) != (mood, dark));
    if redrawn && let Err(error) = tray.set_icon(image(mood, dark)) {
        eprintln!("Ink’s tray icon couldn’t change: {error}");
    }
    tray.set_tooltip(format!("Ink: {}", face.label));
    tray.set_menu(menu(&face.label));
    state.shown = Some(face);
}
