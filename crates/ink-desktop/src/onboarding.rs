//! First launch and Run setup again. Only the sample tab belongs to this flow.

mod art;
mod first;
mod look;

pub(crate) use art::{editor, nib, still};
pub use first::leaving;

use ink_agent::Level;
use ink_connect::Client;
use ink_owner::{Library, Owner};
use rune::{Color, Cx, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, glyphs};

use crate::{
    brand, canvas, chrome,
    files::{self, Loaded},
    icons::{self, icon},
    interchange,
    settings::{self, change, t, tf},
    state::Ink,
    tabs,
    theme::{self, ink, kit},
    widgets::{self, Button},
};

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Welcome,
    Look,
    Agents,
    Start,
}

#[derive(Default)]
pub struct State {
    step: Option<Step>,
    first: Option<Box<first::First>>,
    sample: Option<u64>,
    discover: bool,
    clients: Vec<Client>,
    divider: f32,
    reveal: Option<Reveal>,
}

struct Reveal {
    start: f64,
    progress: f32,
}

/// Whether nobody has used Ink on this account yet. Call before anything is saved.
pub fn is_first_run() -> bool {
    std::env::var_os("INK_DATA_DIR").is_none()
        && !settings::exist()
        && Library::default_root().is_ok_and(|root| !root.join("library.json").exists())
}

pub fn is_open(s: &Ink) -> bool {
    let setup = &s.ext.onboarding;
    setup.step.is_some()
        || setup
            .first
            .as_ref()
            .is_some_and(|first| !first.is_leaving())
}

fn wet_look() -> bool {
    settings::dark_look() == theme::Look::Wet
        && match settings::prefs().theme {
            settings::Theme::System => theme::is_dark(),
            settings::Theme::Dark => true,
            settings::Theme::Light => false,
        }
}

pub fn begin(s: &mut Ink) {
    s.open = None;
    crate::extensions::close_drawer(s);
    change(|p| p.welcomed = true);
    if wet_look() {
        first::begin(s);
        return;
    }
    let setup = &mut s.ext.onboarding;
    setup.step = Some(Step::Welcome);
    setup.first = None;
    setup.divider = 0.5;
    setup.reveal = None;
    setup.discover = true;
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
    s.select(vec!["cover".into()]);
    id
}

fn show_sample(s: &mut Ink) {
    match s.ext.onboarding.sample.filter(|id| tabs::is_open(s, *id)) {
        Some(id) => {
            tabs::activate(s, id);
        }
        None => s.ext.onboarding.sample = Some(add_sample(s)),
    }
}

pub fn close(s: &mut Ink) {
    if is_open(s) {
        s.open = None;
        s.ext.onboarding.step = None;
        s.ext.onboarding.first = None;
        s.ext.onboarding.reveal = None;
        s.ext.onboarding.discover = false;
    }
}

/// The sample goes too, unless someone worked on it.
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

fn go(s: &mut Ink, step: Step, tx: &mut Tx) {
    s.ext.settings.preset.close();
    if step == Step::Agents {
        if wet_look() {
            first::begin(s);
            first::choose_agents(s, tx);
            return;
        }
        settings::prepare_guide(s);
        show_sample(s);
    }
    let setup = &mut s.ext.onboarding;
    setup.reveal = (setup.step == Some(Step::Welcome) && step == Step::Look).then(|| Reveal {
        start: tx.clock(),
        progress: 0.,
    });
    setup.step = Some(step);
    if step == Step::Start {
        tx.focus("setup/new", true);
    } else {
        tx.blur();
    }
    tx.instant();
}

fn next(s: &mut Ink, tx: &mut Tx) {
    match s.ext.onboarding.step {
        Some(Step::Welcome) => go(s, Step::Look, tx),
        Some(Step::Look) => go(s, Step::Agents, tx),
        Some(Step::Agents) => go(s, Step::Start, tx),
        Some(Step::Start) | None => {}
    }
}

fn back(s: &mut Ink, tx: &mut Tx) {
    match s.ext.onboarding.step {
        Some(Step::Start) => go(s, Step::Agents, tx),
        Some(Step::Agents) => go(s, Step::Look, tx),
        Some(Step::Look) => go(s, Step::Welcome, tx),
        Some(Step::Welcome) | None => {}
    }
}

