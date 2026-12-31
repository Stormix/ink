//! Ink's mark, illustrations and headline type. The artwork is in `assets/brand`.

#[cfg(windows)]
pub mod tray;

use std::{collections::HashMap, sync::Mutex};

use rune::{
    Align, Color, Cx, El, Family, LineCap, Path, Pixels, Shape, ShapeGradient, TextStyle, Tx, col,
    el, icon, row, text,
};

use crate::{
    canvas, icons,
    settings::tf,
    state::Ink,
    tabs,
    theme::{self, ink, kit},
};

/// At this size and below, the mark has a larger tip and a wider gap.
const SMALL: f32 = 28.;

const CARD: [f32; 2] = [640., 305.];
/// A file that opens faster than this shows no splash.
const SPLASH_DELAY: f64 = 0.2;

// The mark

/// The cursor with its tip in `tip`.
pub fn mark(size: f32, tip: Color) -> El {
    agent_mark(size, [tip, ink().paper])
}

pub fn agent_mark(size: f32, [tip, body_color]: [Color; 2]) -> El {
    let (body, point) = if size <= SMALL {
        (&icons::MARK_BODY_SMALL, &icons::MARK_TIP_SMALL)
    } else {
        (&icons::MARK_BODY, &icons::MARK_TIP)
    };
    el().size(size, size)
        .shrink_by(0.)
        .child(icon(body, size).color(body_color).absolute(0., 0.))
        .child(icon(point, size).color(tip).absolute(0., 0.))
}

/// The mark in the document bar follows the last editor while they are here.
pub fn document_mark(s: &Ink, size: f32) -> El {
    if let Some(entry) = s.history.last().filter(|entry| !entry.undone)
        && let Some(agent) = canvas::others(s).find(|p| !p.human && p.session == entry.author)
    {
        return agent_mark(size, s.colors.pair(&agent.session)).help(&agent.name);
    }
    mark(size, ink().tip)
}

/// A participant's pointer, with an edge that shows on artwork of any colour.
pub fn pointer([start, end]: [Color; 2]) -> El {
    let arrow = Path::new().polygon([[1., 1.], [15., 7.], [8.5, 9.], [6., 15.]]);
    let gradient = ShapeGradient::linear([1., 0.], [15., 0.], [(0., start), (1., end)]);
    let edge = theme::opposite(start.mix(end, 0.5));
    el().size(16., 16.).shape(
        Shape::new()
            .stroke_path(&arrow, 2., LineCap::Butt, edge)
            .fill_path_gradient(&arrow, gradient),
    )
}

pub(crate) fn corners(w: f32, h: f32, arm: f32, color: Color) -> El {
    let mut shape = Shape::new();
    for (x, dx) in [(0., arm), (w, -arm)] {
        for (y, dy) in [(0., arm), (h, -arm)] {
            shape = shape
                .line([x, y], [x + dx, y], 1.5, LineCap::Butt, color)
                .line([x, y], [x, y + dy], 1.5, LineCap::Butt, color);
        }
    }
    el().size(w, h).shape(shape)
}

pub(crate) fn access_thumbnail(pair: [Color; 2], level: ink_agent::Level, selected: bool) -> El {
    let k = &*kit();
    let mut thumbnail = el()
        .size(104., 64.)
        .fill(ink().context.cell)
        .child(
            el().absolute(35., 9.)
                .size(34., 46.)
                .fill(ink().canvas)
                .border(1., k.c.border_strong),
        )
        .child(el().absolute(40., 15.).size(18., 4.).fill(k.c.text_faint))
        .child(
            el().absolute(40., 24.)
                .size(24., 22.)
                .fill(k.c.bg_button_neutral),
        );
    if level == ink_agent::Level::Edit {
        thumbnail = thumbnail
            .child(corners(40., 52., 8., pair[1]).absolute(32., 6.))
            .child(pointer(pair).absolute(54., 32.));
    } else {
        thumbnail = thumbnail.child(el().absolute(63., 14.).size(10., 10.).fill(pair[1]));
    }
    if selected {
        thumbnail = thumbnail.child(corners(102., 62., 8., k.c.text_base).absolute(1., 1.));
    }
    thumbnail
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
}

macro_rules! art {
    ($name:literal) => {
        include_str!(concat!("../assets/brand/art/", $name, ".svg"))
    };
}

