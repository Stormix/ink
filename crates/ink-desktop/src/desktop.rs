pub mod appearance;
mod blender;
pub mod brand;
pub mod browser;
pub mod canvas;
pub mod canvas_tools;
pub mod chat;
pub mod chrome;
pub mod compare;
mod crash;
pub mod design;
mod design_files;
pub mod edit;
pub mod exports;
pub mod extensions;
pub mod figma_sync;
pub mod files;
pub mod geometry;
pub mod icons;
pub mod inspector;
pub mod interchange;
pub mod keys;
pub mod layers;
pub mod link;
pub mod motion;
pub mod onboarding;
pub mod overlay;
pub mod paste_html;
pub mod path;
pub mod prototype;
pub mod render;
pub mod requests;
pub mod scripts;
pub mod settings;
pub mod shapes;
pub mod slides;
pub mod snap;
pub mod state;
pub mod tabs;
pub mod tabs_home;
pub mod tabs_pages;
pub mod theme;
pub mod typography;
pub mod updates;
pub mod video;
pub mod voice;
pub mod wet;
pub mod widgets;

use std::{path::PathBuf, process::exit, time::Duration};

use ink_owner::Library;
use rune::{App, AppSpec, CloseResponse, Titlebar, Tx};

use state::Ink;

const USAGE: &str = "Usage: ink [FILE]... [--pipe NAME] [--demo] [--setup]

  FILE         Open or create an .ink file, or import .fig, .svg or Pen schema JSON
  --pipe NAME  Name agents use to find this window (default: ink)
  --demo       Start with a sample document
  --design-tokens INPUT OUTPUT  Resolve desktop theme tokens to Ink variables, then exit
  --design-sync check|sync|init|link DIR [FILE]  Check, sync or link the Ink UI library
  --setup      Start with the first-run setup
  --version    Print the version and exit";

struct Options {
    files: Vec<PathBuf>,
    pipe: String,
    demo: bool,
    dev_session: bool,
    setup: bool,
    /// Flags for Rune's own tooling, such as `--snap`.
    rune: Vec<String>,
}

fn options() -> Result<Options, String> {
    let mut out = Options {
        files: vec![],
        pipe: "ink".into(),
        demo: false,
        dev_session: false,
        setup: false,
        rune: vec![],
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                exit(0);
            }
            "-V" | "--version" => {
                println!("Ink {}", brand::version());
                exit(0);
            }
            "--pipe" => out.pipe = args.next().ok_or("--pipe needs a name")?,
            "--demo" => out.demo = true,
            "--dev-session" if cfg!(debug_assertions) => out.dev_session = true,
            // Leaves a crash report behind, to see what Ink says about it the next time.
            "--crash" if cfg!(debug_assertions) => panic!("Ink was asked to crash"),
            "--setup" => out.setup = true,
            // Everything after `--` belongs to Rune.
            "--" => out.rune.extend(args.by_ref()),
            flag if flag.starts_with('-') => return Err(format!("Unknown option {flag}")),
            file => out.files.push(file.into()),
        }
    }
    Ok(out)
}

fn setup(s: &mut Ink, waker: rune::Waker) {
    s.link.connect(waker);
}

