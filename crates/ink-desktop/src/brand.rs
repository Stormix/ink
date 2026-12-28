//! Ink's mark, illustrations and headline type. The artwork is in `assets/brand`.

#[cfg(windows)]
pub mod tray;

use std::{collections::HashMap, sync::Mutex};

use rune::{Align, Color, Cx, El, Family, Pixels, TextStyle, Tx, col, el, icon, row, text};

use crate::{
    canvas, icons,
    settings::{t, tf},
    state::Ink,
    tabs,
    theme::{self, ink, kit},
};

/// At this size and below, the mark has a larger tip and a wider gap.
const SMALL: f32 = 28.;
const CURSOR: f32 = 24.;

const CARD: [f32; 2] = [640., 305.];
/// A file that opens faster than this shows no splash.
const SPLASH_DELAY: f64 = 0.2;

// The mark

/// The cursor with its tip in `tip`.
pub fn mark(size: f32, tip: Color) -> El {
    let (body, point) = if size <= SMALL {
        (&icons::MARK_BODY_SMALL, &icons::MARK_TIP_SMALL)
    } else {
        (&icons::MARK_BODY, &icons::MARK_TIP)
    };
    el().size(size, size)
        .shrink_by(0.)
        .child(icon(body, size).color(ink().paper).absolute(0., 0.))
        .child(icon(point, size).color(tip).absolute(0., 0.))
}

/// The mark in the document bar. Its tip follows the last editor while others are here.
pub fn document_mark(s: &Ink, size: f32) -> El {
    let agent = s.history.last().filter(|entry| {
        !entry.undone && canvas::others(s).any(|other| other.session == entry.author)
    });
    let tip = agent.map_or(ink().tip, |entry| s.colors.color(&entry.author));
    mark(size, tip)
}

/// A participant's pointer, with an edge that shows on artwork of any colour.
pub fn pointer(tip: Color) -> El {
    el().size(CURSOR, CURSOR)
        .child(
            icon(&icons::MARK_EDGE_SMALL, CURSOR)
                .color(ink().presence_edge)
                .absolute(0., 0.),
        )
        .child(mark(CURSOR, tip).absolute(0., 0.))
}

// Type

static FAMILJEN: &[u8] = include_bytes!("../assets/fonts/FamiljenGrotesk.ttf");

/// Call before showing a `headline`.
pub fn load_type(tx: &mut Tx) {
    tx.add_static_font(FAMILJEN);
}

pub fn headline(label: &str, size: f32) -> El {
    let style = TextStyle::new(size, 700.)
        .family(Family::Named("Familjen Grotesk"))
        .lh(size * 1.1)
        .tracking(size * -0.02);
    text(label).font(style).color(kit().c.text_base).wrap()
}

// Illustrations

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Art {
    HomeEmpty,
    NoDrafts,
    RecoveredWork,
    NothingSelected,
    FileGone,
    FileChanged,
    Splash,
    LookSystem,
    LookDark,
    LookLight,
}

macro_rules! art {
    ($name:literal) => {
        include_str!(concat!("../assets/brand/art/", $name, ".svg"))
    };
}

impl Art {
    fn source(self) -> (&'static str, [f32; 2]) {
        const SPOT: [f32; 2] = [320., 200.];
        const LOOK: [f32; 2] = [176., 112.];
        match self {
            Self::HomeEmpty => (art!("home-empty"), SPOT),
            Self::NoDrafts => (art!("no-drafts"), SPOT),
            Self::RecoveredWork => (art!("recovered-work"), SPOT),
            Self::NothingSelected => (art!("nothing-selected"), SPOT),
            Self::FileGone => (art!("file-gone"), SPOT),
            Self::FileChanged => (art!("file-changed"), SPOT),
            Self::Splash => (art!("splash-880x420"), [880., 420.]),
            Self::LookSystem => (art!("look-system"), LOOK),
            Self::LookDark => (art!("look-dark"), LOOK),
            Self::LookLight => (art!("look-light"), LOOK),
        }
    }
}

/// What each colour in the artwork, which is drawn for dark surfaces, becomes on light ones.
/// Participants' colours come from the theme.
const ON_LIGHT: &[(u32, u32)] = &[
    (0xf4f4f7, 0x07070a),
    (0x998cfc, 0x755ae4),
    // Pages and their edges.
    (0x5a5b63, 0xa3a5ae),
    (0x24252a, 0xffffff),
    (0x1f2024, 0xf6f6f8),
    (0x1a1b1f, 0xeeeff2),
    // Bands behind the mark, fading into the page.
    (0x3b3c41, 0xc9cbd2),
    (0x2a2b2f, 0xdadce1),
    (0x1e1f23, 0xe7e8ec),
    (0x16171a, 0xf0f1f4),
];

// These identify the six participant swatches in the original SVGs, even after a theme edit.
const ART_PARTICIPANTS: [u32; 6] = [0xb8d2ff, 0x9cdcc6, 0xf5c78e, 0xe6b0dc, 0xd3d98c, 0xf2a59b];

fn on_surface(svg: &str, dark: bool, editing: Option<usize>) -> String {
    use std::fmt::Write;

    let mut colors = theme::presence(dark);
    if let Some(slot) = editing {
        colors[0] = colors[slot];
    }
    let mut parts = svg.split('#');
    let mut result = String::with_capacity(svg.len());
    result.push_str(parts.next().unwrap());
    for part in parts {
        result.push('#');
        let replacement = part.get(..6).and_then(|hex| {
            let code = u32::from_str_radix(hex, 16).ok()?;
            if let Some(i) = ART_PARTICIPANTS.iter().position(|&from| from == code) {
                return Some(colors[i]);
            }
            if dark {
                return None;
            }
            ON_LIGHT
                .iter()
                .find_map(|&(from, to)| (from == code).then_some(to))
        });
        if let Some(color) = replacement {
            write!(result, "{color:06x}{}", &part[6..]).unwrap();
        } else {
            result.push_str(part);
        }
    }
    result
}

