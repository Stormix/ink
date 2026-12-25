//! The first-run setup: a welcome, a look, an agent, and a place to start.
//!
//! It shows once, to someone who has never used Ink here, and again from the command palette.
//! Every choice is an ordinary preference and applies at once, so leaving at any step is fine.

mod art;

use ink_agent::Level;
use ink_owner::{Library, Owner};
use rune::{
    Color, Cx, El, Icon, Key, KeyEvent, LineCap, ScrollSpec, Shape, Spring, TextStyle, Tx, col, el,
    icon, row, text,
};
use rune_kit::{Checkbox, CheckboxColors};

use crate::{
    brand::{self, Art},
    canvas, chrome,
    files::{self, Loaded},
    icons, interchange, overlay,
    settings::{self, Theme, change, prefs, t, tf},
    state::Ink,
    tabs,
    theme::{self, Look, ink, kit},
    widgets,
};

const PANEL: f32 = 440.;
const WIDTH: f32 = 600.;
/// Around the column of choices, when the window has the room.
const SIDES: f32 = 80.;
/// The least room for the panel and the choices beside it.
const WIDE: f32 = PANEL + WIDTH + 2. * 40.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Welcome,
    Look,
    Connect,
    Start,
}

#[derive(Default)]
pub struct State {
    step: Option<Step>,
    /// The headline font still has to be loaded.
    fresh: bool,
    /// The tab with the sample, which stands in for a design while agents connect.
    sample: Option<u64>,
}

/// Whether nobody has used Ink on this account yet. Call before anything is saved.
pub fn is_first_run() -> bool {
    std::env::var_os("INK_DATA_DIR").is_none()
        && !settings::exist()
        && Library::default_root().is_ok_and(|root| !root.join("library.json").exists())
}

pub fn is_open(s: &Ink) -> bool {
    s.ext.onboarding.step.is_some()
}

pub fn begin(s: &mut Ink) {
    s.open = None;
    crate::extensions::close_drawer(s);
    s.ext.onboarding.fresh = true;
    s.ext.onboarding.step = Some(Step::Welcome);
    change(|p| p.welcomed = true);
}

/// Opens the sample design in a tab of its own. It is kept nowhere until the user saves it.
pub fn add_sample(s: &mut Ink) -> u64 {
    let owner = Owner::new(ink_owner::demo()).expect("the sample design is valid");
    show_player(s, owner)
}

pub fn show_player(s: &mut Ink, owner: Owner) -> u64 {
    let id = tabs::add(
        s,
        Loaded {
            owner,
            notes: vec![],
        },
    );
    s.collapsed
        .extend(["cover", "progress", "controls"].map(String::from));
    s.select(vec!["cover".into()]);
    id
}

/// Shows the sample, from this setup or an earlier one if it is still open.
fn show_sample(s: &mut Ink) {
    match s.ext.onboarding.sample.filter(|id| tabs::is_open(s, *id)) {
        Some(id) => {
            tabs::activate(s, id);
        }
        None => s.ext.onboarding.sample = Some(add_sample(s)),
    }
}

/// Leaves the setup for whatever is behind it.
pub fn close(s: &mut Ink) {
    s.ext.onboarding.step = None;
}

/// Leaves the setup for Home. The sample goes too, unless someone worked on it.
fn finish(s: &mut Ink) {
    close(s);
    tabs::go_home(s);
    let Some(id) = s.ext.onboarding.sample else {
        return;
    };
    if tabs::with(s, id, |s| s.owner.revision()) == Some(0) {
        s.ext.onboarding.sample = None;
        tabs::close(s, id);
    }
}

fn go(s: &mut Ink, step: Step) {
    if step == Step::Connect {
        settings::prepare_guide(s);
        show_sample(s);
    }
    s.ext.onboarding.step = Some(step);
}

fn next(s: &mut Ink) {
    match s.ext.onboarding.step {
        Some(Step::Welcome) => go(s, Step::Look),
        Some(Step::Look) => go(s, Step::Connect),
        Some(Step::Connect) => go(s, Step::Start),
        Some(Step::Start) | None => {}
    }
}

/// Presses that nothing in the setup took. None reach the design behind it. Tab moves the focus.
pub fn key(s: &mut Ink, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key == Key::Enter && s.confirm.is_none() && !settings::is_open(s) {
        next(s);
    }
    e.key != Key::Tab
}

pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    if std::mem::take(&mut s.ext.onboarding.fresh) {
        brand::load_type(tx);
        return true;
    }
    false
}

