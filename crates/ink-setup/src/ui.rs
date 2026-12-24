//! Setup's window. Sizes and colours are the designer's, for a window of 760 by 500.

use std::{path::PathBuf, process::Command, sync::LazyLock};

use rune::{
    App, AppSpec, CloseResponse, Color, Cx, El, Family, FileDialogOptions, Key, KeyEvent, LineCap,
    Shape, Spring, TextEdit, TextStyle, Titlebar, Tx, Waker, WindowOptions, col, el, icon, row,
    text,
};
use rune_kit::{Checkbox, CheckboxColors, Kit, PaletteSeed, Progress, TextInput};

use crate::{
    art, install, location,
    product::{EDITOR, Places, VERSION},
    receipt::{Choices, Receipt},
    remove,
    running::Busy,
    task::{Stop, Task},
    words::{t, tf},
};

pub const TITLE: &str = "Ink Setup";
const SIZE: [f32; 2] = [760., 500.];
const PANEL: f32 = 300.;
const LEFT: f32 = 336.;
const WIDTH: f32 = 388.;
/// The most programs or designs the busy screen lists.
const LISTED: usize = 2;

static FONTS: &[&[u8]] = &[include_bytes!(
    "../../ink-desktop/assets/fonts/FamiljenGrotesk.ttf"
)];

// The editor's dark colours, from Blume Soft and the cursor's slices.
const CANVAS: u32 = 0x07070a;
const PAPER: u32 = 0xf4f4f7;
const MUTED: u32 = 0xafb0b5;
const OVERLAY: u32 = 0x141518;
const FIELD: u32 = 0x151619;
const RAISED: u32 = 0x1c1d20;
const EDGE: u32 = 0x202125;
const INPUT: u32 = 0x323336;
const STRONG: u32 = 0x3b3c41;
const TRACK: u32 = 0x2a2b2f;
const TIP: u32 = 0x998cfc;
const ACCENT: u32 = 0x755ae4;
const WARM: u32 = 0xf5c78e;
const CONTROL: u32 = 0x77787e;
const ERROR: u32 = 0xfea69c;
const ERROR_EDGE: u32 = 0xf27166;
const ERROR_FILL: u32 = 0x22110f;

/// Colours of the slices once each is inked.
const INKED: [u32; 6] = [TIP, PAPER, STRONG, TRACK, 0x1e1f23, 0x16171a];

fn rgb(hex: u32) -> Color {
    Color::srgb(hex)
}

static KIT: LazyLock<Kit> = LazyLock::new(|| {
    let mut kit = Kit::from_palette(PaletteSeed {
        bg: rgb(OVERLAY),
        fg: rgb(PAPER),
        accent: rgb(ACCENT),
    });
    kit.c.border_focus = rgb(TIP);
    for edge in [
        &mut kit.c.border_base,
        &mut kit.c.border_weak,
        &mut kit.c.std_border,
    ] {
        *edge = rgb(INPUT);
    }
    kit.metrics.checkbox = Some(CheckboxColors {
        fill: rgb(ACCENT),
        border: rgb(ACCENT),
        mark: rgb(PAPER),
        unchecked_fill: Some(rgb(FIELD)),
        unchecked_border: Some(rgb(CONTROL)),
        size: 18.,
        radius: 3.,
        ..CheckboxColors::kit(&kit)
    });
    kit
});

#[derive(Clone, Copy, PartialEq)]
pub enum Purpose {
    Install,
    Update,
    Remove,
}

#[derive(Clone, Debug)]
enum Screen {
    Start,
    Options,
    Working,
    Done,
    Busy(Busy),
    Failed(String),
}

struct Setup {
    places: Places,
    installed: Option<Receipt>,
    removing: bool,
    /// Ink closed for this, so it opens again whatever happens.
    updating: bool,
    screen: Screen,
    folder: TextEdit,
    /// What is wrong with the folder.
    problem: Option<&'static str>,
    choices: Choices,
    keep_data: bool,
    is_new: bool,
    /// Where Ink ended up.
    root: PathBuf,
    task: Option<Task>,
    /// What removing couldn’t delete.
    leftover: Option<String>,
    waker: Option<Waker>,
}