/// Device pixels per point, for pictures, which are built without a `Cx`.
static SCALE: Mutex<f32> = Mutex::new(1.);

/// Call before building anything with a `picture`.
pub fn frame(cx: &Cx<Ink>) {
    *SCALE.lock().unwrap() = cx.env().scale;
}

/// An illustration at the exact pixels it covers. The last drawing of each is kept.
pub fn picture(art: Art, width: f32) -> El {
    type Drawn = (u32, bool, Pixels);
    static DRAWN: Mutex<Option<HashMap<Art, Drawn>>> = Mutex::new(None);

    let (svg, [w, h]) = art.source();
    let size = [width, width * h / w];
    let scale = *SCALE.lock().unwrap();
    let side = (size[0].max(size[1]) * scale).round() as u32;
    let dark = kit().dark;
    let mut drawn = DRAWN.lock().unwrap();
    let drawn = drawn.get_or_insert_default();
    let kept = drawn
        .get(&art)
        .filter(|(at, was_dark, _)| (*at, *was_dark) == (side, dark));
    let pixels = match kept {
        Some((.., pixels)) => pixels.clone(),
        None => {
            let (w, h, rgba) = rune::image::svg_rgba(on_surface(svg, dark, None).as_bytes(), side)
                .expect("Ink's own illustrations are valid");
            let pixels = Pixels::from_rgba(w, h, rgba);
            drawn.insert(art, (side, dark, pixels.clone()));
            pixels
        }
    };
    el().size(size[0], size[1])
        .shrink_by(0.)
        .pixels(&pixels)
        .a11y_hidden()
}

/// An illustration over what it stands for, for a place with nothing in it.
pub fn empty(art: Art, width: f32, title: &str, detail: &str) -> El {
    let k = &*kit();
    col()
        .w_full()
        .items_center()
        .gap(4.)
        .child(picture(art, width))
        .child(
            text(title)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap()
                .align(Align::Center)
                .mt(8.),
        )
        .child(
            text(detail)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .align(Align::Center),
        )
}

// Splash and About

/// Such as `0.2.7 (453c347, 2026-12-28)`. Only a release knows its commit.
pub fn version() -> String {
    let number = env!("CARGO_PKG_VERSION");
    match (option_env!("INK_COMMIT"), option_env!("INK_COMMIT_DAY")) {
        (Some(commit), Some(day)) if !commit.is_empty() => format!("{number} ({commit}, {day})"),
        _ => number.into(),
    }
}

fn card(line: El) -> El {
    let k = &*kit();
    let version = tf("Version {0}", &[&version()]);
    el().size(CARD[0], CARD[1])
        .shrink_by(0.)
        .fill(ink().canvas)
        .clip_rounded(k.radius.md)
        .child(picture(Art::Splash, CARD[0]).absolute(0., 0.))
        .child(
            col()
                .pin(Some(32.), Some(28.), None, Some(28.))
                .w(230.)
                .child(headline("Ink", 48.))
                .child(text(version).font(k.ty.ui).color(k.c.text_muted))
                .child(el().grow(1.))
                .child(line),
        )
}

/// The mark and what Ink is, across the top of About. Call `load_type` first.
pub fn banner() -> El {
    const HEIGHT: f32 = 168.;
    let k = &*kit();
    const ART: f32 = 420.;
    let art = picture(Art::Splash, ART);
    let above = (HEIGHT - ART * CARD[1] / CARD[0]) / 2.;
    el().w_full()
        .h(HEIGHT)
        .shrink_by(0.)
        .fill(ink().canvas)
        .clip_rounded(k.radius.md)
        .child(art.pin(None, Some(above), Some(0.), None))
        .child(
            col()
                .pin(Some(24.), Some(20.), None, Some(20.))
                .w(280.)
                .child(headline("Ink", 44.))
                .child(el().grow(1.))
                .child(
                    text(t("One page, many hands"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    text(t("A native design editor for you and your local agents."))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        )
}

/// Whether the files Ink was started with are still being read.
#[derive(Default)]
pub enum Launch {
    #[default]
    Done,
    Opening,
    Waiting(f64),
    Splash,
}

#[derive(Default)]
pub struct State {
    pub launch: Launch,
    #[cfg(windows)]
    pub tray: tray::State,
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    #[cfg(windows)]
    tray::poll(s, now, tx);
    if !tabs::is_opening(s) {
        return matches!(std::mem::take(&mut s.ext.brand.launch), Launch::Splash);
    }
    let due = match s.ext.brand.launch {
        Launch::Done | Launch::Splash => return false,
        Launch::Opening => now + SPLASH_DELAY,
        Launch::Waiting(due) => due,
    };
    if now < due {
        s.ext.brand.launch = Launch::Waiting(due);
        tx.wake_at(due);
        return false;
    }
    load_type(tx);
    s.ext.brand.launch = Launch::Splash;
    true
}

/// Stands in for Home while the files Ink was started with take long to open.
pub fn splash(s: &Ink) -> Option<El> {
    if !matches!(s.ext.brand.launch, Launch::Splash) {
        return None;
    }
    let k = &*kit();
    let line = text(tf("Opening {0}", &[tabs::opening_name(s)?]))
        .font(k.ty.ui)
        .color(k.c.text_base)
        .truncate()
        .role("status");
    let card = card(line).radius(k.radius.md).border(1., k.c.border_base);
    Some(row().w_full().h_full().center().child(card))
}