/// Tab, menus and child dialogs keep their own keyboard handling.
pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.confirm.is_some()
        || settings::is_open(s)
        || s.open.is_some()
        || s.ext.settings.preset.is_open()
        || tx.text_focused()
    {
        return false;
    }
    if s.ext.onboarding.first.is_some() {
        return first::key(s, e, tx);
    }
    match e.key {
        Key::Tab => return false,
        Key::Enter => next(s, tx),
        Key::Escape => back(s, tx),
        _ => {}
    }
    true
}

pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    if s.ext.onboarding.first.is_some() {
        if !wet_look() && is_open(s) {
            begin(s);
            return true;
        }
        return first::poll(s, tx.clock(), tx);
    }
    if std::mem::take(&mut s.ext.onboarding.discover) {
        s.link.run(
            || {
                [Client::Codex, Client::ClaudeCode, Client::OpenCode]
                    .into_iter()
                    .filter(|client| ink_provider::program::find(client.id()).is_some())
                    .collect()
            },
            |s, clients, _| s.ext.onboarding.clients = clients,
        );
    }
    let Some(reveal) = &mut s.ext.onboarding.reveal else {
        return false;
    };
    let duration = if settings::reduced_motion() {
        0.18
    } else {
        0.62
    };
    let elapsed = tx.clock() - reveal.start;
    if elapsed >= duration {
        s.ext.onboarding.reveal = None;
    } else {
        let t = (elapsed / duration).clamp(0., 1.) as f32;
        reveal.progress = t * t * (3. - 2. * t);
        tx.wake_at(tx.clock());
    }
    tx.instant();
    true
}

pub fn view(s: &Ink, cx: &Cx<Ink>) -> Option<El> {
    if s.ext.onboarding.first.is_some() {
        return first::view(s, cx);
    }
    let step = s.ext.onboarding.step?;
    let (w, h) = cx.window_size();
    let k = &*kit();
    let mut layer = vec![];
    let page = match step {
        Step::Welcome => welcome(s, w, h),
        Step::Look => look::view(s, w, h, &mut layer),
        Step::Agents | Step::Start => {
            let card = if step == Step::Agents {
                agents(s)
            } else {
                start()
            };
            row()
                .size(w, h)
                .center()
                .child(art::workspace(k.dark, w, h).absolute(0., 0.))
                .child(el().absolute(0., 0.).size(w, h).fill(k.c.scrim))
                .child(card)
        }
    };
    Some(
        el().key("setup")
            .w_full()
            .h_full()
            .on_layout(|s: &mut Ink, [_, _, w, h]| s.view.size = [w, h])
            .fill(k.c.layer_01)
            .color(k.c.text_base)
            .font(k.ty.ui)
            .child(page.key(match step {
                Step::Welcome => "setup/1",
                Step::Look => "setup/2",
                Step::Agents => "setup/3",
                Step::Start => "setup/4",
            }))
            .child(
                el().absolute(0., 0.)
                    .w_full()
                    .h(chrome::TITLEBAR)
                    .window_drag(),
            )
            .children(layer),
    )
}

fn button(
    key: &'static str,
    label: &'static str,
    variant: ButtonVariant,
    width: f32,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let button = Button::new(t(label))
        .variant(variant)
        .on_press(press)
        .build(&theme::action_kit(variant));
    widgets::keyboard_button(button.key(key).size(width, 26.).shrink_by(0.))
}

fn skip() -> El {
    button(
        "setup/skip",
        "Skip setup",
        ButtonVariant::Ghost,
        92.,
        |s, tx| go(s, Step::Start, tx),
    )
}

fn previous(width: f32) -> El {
    button("setup/back", "Back", ButtonVariant::Ghost, width, back)
}

fn panel(step: Step, w: f32, h: f32, title: &str) -> El {
    let k = &*kit();
    let steps = [
        (Step::Look, "Look", 24.),
        (Step::Agents, "Agents", 108.),
        (Step::Start, "Start", 206.),
    ]
    .map(|(item, label, x)| {
        let active = step == item;
        row()
            .absolute(x, 20.)
            .items_center()
            .gap(8.)
            .child(el().size(28., 2.).fill(if active {
                k.c.text_base
            } else {
                k.c.border_strong
            }))
            .child(text(t(label)).font(k.ty.ui).color(if active {
                k.c.text_base
            } else {
                k.c.text_muted
            }))
    });
    let content = el()
        .size(w, h)
        .shrink_by(0.)
        .fill(k.c.layer_01)
        .children(steps)
        .child(
            text(title)
                .role("heading")
                .font(ink().display)
                .absolute(24., if step == Step::Start { 54. } else { 52. })
                .max_w(w - 48.)
                .truncate(),
        );
    k.elevate(content, &k.elevation.floating)
}