pub fn run(
    places: Places,
    installed: Option<Receipt>,
    purpose: Purpose,
    dir: Option<PathBuf>,
    args: Vec<String>,
) {
    let spec = AppSpec {
        fonts: FONTS,
        setup: Some(|s: &mut Setup, waker| {
            s.waker = Some(waker);
            if s.updating {
                begin(s);
            }
        }),
        poll: Some(poll),
        on_key: Some(key),
        scenes: SCENES,
        ..AppSpec::new(
            TITLE,
            SIZE.into(),
            || unreachable!("run supplies the state"),
            view,
        )
    };
    let mut window = WindowOptions::default();
    window.resizable = false;
    App::new_with(spec, move || {
        let shown = match (&installed, dir) {
            (Some(receipt), _) => receipt.root.display().to_string(),
            (None, Some(dir)) => dir.display().to_string(),
            (None, None) if places.sandbox => places.root.display().to_string(),
            (None, None) => r"%LOCALAPPDATA%\Programs\Ink".into(),
        };
        let removing = purpose == Purpose::Remove;
        let missing = removing && installed.is_none();
        Setup {
            is_new: !places.is_used(),
            choices: installed
                .as_ref()
                .map_or_else(Choices::default, |receipt| receipt.choices),
            root: installed
                .as_ref()
                .map_or_else(|| places.root.clone(), |receipt| receipt.root.clone()),
            screen: if missing {
                Screen::Failed(t("Ink isn’t installed for this account.").into())
            } else {
                Screen::Start
            },
            folder: TextEdit::new(shown),
            problem: None,
            places,
            installed,
            removing,
            updating: purpose == Purpose::Update,
            keep_data: true,
            task: None,
            leftover: None,
            waker: None,
        }
    })
    .args(args)
    .app_id("dev.ink.setup")
    .window_options(window)
    .titlebar(Titlebar::new(40.).controls(false))
    .on_close_request(|s: &mut Setup, tx: &mut Tx| {
        // Closing the window while files are moving only asks for a cancel.
        if s.task.is_none() {
            quit(s, tx);
            return CloseResponse::Close;
        }
        stop(s);
        CloseResponse::Defer
    })
    .run();
}

fn poll(s: &mut Setup, _: f64, tx: &mut Tx) -> bool {
    let Some(task) = &s.task else { return false };
    let Some(result) = task.take_result() else {
        return true;
    };
    s.task = None;
    s.screen = match result {
        Ok(root) => {
            if let Some(root) = root {
                s.root = root;
            }
            Screen::Done
        }
        Err(Stop::Cancelled) => Screen::Start,
        Err(Stop::Busy(busy)) => Screen::Busy(busy),
        Err(Stop::Folder(why)) => {
            s.problem = Some(why);
            Screen::Options
        }
        Err(Stop::Leftover(message)) => {
            s.leftover = Some(message);
            Screen::Done
        }
        Err(Stop::Failed(message)) => Screen::Failed(message),
    };
    if s.updating && matches!(s.screen, Screen::Done | Screen::Start) {
        quit(s, tx);
    }
    true
}

fn begin(s: &mut Setup) {
    let Some(waker) = s.waker.clone().filter(|_| s.task.is_none()) else {
        return;
    };
    let places = s.places.clone();
    s.task = Some(if s.removing {
        let (root, keep) = (s.root.clone(), s.keep_data);
        Task::start(waker, move |_| {
            remove::remove(&root, keep, &places).map(|()| None)
        })
    } else {
        let folder = PathBuf::from(location::expand(&s.folder.text));
        let choices = s.choices;
        Task::start(waker, move |task| {
            install::install(&folder, choices, &places, task).map(Some)
        })
    });
    s.problem = None;
    s.screen = Screen::Working;
}

/// Asks for a cancel. A removal is over in a moment and always finishes.
fn stop(s: &Setup) {
    if let Some(task) = &s.task
        && !s.removing
    {
        task.cancel();
    }
}