impl Art {
    fn source(self) -> (&'static str, [f32; 2]) {
        const SPOT: [f32; 2] = [320., 200.];
        match self {
            Self::HomeEmpty => (art!("home-empty"), SPOT),
            Self::NoDrafts => (art!("no-drafts"), SPOT),
            Self::RecoveredWork => (art!("recovered-work"), SPOT),
            Self::NothingSelected => (art!("nothing-selected"), SPOT),
            Self::FileGone => (art!("file-gone"), SPOT),
            Self::FileChanged => (art!("file-changed"), SPOT),
            Self::Splash => (art!("splash-880x420"), [880., 420.]),
        }
    }
}

/// What each colour in the artwork, which is drawn for dark surfaces, becomes on light ones.
/// Participants' colours come from the theme.
const ON_LIGHT: &[(&str, &str)] = &[
    // Pages and their edges.
    ("#5a5b63", "#a3a5ae"),
    ("#24252a", "#ffffff"),
    ("#1f2024", "#f6f6f8"),
    ("#1a1b1f", "#eeeff2"),
    // Bands behind the mark, fading into the page.
    ("#3b3c41", "#c9cbd2"),
    ("#2a2b2f", "#dadce1"),
    ("#1e1f23", "#e7e8ec"),
    ("#16171a", "#f0f1f4"),
];

// These identify the six participant swatches in the original SVGs, even after a theme edit.
const ART_PARTICIPANTS: [&str; 6] = [
    "#b8d2ff", "#9cdcc6", "#f5c78e", "#e6b0dc", "#d3d98c", "#f2a59b",
];

fn on_surface(svg: &str, dark: bool) -> String {
    use std::fmt::Write;

    let paper = theme::brand_colors(dark)[0].hex();
    let tip = if ink().wet.is_some() {
        ink().tip.hex()
    } else {
        paper.clone()
    };
    let mut result = svg
        .replace("#998cfc", &tip[..7])
        .replace("#f4f4f7", &paper[..7]);
    if !dark {
        for &(from, to) in ON_LIGHT {
            result = result.replace(from, to);
        }
    }
    let mut gradients = String::new();
    let colors = theme::presence(dark);
    for (i, swatch) in ART_PARTICIPANTS.into_iter().enumerate() {
        if result.contains(swatch) {
            let [a, b] = colors[i];
            write!(gradients, r##"<linearGradient id="session-{i}"><stop stop-color="#{a:06x}"/><stop offset="1" stop-color="#{b:06x}"/></linearGradient>"##).unwrap();
            result = result.replace(swatch, &format!("url(#session-{i})"));
        }
    }
    if !gradients.is_empty() {
        let at = result.rfind("</svg>").expect("Ink illustration");
        result.insert_str(at, &format!("<defs>{gradients}</defs>"));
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
    type Drawn = (u32, (bool, bool), Pixels);
    static DRAWN: Mutex<Option<HashMap<Art, Drawn>>> = Mutex::new(None);

    let (svg, [w, h]) = art.source();
    let size = [width, width * h / w];
    let scale = *SCALE.lock().unwrap();
    let side = (size[0].max(size[1]) * scale).round() as u32;
    let dark = kit().dark;
    let look = (dark, ink().wet.is_some());
    let mut drawn = DRAWN.lock().unwrap();
    let drawn = drawn.get_or_insert_default();
    let kept = drawn
        .get(&art)
        .filter(|(at, was, _)| (*at, *was) == (side, look));
    let pixels = match kept {
        Some((.., pixels)) => pixels.clone(),
        None => {
            let (w, h, rgba) = rune::image::svg_rgba(on_surface(svg, dark).as_bytes(), side)
                .expect("Ink's own illustrations are valid");
            let pixels = Pixels::from_rgba(w, h, rgba);
            drawn.insert(art, (side, look, pixels.clone()));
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

/// The same still horizon as Welcome, cropped around the tip of the pen.
pub fn banner() -> El {
    el().w_full()
        .h(156.)
        .shrink_by(0.)
        .clip_soft(0.)
        .child(
            crate::onboarding::still(kit().dark)
                .absolute(0., -209.)
                .w_full()
                .h(690.),
        )
        .child(
            row()
                .absolute(0., -286.)
                .w_full()
                .center()
                .child(crate::onboarding::nib().size(132., 362.)),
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