fn welcome(s: &Ink, w: f32, h: f32) -> El {
    let k = &*kit();
    let short = h < 730.;
    let rim = look::rim(h);
    let nib_h = (h * 560. / 900.).min(w * 0.48);
    let nib_w = nib_h * 204.5929 / 560.;
    let y = if short { h * 0.675 } else { h * 616. / 900. };
    let (heading, description) = if short {
        (ink().display, ink().reading)
    } else {
        (
            TextStyle::new(44., 500.).lh(46.).tracking(-1.54),
            TextStyle::new(15., 400.).lh(21.),
        )
    };
    let clients = &s.ext.onboarding.clients;
    let names = clients.iter().map(|client| {
        row()
            .gap(8.)
            .items_center()
            .child(row().child(theme::unassigned()).child(theme::unassigned()))
            .child(text(client.name()).font(ink().reading))
    });
    let centered = |top| row().absolute(0., top).w_full().center();
    el().size(w, h)
        .fill(if k.dark {
            Color::srgb(0x000208)
        } else {
            Color::srgb(0xf4f8ff)
        })
        .child(
            art::horizon()
                .key("setup/horizon")
                .absolute(0., rim - 0.412 * h)
                .size(w, h),
        )
        .child(
            nib()
                .absolute((w - nib_w) / 2., rim - nib_h)
                .size(nib_w, nib_h),
        )
        .children(
            (!short).then(|| centered(y - 164.).child(brand::agent_mark(36., [k.c.text_base; 2]))),
        )
        .child(
            centered(y - if short { 82. } else { 114. })
                .child(text(t("Welcome to Ink")).font(heading).role("heading")),
        )
        .child(
            centered(y - if short { 42. } else { 52. }).child(
                text(t("Design on one canvas with the agents you already use."))
                    .font(description)
                    .color(k.c.text_muted),
            ),
        )
        .child(
            button(
                "setup/next",
                "Get started",
                ButtonVariant::Contrast,
                200.,
                next,
            )
            .h(32.)
            .absolute(w / 2. - 100., y),
        )
        .child(
            button(
                "setup/open",
                "Open a file instead",
                ButtonVariant::Ghost,
                188.,
                files::open,
            )
            .absolute(w / 2. - 94., y + 42.),
        )
        .children((!clients.is_empty()).then(|| {
            centered(h - if short { 64. } else { 80. })
                .h(32.)
                .gap(if w < 900. { 16. } else { 30. })
                .child(
                    text(t(if cfg!(target_os = "macos") {
                        "Found on this Mac"
                    } else {
                        "Found on this PC"
                    }))
                    .font(ink().reading)
                    .color(k.c.text_faint),
                )
                .children(names)
        }))
        .child(skip().w(118.).absolute(w - 142., h - 50.))
}