fn browse(_: &mut Setup, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t("Choose where to install Ink").into(),
        ..Default::default()
    };
    tx.open_folder(options, |s: &mut Setup, result, _| match result {
        Ok(Some(folder)) => {
            let folder = location::suggest(&folder);
            s.problem = location::check(&folder, &s.places).err();
            s.folder = TextEdit::new(folder.display().to_string());
        }
        Ok(None) => {}
        Err(_) => {
            s.problem = Some(t(location::UNSUITABLE));
        }
    });
}

/// The button on the right of each screen.
fn go(s: &mut Setup, tx: &mut Tx) {
    match s.screen {
        Screen::Start | Screen::Options | Screen::Busy(_) => begin(s),
        Screen::Failed(_) if s.removing && s.installed.is_none() => tx.quit(),
        Screen::Failed(_) => begin(s),
        Screen::Done if s.removing => tx.quit(),
        Screen::Done => open(s, tx),
        Screen::Working => {}
    }
}

fn open(s: &mut Setup, tx: &mut Tx) {
    let program = s.root.join(EDITOR);
    let home = std::env::home_dir().unwrap_or_else(|| s.root.clone());
    match Command::new(&program).current_dir(home).spawn() {
        Ok(_) => tx.quit(),
        Err(error) => s.screen = Screen::Failed(crate::swap::explain(&error, &program)),
    }
}

/// Leaves setup. An update gives the user their Ink back, new or old.
fn quit(s: &mut Setup, tx: &mut Tx) {
    if std::mem::take(&mut s.updating) {
        open(s, tx);
    } else {
        tx.quit();
    }
}

/// The button on the left.
fn back(s: &mut Setup, tx: &mut Tx) {
    match s.screen {
        Screen::Working => stop(s),
        _ if s.removing || s.updating => quit(s, tx),
        Screen::Start => s.screen = Screen::Options,
        Screen::Options | Screen::Busy(_) => s.screen = Screen::Start,
        _ => quit(s, tx),
    }
}

fn key(s: &mut Setup, event: &KeyEvent, tx: &mut Tx) -> bool {
    match (&event.key, &s.screen) {
        // Removing takes a deliberate press of its button.
        (Key::Enter, Screen::Start) if s.removing => return false,
        (Key::Enter, _) => go(s, tx),
        (Key::Escape, Screen::Start | Screen::Done) => quit(s, tx),
        (Key::Escape, _) => back(s, tx),
        _ => return false,
    }
    true
}

// Pieces

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh((size * 1.45).round())
}

fn headline(label: &str) -> El {
    let style = TextStyle::new(36., 700.)
        .family(Family::Named("Familjen Grotesk"))
        .lh(37.5)
        .tracking(-0.72);
    text(label)
        .font(style)
        .color(rgb(PAPER))
        .wrap()
        .role("heading")
}

fn body(label: impl Into<String>) -> El {
    text(label.into())
        .font(style(16., 400.))
        .color(rgb(MUTED))
        .wrap()
        .mt(12.)
}

fn note(label: impl Into<String>) -> El {
    text(label.into())
        .font(style(14., 400.))
        .color(rgb(MUTED))
        .wrap()
}

#[derive(Clone, Copy)]
enum Look {
    Main,
    Plain,
    Danger,
    Quiet,
}