/// The agent to welcome, as its name and colour.
fn agent(s: &Ink) -> Option<(&str, Color)> {
    let sample = s.ext.onboarding.sample.is_some_and(|id| id == s.tab_id);
    let agent = canvas::others(s).find(|person| sample && !person.human)?;
    Some((&agent.name, s.colors.color(&agent.session)))
}

// Pieces

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh((size * 1.45).round())
}

#[derive(Clone, Copy, PartialEq)]
enum Weight {
    Main,
    Plain,
    Quiet,
}

fn button(
    key: &'static str,
    label: &str,
    look: Weight,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let k = &*kit();
    let ink = ink();
    let (fill, edge, color) = match look {
        Weight::Main => (ink.paper, ink.paper, ink.canvas),
        Weight::Plain => (k.c.layer_02, k.c.border_strong, k.c.text_base),
        Weight::Quiet => (Color::TRANSPARENT, Color::TRANSPARENT, k.c.text_muted),
    };
    let quiet = look == Weight::Quiet;
    let base = row()
        .key(key)
        .h(40.)
        .px(if quiet { 12. } else { 20. })
        .center()
        .shrink_by(0.)
        .radius(8.)
        .fill(fill)
        .border(1., edge)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., k.c.border_focus);
    let base = match look {
        Weight::Main => k.interactive_with(base, color.alpha(0.08), color.alpha(0.16)),
        Weight::Plain | Weight::Quiet => k.interactive(base),
    };
    let weight = if quiet { 500. } else { 600. };
    base.on_press(press).child(
        text(label)
            .font(TextStyle::new(15., weight).lh(20.))
            .color(color),
    )
}

fn title(s: &str) -> El {
    text(s).font(style(15., 600.)).color(kit().c.text_base)
}

fn detail(size: f32, words: impl Into<String>) -> El {
    text(words.into())
        .font(style(size, 400.))
        .color(kit().c.text_muted)
        .wrap()
}

/// A card that is one of a set to choose from.
fn choice(
    key: String,
    label: &str,
    on: bool,
    width: f32,
    press: impl Fn(&mut Ink) + 'static,
) -> El {
    let k = &*kit();
    let (fill, edge) = if on {
        (k.c.layer_02, k.c.border_focus)
    } else {
        (Color::TRANSPARENT, k.c.border_strong)
    };
    k.interactive(
        col()
            .key(key)
            .w(width)
            .radius(12.)
            .fill(fill)
            .border(1., edge)
            .role("radio")
            .label(label)
            .checked(on)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., 2., k.c.border_focus),
    )
    .on_press(move |s: &mut Ink, _: &mut Tx| press(s))
}

fn dot(on: bool) -> El {
    let k = &*kit();
    let ring = row().size(18., 18.).radius(9.).center().shrink_by(0.);
    if on {
        ring.fill(k.c.bg_accent).child(widgets::dot(k.c.white, 8.))
    } else {
        ring.fill(ink().field).border(1., k.c.text_faint)
    }
}

/// A choice with only a name, and swatches of its colours.
fn named(
    key: String,
    label: &str,
    on: bool,
    width: f32,
    swatches: &[u32],
    press: impl Fn(&mut Ink) + 'static,
) -> El {
    let k = &*kit();
    let swatch = |hex: &u32| {
        el().size(16., 16.)
            .radius(4.)
            .fill(Color::srgb(*hex))
            .border(1., k.c.text_base.alpha(0.19))
    };
    choice(key, label, on, width, press).child(
        row()
            .h(54.)
            .px(16.)
            .gap(12.)
            .items_center()
            .child(dot(on))
            .child(
                text(label)
                    .font(style(15., 500.))
                    .color(k.c.text_base)
                    .truncate()
                    .grow(1.),
            )
            .child(row().gap(4.).children(swatches.iter().map(swatch))),
    )
}

fn set(label: &str, cards: Vec<El>) -> El {
    col().gap(12.).child(title(label)).child(
        row()
            .gap(12.)
            .role("radiogroup")
            .label(label)
            .children(cards),
    )
}

/// The width of each of `count` cards in a row.
fn share(width: f32, count: f32) -> f32 {
    ((width - 12. * (count - 1.)) / count).floor()
}

fn permission(s: &Ink) -> El {
    let mut k = (*kit()).clone();
    k.metrics.checkbox = Some(CheckboxColors {
        fill: k.c.bg_accent,
        border: k.c.bg_accent,
        mark: k.c.white,
        size: 18.,
        ..CheckboxColors::kit(&k)
    });
    let label = t("Let agents edit");
    let about = t(
        "Turn this off and new agents can only look, comment and point. You can change it for each agent later.",
    );
    let words = col()
        .mt(-2.)
        .child(text(label).font(style(15., 500.)).color(k.c.text_base))
        .child(detail(14., about));
    Checkbox::new(s.access.usual_level() == Level::Edit)
        .label(label)
        .description(about)
        .gap(12.)
        .content(words)
        .wrap()
        .on_toggle(|s: &mut Ink| {
            let next = match s.access.usual_level() {
                Level::Edit => Level::Review,
                Level::Review => Level::Edit,
            };
            s.access.set_usual_level(next);
        })
        .build(&k)
        .key("setup/edit")
        .items_start()
}