fn agents(s: &Ink) -> El {
    let k = &*kit();
    let sample = s.ext.onboarding.sample == Some(s.tab_id);
    let joined = canvas::others(s).find(|p| sample && !p.human);
    let title = joined.as_ref().map_or_else(
        || t("Give your agent a cursor").to_owned(),
        |p| tf("{0} is in", &[&p.name]),
    );
    let content = if let Some(person) = &joined {
        let pair = s.colors.pair(&person.session);
        let client = s
            .server
            .as_ref()
            .and_then(|server| server.client_name(&person.session))
            .unwrap_or_else(|| person.name.clone());
        let level = s.access.level_for(&person.session, &s.owner);
        let access = match level {
            Level::Edit => t("Edit"),
            Level::Review => t("Review"),
        };
        el().w_full()
            .h(182.)
            .child(theme::stripe(pair).size(40., 8.).absolute(0., 22.))
            .child(
                text(&person.name)
                    .font(ink().title)
                    .absolute(52., 16.)
                    .max_w(422.)
                    .truncate(),
            )
            .child(
                text(tf("{0} is looking at the sample design.", &[&client]))
                    .color(k.c.text_muted)
                    .absolute(52., 40.)
                    .max_w(422.)
                    .truncate(),
            )
            .child(
                col()
                    .absolute(508., 2.)
                    .w(104.)
                    .gap(6.)
                    .items_center()
                    .child(brand::access_thumbnail(pair, level, true))
                    .child(text(access)),
            )
            .child(
                text(t("Your agent has its own cursor and selection."))
                    .absolute(0., 112.)
                    .font(ink().reading),
            )
    } else {
        let sizes = settings::Text {
            words: k.ty.ui,
            code: k.ty.mono,
        };
        let notice = t(
            "A connected client can read open designs and may send their contents to its model provider.",
        );
        col()
            .w_full()
            .shrink_by(0.)
            .child(text(notice).font(ink().reading).wrap().w_full())
            .child(settings::picker(s).mt(17.).w_full())
            .child(settings::guide(s, &sizes).mt(14.))
    };
    let label = t("Let new agents edit in this window");
    let access = widgets::switch(s.access.usual_level() == Level::Edit, label)
        .on_toggle(|s: &mut Ink| {
            let next = match s.access.usual_level() {
                Level::Edit => Level::Review,
                Level::Review => Level::Edit,
            };
            s.access.set_usual_level(next);
        })
        .build()
        .key("setup/edit")
        .child(text(label).font(k.ty.ui_medium).a11y_hidden());
    let body = k.scroll_bar(
        col()
            .key("setup/guide")
            .absolute(24., 98.)
            .size(612., 190.)
            .scroll(ScrollSpec::default())
            .child(content),
    );
    panel(Step::Agents, 660., 388., &title)
        .child(body)
        .child(access.absolute(24., 294.))
        .child(previous(58.).absolute(12., 342.))
        .children(joined.is_none().then(|| {
            button(
                "setup/later",
                "Do this later",
                ButtonVariant::Ghost,
                112.,
                next,
            )
            .absolute(404., 342.)
        }))
        .child(
            button("setup/next", "Next", ButtonVariant::Contrast, 108., next).absolute(528., 342.),
        )
}

fn start() -> El {
    let k = &*kit();
    let tile = |x,
                key: &'static str,
                name: &'static str,
                detail: &'static str,
                picture: El,
                run: fn(&mut Ink, &mut Tx)| {
        let plate = row()
            .size(188., 96.)
            .center()
            .fill(ink().field)
            .focus_ring_for(key, 2., -2., k.c.border_focus)
            .child(picture);
        k.interactive(
            col()
                .key(key)
                .absolute(x, 116.)
                .w(188.)
                .items_center()
                .focusable(true)
                .no_focus_ring()
                .press_on_return()
                .role("button")
                .label(t(name))
                .description(t(detail))
                .on_press(run)
                .child(plate)
                .child(text(t(name)).font(ink().title).mt(10.))
                .child(text(t(detail)).font(k.ty.ui).mt(8.).color(k.c.text_muted)),
        )
    };
    let blank = el()
        .size(60., 64.)
        .center()
        .fill(k.c.layer_01)
        .border(1., k.c.border_strong)
        .child(icon(&icons::PLUS, 16.));
    let black = Color::srgb(0x191918);
    let sample = el()
        .size(92., 80.)
        .fill(Color::srgb(0xf8f6f1))
        .child(
            el().absolute(6., 6.)
                .size(80., 40.)
                .fill(Color::srgb(0xff592e)),
        )
        .child(
            text("Parallel Lines")
                .font(k.ty.ui_medium)
                .color(black)
                .absolute(8., 52.),
        )
        .child(el().absolute(8., 71.).size(76., 1.).fill(black));
    let import = el()
        .size(188., 96.)
        .color(k.c.icon_base)
        .child(icon(&glyphs::FOLDER, 36.).absolute(76., 29.))
        .child(icon(&icons::CHEVRON_DOWN, 14.).absolute(114., 54.));
    panel(Step::Start, 632., 336., t("Where do you want to start?"))
        .child(tile(
            24.,
            "setup/new",
            "New design",
            "An empty page",
            blank,
            |s, _| {
                finish(s);
                files::new(s);
            },
        ))
        .child(tile(
            222.,
            "setup/sample",
            "Sample design",
            "A music player to explore",
            sample,
            |s, _| {
                show_sample(s);
                close(s);
            },
        ))
        .child(tile(
            420.,
            "setup/import",
            "Import a file",
            "Figma, SVG or Pen JSON",
            import,
            |s, tx| {
                finish(s);
                interchange::open(s, tx);
            },
        ))
        .child(previous(64.).absolute(12., 284.))
        .child(
            button(
                "setup/home",
                "Go to Home",
                ButtonVariant::Contrast,
                122.,
                |s, _| finish(s),
            )
            .absolute(486., 284.),
        )
}