fn button(
    key: &'static str,
    label: &'static str,
    look: Look,
    press: impl Fn(&mut Setup, &mut Tx) + 'static,
) -> El {
    let (fill, edge, ink, weight) = match look {
        Look::Main => (rgb(PAPER), rgb(PAPER), rgb(CANVAS), 600.),
        Look::Plain => (rgb(RAISED), rgb(STRONG), rgb(PAPER), 600.),
        Look::Danger => (rgb(ERROR_FILL), rgb(ERROR_EDGE), rgb(ERROR), 600.),
        Look::Quiet => (Color::TRANSPARENT, Color::TRANSPARENT, rgb(MUTED), 500.),
    };
    let quiet = matches!(look, Look::Quiet);
    let wash = if matches!(look, Look::Main) {
        rgb(0x000000)
    } else {
        rgb(0xffffff)
    };
    let base = row()
        .key(key)
        .h(40.)
        .px(if quiet { 4. } else { 20. })
        .center()
        .shrink_by(0.)
        .radius(8.)
        .fill(fill)
        .border(1., edge)
        .role("button")
        .label(label)
        .focus_ring(2., 2., rgb(TIP));
    KIT.interactive_with(
        base,
        wash.alpha(if quiet { 0. } else { 0.07 }),
        wash.alpha(0.13),
    )
    .on_press(press)
    .child(
        text(label)
            .font(TextStyle::new(15., weight).lh(20.))
            .color(ink),
    )
}

fn option(
    key: &'static str,
    on: bool,
    label: &'static str,
    detail: Option<&'static str>,
    toggle: fn(&mut Setup),
) -> El {
    let words = col()
        .w(WIDTH - 30.)
        .child(
            text(label)
                .font(TextStyle::new(15., 500.).lh(21.))
                .color(rgb(PAPER))
                .wrap(),
        )
        .children(detail.map(|detail| {
            text(detail)
                .font(TextStyle::new(14., 400.).lh(20.))
                .color(rgb(MUTED))
                .wrap()
        }));
    let mut check = Checkbox::new(on)
        .label(label)
        .gap(12.)
        .content(words)
        .on_toggle(toggle);
    if let Some(detail) = detail {
        check = check.description(detail);
    }
    row()
        .min_h(42.)
        .items_start()
        .child(check.build(&KIT).key(key).items_start())
}

fn layer(shape: Shape) -> El {
    el().absolute(0., 0.).size(PANEL, SIZE[1]).shape(shape)
}

fn filled(path: &str, color: u32) -> El {
    layer(Shape::new().fill_svg(path, rgb(color)))
}

fn outlined(path: &str, width: f32, color: u32) -> El {
    layer(Shape::new().stroke_svg(path, width, LineCap::Butt, rgb(color)))
}

/// The cursor, with this many slices inked.
fn cursor(inked: usize) -> El {
    let slices = art::SLICES
        .iter()
        .zip(INKED)
        .enumerate()
        .flat_map(|(i, (path, color))| {
            let on = i < inked;
            let fade = Spring::new(0.45, 0.);
            [
                outlined(path, 1.5, INPUT)
                    .key(format!("outline-{i}"))
                    .opacity(if on { 0. } else { 1. })
                    .opacity_motion(fade),
                filled(path, color)
                    .key(format!("slice-{i}"))
                    .opacity(if on { 1. } else { 0. })
                    .opacity_motion(fade),
            ]
        });
    panel("cursor", slices.collect())
}

fn panel(key: &'static str, layers: Vec<El>) -> El {
    el().key(key)
        .absolute(0., 0.)
        .size(PANEL, SIZE[1])
        .clip_soft(0.)
        .a11y_hidden()
        .children(layers)
}

fn artwork(s: &Setup) -> El {
    match &s.screen {
        Screen::Busy(_) | Screen::Failed(_) => panel(
            "apart",
            vec![filled(art::BUSY_TIP, WARM), filled(art::BUSY_BODY, PAPER)],
        ),
        _ if s.removing => panel(
            "leaving",
            vec![
                filled(art::REMOVE_TIP, TIP),
                outlined(art::REMOVE_BODY, 2., MUTED),
            ],
        ),
        Screen::Start | Screen::Options => cursor(1),
        Screen::Working => cursor(2),
        Screen::Done => cursor(6),
    }
}

// Screens