// The cursor

fn slices(s: &Ink, step: Step, height: f32) -> El {
    let k = &*kit();
    let ink = ink();
    let agent = agent(s).map(|(_, color)| color);
    let greys = if k.dark {
        [0x3b3c41, 0x2a2b2f, 0x1e1f23]
    } else {
        [0xc9cbd2, 0xdadce1, 0xe7e8ec]
    }
    .map(Color::srgb);
    let mut colors = [ink.tip, ink.paper, greys[0], greys[0], greys[1], greys[2]];
    let inked = match (step, agent) {
        (Step::Welcome, _) => 1,
        (Step::Connect, Some(color)) => {
            (colors[0], colors[2]) = (color, color);
            3
        }
        (Step::Look | Step::Connect, _) => 2,
        (Step::Start, _) => {
            colors[2] = agent.unwrap_or(greys[0]);
            6
        }
    };
    let fade = Spring::new(0.45, 0.);
    let layers = art::SLICES
        .iter()
        .zip(colors)
        .enumerate()
        .flat_map(|(i, (path, color))| {
            let on = i < inked;
            let layer = |shape: Shape, key: &str, shown: bool| {
                el().key(format!("{key}-{i}"))
                    .absolute(0., 0.)
                    .size(PANEL, height)
                    .shape(shape)
                    .opacity(if shown { 1. } else { 0. })
                    .opacity_motion(fade)
            };
            let edge = Shape::new().stroke_svg(path, 1.5, LineCap::Butt, k.c.border_strong);
            [
                layer(edge, "outline", !on),
                layer(Shape::new().fill_svg(path, color), "slice", on),
            ]
        });
    let tip = match step {
        Step::Connect => agent.unwrap_or(ink.tip),
        _ => ink.tip,
    };
    let lockup = row()
        .absolute(40., 36.)
        .role("img")
        .label("Ink")
        .child(brand::mark(36., tip))
        .child(
            el().size(61., 36.)
                .child(icon(&art::WORDMARK, 64.).color(ink.paper).absolute(0., 0.)),
        );
    el().key("setup/cursor")
        .w(PANEL)
        .h_full()
        .shrink_by(0.)
        .clip_soft(0.)
        .border_sides([0., 1., 0., 0.], k.c.border_base)
        .children(layers)
        .child(lockup)
}

// Steps

pub fn view(s: &Ink, cx: &Cx<Ink>) -> Option<El> {
    let step = s.ext.onboarding.step?;
    let k = &*kit();
    let (window, height) = cx.window_size();
    let panel = window >= WIDE;
    let room = if panel { window - PANEL } else { window };
    let widest = if panel { SIDES } else { f32::INFINITY };
    let side = ((room - WIDTH) / 2.).clamp(24., widest);
    let width = (room - 2. * side).min(WIDTH);

    let (heading, about, mut content) = match step {
        Step::Welcome => welcome(),
        Step::Look => look(width),
        Step::Connect => connect(s, width),
        Step::Start => start(width),
    };
    let short = height < 780.;
    if short && let Some(first) = content.first_mut() {
        first.set_mt(28.);
    }
    let at = step as usize + 1;
    let body = col()
        .key(format!("setup/{at}"))
        .w(width)
        .pt(if short { 16. } else { 64. })
        .pb(24.)
        .child(detail(14., tf("Step {0} of 4", &[&at.to_string()])))
        .child(brand::headline(&heading, 48.).role("heading").mt(12.))
        .child(detail(18., about).max_w(540.).mt(14.))
        .children(content);
    let scrolled = k.scroll_bar(
        col()
            .key(format!("setup/body-{at}"))
            .w_full()
            .h_full()
            .px(side)
            .scroll(ScrollSpec::default())
            .child(body),
    );
    let form = col()
        .grow(1.)
        .min_w(0.)
        .h_full()
        .child(el().h(chrome::TITLEBAR).shrink_by(0.))
        .child(scrolled.grow(1.).min_h(0.))
        .child(
            row()
                .w(width + 2. * side)
                .shrink_by(0.)
                .px(side)
                .pt(12.)
                .pb(if short { 20. } else { 48. })
                .items_center()
                .children(footer(step, agent(s).is_some())),
        );
    Some(
        el().key("setup")
            .w_full()
            .h_full()
            .fill(ink().canvas)
            .color(k.c.text_base)
            .child(
                row()
                    .w_full()
                    .h_full()
                    .children(panel.then(|| slices(s, step, height)))
                    .child(form),
            )
            .child(
                el().absolute(0., 0.)
                    .w_full()
                    .h(chrome::TITLEBAR)
                    .window_drag(),
            ),
    )
}