fn run(view: fn(&Ink, &mut rune::Cx<Ink>) -> rune::El, setup: fn(&mut Ink, rune::Waker)) {
    crash::install();
    if std::env::args_os()
        .nth(1)
        .is_some_and(|flag| flag == "--design-sync")
    {
        if let Err(error) = design_files::command(std::env::args_os().skip(2)) {
            eprintln!("{error:#}");
            exit(2);
        }
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|flag| flag == "--design-tokens")
    {
        if let Err(error) = theme::export_variables(std::env::args_os().skip(2)) {
            eprintln!("{error:#}");
            exit(2);
        }
        return;
    }
    #[cfg(target_os = "macos")]
    updates::macos::apply_if_asked();
    let options = options().unwrap_or_else(|error| {
        eprintln!("{error}\n\n{USAGE}");
        exit(2);
    });
    // Started plainly by someone who has never used Ink, rather than by a file or a script.
    let plain = std::env::args().len() == 1;
    let show_setup = options.setup || (plain && onboarding::is_first_run());
    settings::load();
    // The icon `build.rs` puts in the executable.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    let library = Library::open_default().map_err(|error| format!("{error:#}"));
    // A window with options is for a script or a trial, and those shouldn’t go online.
    let checks = std::env::args().skip(1).all(|arg| !arg.starts_with('-'));
    let (pipe, files, demo) = (options.pipe, options.files, options.demo);
    let dev_title = options
        .dev_session
        .then(|| std::env::var("INK_DEV_TITLE").ok())
        .flatten()
        .filter(|title| !title.is_empty());
    // AppSpec::fonts would replace Rune's built-in Inter fallback.
    for (_, bytes) in ink_scene::text::Fonts::BUNDLED {
        rune::text::add_static_font(bytes);
    }
    let spec = AppSpec {
        families: ("Geist, Inter", "Geist Mono, Inter"),
        min_size: Some((760., 480.)),
        setup: Some(setup),
        poll: Some(state::poll),
        on_key: Some(tabs::key),
        ..AppSpec::new(
            dev_title.clone().unwrap_or_else(|| "Ink".into()),
            (1280., 820.),
            || unreachable!("main supplies the state"),
            view,
        )
    };
    let app = App::new_with(spec, move || {
        let mut ink = Ink::new(library, pipe).expect("an empty document is valid");
        settings::apply(&mut ink);
        if demo {
            onboarding::add_sample(&mut ink);
        }
        if show_setup {
            onboarding::begin(&mut ink);
        }
        if checks {
            updates::start(&mut ink);
        }
        if checks || figma_sync::has_own_port() {
            figma_sync::resume(&mut ink);
        }
        blender::start(&mut ink);
        if options.dev_session {
            ink.tabs.dev_title = dev_title;
            tabs::dev::start(&mut ink);
        } else {
            tabs_home::refresh(&mut ink);
        }
        if !files.is_empty() {
            ink.ext.brand.launch = brand::Launch::Opening;
        }
        for path in files {
            files::open_or_create(&mut ink, path);
        }
        ink
    })
    .args(options.rune)
    .app_id("dev.ink.editor")
    .titlebar(Titlebar::new(chrome::TITLEBAR))
    .wide_color(appearance::is_wide_window())
    .on_edr_headroom(|s: &mut Ink, headroom, _| {
        let changed = appearance::set_room(headroom);
        if changed && s.renderer.active() {
            // Tiles only come with their light where the screen has room for it.
            s.renderer = render::Renderer::new(s.link.clone());
        }
        changed
    })
    .settle_ready(Duration::from_secs(10), |s: &Ink| {
        extensions::history::preview::ready(s) && s.is_drawn()
    })
    .on_key_capture(extensions::capture)
    .on_key_up_capture(|s: &mut Ink, e, tx| {
        extensions::history::preview::active(s) || keys::up(s, e, tx)
    })
    .on_modifiers(|s: &mut Ink, mods, tx| {
        if !extensions::history::preview::active(s) {
            crate::settings::shortcut_modifiers(s, mods);
            canvas::modifiers(s, mods, tx);
        }
    })
    .on_open_files(|s: &mut Ink, paths, _| {
        onboarding::close(s);
        for path in paths {
            files::open_path(s, path.clone());
        }
    })
    .on_close_request(|s: &mut Ink, _: &mut Tx| {
        if extensions::history::preview::busy(s) {
            return CloseResponse::Defer;
        }
        extensions::history::preview::dismiss(s);
        if tabs::can_close_immediately(s) {
            return CloseResponse::Close;
        }
        tabs::quit(s);
        CloseResponse::Defer
    })
    .on_close(|s: &mut Ink, _: &mut Tx| {
        settings::flush();
        updates::hand_over(s);
    });

    let app = if frame_timings() {
        app.on_frame_encoded(|frame| {
            if let (Some(update), Some(encode)) = (frame.update_ms(), frame.encode_ms()) {
                eprintln!(
                    "ink frame {}  update {update:.2} ms  encode {encode:.2} ms",
                    frame.seq()
                );
            }
        })
    } else {
        app
    };
    #[cfg(windows)]
    let app = {
        let mut handle = Some(app.handle());
        app.on_ready(move |_| {
            if let Some(handle) = handle.take() {
                brand::tray::start(handle);
            }
        })
    };
    app.run();
}

fn frame_timings() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("INK_FRAME_TIMINGS").as_deref() == Ok("1"))
}