fn view(s: &Setup, cx: &mut Cx<Setup>) -> El {
    cx.keyboard_focus_only();
    let lockup = el()
        .absolute(24., 24.)
        .size(81.3, 81.3)
        .role("img")
        .label("Ink")
        .child(
            icon(&art::LOCKUP_TIP, 81.3)
                .color(rgb(TIP))
                .absolute(0., 0.),
        )
        .child(
            icon(&art::LOCKUP_REST, 81.3)
                .color(rgb(PAPER))
                .absolute(0., 0.),
        );
    let close = KIT
        .interactive(
            row()
                .key("close")
                .size(40., 40.)
                .center()
                .radius(8.)
                .role("button")
                .label(t("Close"))
                .focus_ring(2., -2., rgb(TIP)),
        )
        .on_press(|s: &mut Setup, tx: &mut Tx| {
            if s.task.is_some() {
                stop(s);
            } else {
                quit(s, tx);
            }
        })
        .child(icon(&art::CLOSE, 16.).color(rgb(MUTED)))
        .pin(None, Some(8.), Some(8.), None);
    let (content, left, right) = screen(s);
    let footer = row()
        .pin(Some(LEFT), None, Some(36.), Some(32.))
        .items_center()
        .children(left)
        .child(el().grow(1.))
        .children(right);
    el().size(SIZE[0], SIZE[1])
        .fill(rgb(CANVAS))
        .color(rgb(PAPER))
        .child(artwork(s))
        .child(
            el().absolute(PANEL - 1., 0.)
                .size(1., SIZE[1])
                .fill(rgb(EDGE)),
        )
        .child(el().absolute(0., 0.).size(SIZE[0], 56.).window_drag())
        .child(lockup)
        .child(col().absolute(LEFT, 84.).w(WIDTH).children(content))
        .child(footer)
        .child(close)
}

/// What a screen says, and its left and right buttons.
fn screen(s: &Setup) -> (Vec<El>, Option<El>, Option<El>) {
    let quiet = |label| Some(button("back", label, Look::Quiet, back));
    let main = |label| Some(button("go", label, Look::Main, go));
    let earlier = s.installed.as_ref().map(|receipt| receipt.version.as_str());
    match &s.screen {
        Screen::Start if s.removing => (
            vec![
                headline(t("Remove Ink?")),
                body(t("Designs you saved to files stay where they are.")),
                option(
                    "keep",
                    s.keep_data,
                    t("Keep drafts, recovered work and settings"),
                    Some(t(
                        "Drafts live inside Ink. Without this, they are deleted for good.",
                    )),
                    |s| s.keep_data = !s.keep_data,
                )
                .mt(24.),
            ],
            quiet(t("Cancel")),
            Some(button("go", t("Remove Ink"), Look::Danger, go)),
        ),
        Screen::Start => {
            let (title, detail) = match earlier {
                None => (
                    "Install Ink",
                    tf(
                        "Version {0}. Installs for your account only, so Windows won’t ask for an administrator.",
                        &[&VERSION],
                    ),
                ),
                Some(VERSION) => (
                    "Reinstall Ink",
                    tf(
                        "Puts back the files of version {0}. Your designs, drafts and settings stay.",
                        &[&VERSION],
                    ),
                ),
                Some(earlier) => (
                    "Update Ink",
                    tf(
                        "Version {0} replaces {1}. Your designs, drafts and settings stay.",
                        &[&VERSION, &earlier],
                    ),
                ),
            };
            let about = t("A native design editor for you and your local agents.");
            (
                vec![headline(t(title)), body(about), note(detail).mt(24.)],
                quiet(t("Options")),
                main(verb(earlier)),
            )
        }
        Screen::Options => (options(s), quiet(t("Back")), main(verb(earlier))),
        Screen::Working => working(s),
        Screen::Done if s.removing => {
            let detail = match &s.leftover {
                Some(message) => message.clone(),
                None => t(if s.keep_data {
                    "Your drafts and settings are still here if you install it again."
                } else {
                    "Designs you saved to files stay where they are."
                })
                .into(),
            };
            let content = vec![headline(t("Ink is removed")), body(detail).max_h(230.)];
            (content, None, main(t("Close")))
        }
        Screen::Done => {
            let mut content = vec![
                headline(t("Ink is ready")),
                body(t("It’s in your Start menu.")),
            ];
            if s.is_new {
                let next = t(
                    "Next is a short setup for your language, colours and agent. You can skip it.",
                );
                content.push(body(next).mt(24.));
            }
            (content, quiet(t("Close")), main(t("Open Ink")))
        }
        Screen::Busy(busy) => (waiting(busy), quiet(t("Cancel")), main(t("Try again"))),
        Screen::Failed(message) => {
            let nothing = s.removing && s.installed.is_none();
            let title = match (s.removing, nothing) {
                (_, true) => "Ink isn’t installed",
                (true, _) => "Ink wasn’t removed",
                (false, _) => "Ink wasn’t installed",
            };
            let detail = body(message.clone()).selectable(true).max_h(230.);
            let content = vec![headline(t(title)), detail];
            if nothing {
                (content, None, main(t("Close")))
            } else {
                (content, quiet(t("Close")), main(t("Try again")))
            }
        }
    }
}