fn footer(step: Step, connected: bool) -> Vec<El> {
    let gap = || el().grow(1.);
    let to = |key, label, step| {
        button(
            key,
            t(label),
            Weight::Quiet,
            move |s: &mut Ink, _: &mut Tx| go(s, step),
        )
    };
    let main = |label| {
        button(
            "setup/next",
            t(label),
            Weight::Main,
            |s: &mut Ink, _: &mut Tx| next(s),
        )
    };
    match step {
        Step::Welcome => vec![
            to("setup/skip", "Skip setup", Step::Start).ml(-12.),
            gap(),
            main("Get started"),
        ],
        Step::Look => vec![
            to("setup/back", "Back", Step::Welcome).ml(-12.),
            gap(),
            to("setup/skip", "Skip setup", Step::Start).mr(12.),
            main("Continue"),
        ],
        Step::Connect => {
            let mut row = vec![to("setup/back", "Back", Step::Look).ml(-12.), gap()];
            if !connected {
                row.push(to("setup/later", "Do this later", Step::Start).mr(12.));
            }
            row.push(main("Continue"));
            row
        }
        Step::Start => vec![
            to("setup/back", "Back", Step::Connect).ml(-12.),
            gap(),
            button(
                "setup/home",
                t("Go to Home"),
                Weight::Plain,
                |s: &mut Ink, _: &mut Tx| finish(s),
            ),
        ],
    }
}

/// A step's headline, the line under it, and the rest.
type Page = (String, String, Vec<El>);

fn welcome() -> Page {
    (
        t("One page,\nmany hands").into(),
        t("You and your agents work on the same design, at the same time. Ink saves files locally.").into(),
        vec![
            detail(
                15.,
                t("Next, pick a look, connect an agent and choose where to start."),
            )
            .mt(36.),
        ],
    )
}

fn look(width: f32) -> Page {
    let theme = prefs().theme;
    let share3 = share(width, 3.);
    let themes = [
        (Theme::System, "System", Art::LookSystem),
        (Theme::Dark, "Dark", Art::LookDark),
        (Theme::Light, "Light", Art::LookLight),
    ]
    .map(|(choose, label, picture)| {
        let (label, on) = (t(label), theme == choose);
        choice(
            format!("setup/theme/{choose:?}"),
            label,
            on,
            share3,
            move |_| {
                change(|p| p.theme = choose);
            },
        )
        .padding(10.)
        .child(
            el().clip_rounded(7.)
                .child(brand::picture(picture, share3 - 20.)),
        )
        .child(
            row()
                .gap(12.)
                .px(6.)
                .pt(12.)
                .pb(4.)
                .items_center()
                .child(dot(on))
                .child(title(label).truncate()),
        )
    });
    let dark = settings::dark_look();
    let palettes = [
        (Look::Standard, "Blume Soft", theme::BLUME_SWATCHES),
        (Look::Classic, "Ink Classic", theme::CLASSIC_SWATCHES),
    ]
    .map(|(look, label, swatches)| {
        let on = dark == look;
        named(
            format!("setup/dark/{label}"),
            t(label),
            on,
            share(width, 2.),
            &swatches,
            move |_| settings::use_dark_look(look.clone()),
        )
    });
    (
        t("Pick a look").into(),
        t("This changes the editor only. Your designs keep their own colours.").into(),
        vec![
            set(t("Appearance"), themes.into()).mt(36.),
            set(t("Dark colours"), palettes.into()).mt(26.),
            detail(
                14.,
                t("You can also import a T3 theme later, in Colour themes."),
            )
            .mt(16.),
        ],
    )
}

fn connect(s: &Ink, width: f32) -> Page {
    if let Some((name, color)) = agent(s) {
        return (
            tf("{0} is in", &[name]),
            t("It has its own cursor and colour. When it edits, the tip of the logo takes that colour.").into(),
            vec![
                meeting(name, color, width).mt(36.),
                permission(s).mt(20.),
            ],
        );
    }
    let sizes = settings::Text {
        words: style(15., 500.),
        code: TextStyle::new(13., 400.).lh(20.).mono(),
    };
    let (tip, status) = settings::status(s);
    let status = if s.server.is_some() {
        t("Ready for connections. The sample design is open for your agent to find.").to_owned()
    } else {
        status
    };
    (
        t("Give your agent a cursor").into(),
        t("Add Ink to the coding tool you already use. A connected client can read open designs and may send their contents to its model provider.").into(),
        vec![
            el().w_full().mt(36.).child(settings::picker(s)),
            settings::guide(s, &sizes).mt(20.),
            permission(s).mt(20.),
            row()
                .w_full()
                .mt(16.)
                .gap(6.)
                .items_center()
                .role("status")
                .child(brand::mark(24., tip))
                .child(detail(14., status).grow(1.).min_w(0.)),
        ],
    )
}

/// An agent at work on a poster, in its own colour.
fn meeting(name: &str, color: Color, width: f32) -> El {
    let k = &*kit();
    let poster = col()
        .absolute(190., 36.)
        .size(150., 178.)
        .fill(Color::srgb(0xf8f6f1))
        .padding(14.)
        .gap(14.)
        .child(el().w_full().h(100.).fill(Color::srgb(0xff592e)))
        .child(
            text("Parallel Lines")
                .font(TextStyle::new(17., 700.).lh(18.))
                .color(Color::srgb(0x191918)),
        );
    let handle = |x: f32, y: f32| {
        el().absolute(x - 4., y - 4.)
            .size(8., 8.)
            .fill(k.c.white)
            .border(2., color)
    };
    let selection = el().absolute(196., 42.).size(138., 120.).border(2., color);
    let label = row()
        .absolute(406., 170.)
        .h(30.)
        .px(12.)
        .max_w(width - 420.)
        .items_center()
        .radius(6.)
        .fill(color)
        .child(
            text(name)
                .font(TextStyle::new(15., 600.).lh(20.))
                .color(ink().on_presence)
                .truncate(),
        );
    el().w_full()
        .h(250.)
        .radius(14.)
        .clip_rounded(14.)
        .border(1., k.c.border_strong)
        .a11y_hidden()
        .child(overlay::dots())
        .child(poster)
        .child(selection)
        .children([(196., 42.), (334., 42.), (196., 162.), (334., 162.)].map(|(x, y)| handle(x, y)))
        .child(brand::mark(48., color).absolute(366., 130.))
        .child(label)
}

fn start(width: f32) -> Page {
    let k = &*kit();
    let card = |key: &'static str,
                glyph: &'static Icon,
                label: &'static str,
                about: &'static str,
                press: fn(&mut Ink, &mut Tx)| {
        let words = col()
            .grow(1.)
            .min_w(0.)
            .child(
                text(t(label))
                    .font(TextStyle::new(18., 600.).lh(25.))
                    .color(k.c.text_base),
            )
            .child(detail(15., t(about)));
        k.interactive(
            row()
                .key(key)
                .w(width)
                .min_h(92.)
                .px(24.)
                .gap(20.)
                .items_center()
                .radius(12.)
                .fill(k.c.surface_raised)
                .border(1., k.c.border_strong)
                .role("button")
                .label(t(label))
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 2., k.c.border_focus),
        )
        .on_press(press)
        .child(icon(glyph, 28.).color(k.c.text_base))
        .child(words)
        .child(icon(&icons::CHEVRON_RIGHT, 18.).color(k.c.icon_muted))
    };
    let palette = row()
        .mt(28.)
        .gap(12.)
        .items_center()
        .child(
            row()
                .h(28.)
                .px(10.)
                .items_center()
                .radius(6.)
                .fill(k.c.layer_02)
                .border(1., k.c.border_strong)
                .child(
                    text(settings::shortcut_label(settings::Action::binding("palette")))
                        .font(style(14., 500.)),
                ),
        )
        .child(detail(15., t("finds every command and setting.")));
    let cards = col()
        .mt(36.)
        .gap(12.)
        .child(card(
            "setup/new",
            &icons::PLUS,
            "New design",
            "An empty page.",
            |s, _| {
                finish(s);
                files::new(s);
            },
        ))
        .child(card(
            "setup/sample",
            &icons::SAMPLE,
            "Sample design",
            "A music player to take apart.",
            |s, _| {
                show_sample(s);
                close(s);
            },
        ))
        .child(card(
            "setup/import",
            &icons::IMPORT,
            "Import a file",
            "Figma, SVG or Pen schema JSON. Ink makes a new copy.",
            |s, tx| {
                finish(s);
                interchange::open(s, tx);
            },
        ));
    (
        t("Where do you want to start?").into(),
        t("You’ll find all of this on Home too.").into(),
        vec![cards, palette],
    )
}