fn verb(earlier: Option<&str>) -> &'static str {
    t(match earlier {
        None => "Install",
        Some(VERSION) => "Reinstall",
        Some(_) => "Update",
    })
}

fn options(s: &Setup) -> Vec<El> {
    let fixed = s.installed.is_some();
    let label = t("Install location");
    let field = TextInput::new(&s.folder)
        .label(label)
        .text_style(TextStyle::new(13., 400.).lh(20.).mono())
        .height(40.)
        .width(None)
        .read_only(fixed)
        .invalid(s.problem.is_some())
        .on_edit(|s: &mut Setup| &mut s.folder)
        .build(&KIT)
        .key("folder");
    let place = row()
        .w_full()
        .gap(8.)
        .mt(6.)
        .child(
            el().grow(1.)
                .min_w(0.)
                .radius(7.)
                .border(1., rgb(INPUT))
                .child(field),
        )
        .children((!fixed).then(|| button("browse", t("Browse…"), Look::Plain, browse).px(14.)));
    let hint = s
        .problem
        .or(fixed.then(|| t("To move Ink, remove it first.")));
    let color = if s.problem.is_some() {
        rgb(ERROR)
    } else {
        rgb(MUTED)
    };
    // The window has no room for this line and a hint.
    let about = hint
        .is_none()
        .then(|| body(t("The defaults suit most people.")));
    let mut content = vec![headline(t("Options"))];
    content.extend(about);
    content.extend([
        text(label)
            .font(style(14., 500.))
            .color(rgb(MUTED))
            .mt(22.)
            .a11y_hidden(),
        place,
        col()
            .mt(if hint.is_some() { 4. } else { 20. })
            .gap(if hint.is_some() { 0. } else { 4. })
            .children(hint.map(|hint| note(hint).color(color).role("status").mb(4.)))
            .child(option(
                "files",
                s.choices.files,
                t("Open .ink files with Ink"),
                None,
                |s| {
                    s.choices.files = !s.choices.files;
                },
            ))
            .child(option(
                "desktop",
                s.choices.desktop,
                t("Add a desktop shortcut"),
                None,
                |s| {
                    s.choices.desktop = !s.choices.desktop;
                },
            ))
            .child(option(
                "path",
                s.choices.path,
                t("Add ink-cli to PATH"),
                Some(t("For scripts and exports from a terminal.")),
                |s| s.choices.path = !s.choices.path,
            )),
    ]);
    content
}

fn working(s: &Setup) -> (Vec<El>, Option<El>, Option<El>) {
    let progress = s.task.as_ref().map(Task::progress).unwrap_or_default();
    let cancelled = s.task.as_ref().is_some_and(Task::is_cancelled);
    if s.removing {
        let content = vec![headline(t("Removing")), body(t("Checking the files"))];
        return (content, None, None);
    }
    let now = if cancelled {
        t("Putting everything back").into()
    } else if progress.file.is_empty() {
        t("Checking the files").into()
    } else {
        tf("Copying {0}", &[&progress.file])
    };
    let share = if progress.total == 0 {
        0.
    } else {
        progress.done as f32 / progress.total as f32
    };
    let percent = format!("{}%", (share * 100.) as u32);
    let bar = Progress::new(Some(share))
        .value_text(percent.clone())
        .height(4.)
        .color(rgb(PAPER))
        .track_color(rgb(TRACK));
    let content = vec![
        headline(t("Installing")),
        body(now).truncate(),
        el().w_full()
            .mt(32.)
            .child(bar.build(&KIT).key("progress").label(t("Installing Ink"))),
        note(percent).mt(10.).a11y_hidden(),
    ];
    let cancel = (!cancelled).then(|| button("back", t("Cancel"), Look::Quiet, back));
    (content, cancel, None)
}

fn waiting(busy: &Busy) -> Vec<El> {
    let (title, advice) = if busy.only_agents() {
        (
            "An agent is connected",
            "Close the app your agent runs in, or end its session, then try again.",
        )
    } else {
        (
            "Ink is still open",
            "Save your work and close Ink, then try again. Agents connected to it will disconnect.",
        )
    };
    let unsaved = busy
        .unsaved
        .iter()
        .map(|name| (name.clone(), t("Has unsaved changes").to_owned()));
    let programs = busy.programs.iter().map(|program| {
        let detail = match &program.parent {
            Some(parent) => tf("Started by {0}", &[parent]),
            None => t("Is running").into(),
        };
        (program.name.clone(), detail)
    });
    let color = rgb(if busy.unsaved.is_empty() { MUTED } else { WARM });
    let mut rows: Vec<_> = if busy.unsaved.is_empty() {
        programs.collect()
    } else {
        unsaved.collect()
    };
    rows.sort();
    rows.dedup();
    let more = rows.len().saturating_sub(LISTED);
    let list = rows.into_iter().take(LISTED).map(|(name, detail)| {
        col()
            .w_full()
            .child(
                text(name)
                    .font(style(15., 600.))
                    .color(rgb(PAPER))
                    .truncate(),
            )
            .child(text(detail).font(style(14., 400.)).color(color).truncate())
    });
    let list = col()
        .w_full()
        .mt(24.)
        .px(16.)
        .py(14.)
        .gap(8.)
        .radius(10.)
        .border(1., rgb(INPUT))
        .fill(rgb(OVERLAY))
        .children(list)
        .children((more > 0).then(|| note(tf("and {0} more", &[&more]))));
    vec![headline(t(title)), body(t(advice)), list]
}

type Scene = (&'static str, fn(&mut Setup));

#[cfg(not(debug_assertions))]
const SCENES: &[Scene] = &[];

/// States to look at with `--snap`, without installing anything.
#[cfg(debug_assertions)]
const SCENES: &[Scene] = &[
    ("options", |s| s.screen = Screen::Options),
    ("problem", |s| {
        s.screen = Screen::Options;
        s.problem = Some(t("This folder has other files in it. Choose an empty one."));
    }),
    ("installing", |s| {
        s.screen = Screen::Working;
        let task = Task::default();
        task.report(|progress| {
            (progress.file, progress.done, progress.total) = ("ink-mcp.exe".into(), 6, 10)
        });
        s.task = Some(task);
    }),
    ("done", |s| s.screen = Screen::Done),
    ("busy", |s| {
        s.screen = Screen::Busy(Busy {
            programs: vec![],
            unsaved: vec!["Player.ink".into()],
        });
    }),
    ("agents", |s| {
        let program = |parent: &str| crate::running::Program {
            name: "ink-mcp.exe".into(),
            parent: Some(parent.into()),
        };
        let programs = ["claude.exe", "codex.exe", "T3 Code.exe", "node.exe"]
            .map(program)
            .into();
        s.screen = Screen::Busy(Busy {
            programs,
            unsaved: vec![],
        });
    }),
    ("failed", |s| {
        s.screen = Screen::Failed(t("The disk is full. Free some space, then try again.").into())
    }),
    ("remove", |s| s.removing = true),
    ("removed", |s| {
        s.removing = true;
        s.screen = Screen::Done;
    }),
];
