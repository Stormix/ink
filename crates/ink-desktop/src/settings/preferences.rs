//! The rows of the settings window, and what each of its sections holds.

use std::sync::{Arc, OnceLock};

use rune::{El, GridTrack, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, SegmentedControl, Select, SelectAppearance, SelectOption, TextInput,
    headless::Slider,
};

use super::{
    Panel, Section, change, close, number, open,
    prefs::{self, Motion, NUDGE, NameStyle, Prefs, SCROLL_SPEED, Theme, Wheel, prefs},
    preview, t, themes,
};
use crate::{
    icons, overlay,
    state::Ink,
    theme::{self, kit, space},
    widgets::mini,
};

/// What every setting starts as.
fn base() -> &'static Prefs {
    static BASE: OnceLock<Prefs> = OnceLock::new();
    BASE.get_or_init(Prefs::default)
}

/// Shows the saved nudge distances in their fields.
pub fn fill_nudges(s: &mut Ink) {
    let prefs = prefs();
    let state = &mut s.ext.settings;
    for (edit, value) in [
        (&mut state.small, prefs.nudge_small),
        (&mut state.large, prefs.nudge_large),
    ] {
        let text = overlay::number(value);
        if edit.text != text {
            edit.replace_text(text);
        }
    }
}

pub fn commit_fields(s: &mut Ink) {
    commit_nudges(s);
    commit_names(s);
}

fn commit_names(s: &mut Ink) {
    let custom = s.ext.settings.custom_names.text.trim();
    if custom != prefs().custom_names {
        change(|p| p.custom_names = custom.to_owned());
        crate::tabs::set_agent_naming(s, prefs().naming());
    }
}

/// Saves typed nudge distances. Text that isn’t a distance goes back to the saved one.
fn commit_nudges(s: &mut Ink) {
    let read = |edit: &TextEdit| {
        number(&edit.text)
            .filter(|value| *value > 0.)
            .map(|value| value.clamp(NUDGE[0], NUDGE[1]))
    };
    let (small, large) = (read(&s.ext.settings.small), read(&s.ext.settings.large));
    change(|p| {
        p.nudge_small = small.unwrap_or(p.nudge_small);
        p.nudge_large = large.unwrap_or(p.nudge_large);
    });
    fill_nudges(s);
}

pub fn set_autosave(s: &mut Ink, on: bool) {
    change(|p| p.autosave = on);
    crate::tabs::set_autosave(s, on);
}

fn set_agent_names(s: &mut Ink, on: bool) {
    change(|p| p.allow_agent_names = on);
    crate::tabs::set_agent_naming(s, prefs().naming());
}

// Rows

pub(super) fn heading(title: &str) -> El {
    let k = &*kit();
    row()
        .pt(16.)
        .pb(6.)
        .child(text(t(title)).font(k.ty.ui_medium).color(k.c.text_base))
}

fn setting_label(title: &str, detail: &str) -> El {
    let k = &*kit();
    let mut words = col()
        .grow(1.)
        .min_w(0.)
        .gap(space::HAIR)
        .child(text(t(title)).font(k.ty.ui).color(k.c.text_base));
    if !detail.is_empty() {
        words = words.child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap());
    }
    words
}

/// Puts one setting back, shown while it differs from its default.
fn reset_button(title: &str, run: impl Fn(&mut Ink) + 'static) -> El {
    mini(
        format!("reset/{title}"),
        &icons::RESET,
        "Reset to default",
        move |s, _| run(s),
    )
}

pub(super) fn reset_of<T: PartialEq + 'static>(
    title: &str,
    get: fn(&Prefs) -> T,
    put: fn(&mut Prefs, T),
) -> Option<El> {
    (get(&prefs()) != get(base()))
        .then(|| reset_button(title, move |_| change(|p| put(p, get(base())))))
}

/// A named setting with its control on the right.
pub(super) fn setting(title: &str, detail: &str, control: El) -> El {
    setting_with_detail(title, t(detail), control)
}

pub(super) fn setting_with_detail(title: &str, detail: &str, control: El) -> El {
    setting_with_reset(title, detail, control, None)
}

fn setting_with_reset(title: &str, detail: &str, control: El, reset: Option<El>) -> El {
    row()
        .key(format!("setting/{title}"))
        .w_full()
        .min_h(38.)
        .py(6.)
        .gap(space::EDGE)
        .items_center()
        .child(setting_label(title, detail))
        .children(reset)
        .child(control.shrink_by(0.))
}

/// A switch on a preference, with the way back to its default.
pub(super) fn switch(
    title: &str,
    detail: &str,
    get: fn(&Prefs) -> bool,
    put: fn(&mut Prefs, bool),
) -> El {
    toggle(
        title,
        detail,
        get(&prefs()),
        move |_, value| change(|p| put(p, value)),
        reset_of(title, get, put),
    )
}

pub(super) fn toggle(
    title: &str,
    detail: &str,
    on: bool,
    set: impl Fn(&mut Ink, bool) + 'static,
    reset: Option<El>,
) -> El {
    let k = &*kit();
    let detail = t(detail);
    let label = row()
        .grid_place(0, 1, 0, 1)
        .min_w(0.)
        .gap(space::EDGE)
        .items_center()
        .child(setting_label(title, detail).a11y_hidden())
        .children(reset);
    crate::widgets::switch(on, t(title))
        .on_toggle(move |s: &mut Ink| set(s, !on))
        .build()
        .key(format!("switch/{title}"))
        .description(detail)
        .grid_columns(&[GridTrack::new(0., 1.), GridTrack::auto()])
        .px(space::ROW)
        .mx(-space::ROW)
        .min_h(38.)
        .py(6.)
        .gap(space::EDGE)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .child(label)
}

/// A labelled text field in a form of its own.
pub(super) fn field(
    value: &TextEdit,
    key: &'static str,
    label: &str,
    hint: &str,
    edit: fn(&mut Ink) -> &mut TextEdit,
    save: fn(&mut Ink, &mut Tx),
) -> El {
    let k = &*kit();
    col()
        .w_full()
        .gap(6.)
        .child(text(t(label)).font(k.ty.ui_medium))
        .child(
            TextInput::new(value)
                .label(t(label))
                .placeholder(hint)
                .width(None)
                .on_edit(edit)
                .on_submit(save)
                .build(k)
                .key(key),
        )
}

/// One of a few named choices.
pub(super) fn choice<T: Copy + PartialEq + 'static>(
    title: &str,
    detail: &str,
    options: &'static [(T, &'static str)],
    get: fn(&Prefs) -> T,
    put: fn(&mut Prefs, T),
) -> El {
    let current = get(&prefs());
    let labels: Vec<&str> = options.iter().map(|(_, label)| t(label)).collect();
    let at = options.iter().position(|(value, _)| *value == current);
    let control = SegmentedControl::new(&labels, at)
        .key(format!("choice/{title}"))
        .label(t(title))
        .on_pick(move |_: &mut Ink, index, _| change(|p| put(p, options[index].0)))
        .build(&kit());
    setting_with_reset(title, t(detail), control, reset_of(title, get, put))
}

/// A button at the end of a row. `glyph` follows its label.
pub(super) fn action(
    key: &str,
    label: &str,
    glyph: Option<&'static rune::Icon>,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    let mut button = Button::new(t(label))
        .variant(ButtonVariant::Neutral)
        .on_press(press);
    if let Some(glyph) = glyph {
        button = button.trailing_with(move |color| icons::icon(glyph, 12.).color(color));
    }
    button.build(&kit()).key(key.to_owned())
}

/// A row that leads to another section.
pub(super) fn jump(title: &str, detail: &str, key: &str, to: Section) -> El {
    let go = move |s: &mut Ink, tx: &mut Tx| open(s, Panel::Settings(to), tx);
    setting(title, detail, action(key, "Show", None, go))
}

// Sections

fn naming_style(s: &Ink, p: &Prefs, popups: &mut Vec<El>) -> El {
    let options = NameStyle::ALL
        .iter()
        .map(|style| SelectOption::new(style.name(), t(style.label())));
    let picker = Select::options("agent-name-style", options)
        .label(t("Naming style"))
        .appearance(SelectAppearance::Field)
        .width(150.)
        .menu_min_width(150.)
        .press_on_return(true)
        .current(Some(p.name_style.name()))
        .open_state(&s.ext.settings.name_style, |s: &mut Ink| {
            &mut s.ext.settings.name_style
        })
        .on_choose(|s: &mut Ink, id, _| {
            if let Some(style) = NameStyle::named(id) {
                change(|p| p.name_style = style);
                crate::tabs::set_agent_naming(s, prefs().naming());
            }
        })
        .build(&theme::menu_kit(), popups);
    let pool = p.name_style.pool(&s.ext.settings.custom_names.text);
    let sample = ink_agent::Naming::new(pool, p.allow_agent_names).examples();
    let reset = (p.name_style != base().name_style).then(|| {
        reset_button("Naming style", |s| {
            change(|p| p.name_style = base().name_style);
            crate::tabs::set_agent_naming(s, prefs().naming());
        })
    });
    setting_with_reset("Naming style", &sample, picker, reset)
}

fn custom_names(s: &Ink) -> El {
    let input = TextInput::new(&s.ext.settings.custom_names)
        .label(t("Custom names"))
        .placeholder(t("Milo, Ada, Felix"))
        .width(None)
        .on_edit(|s: &mut Ink| &mut s.ext.settings.custom_names)
        .on_submit(|s: &mut Ink, _| commit_names(s))
        .on_blur(|s: &mut Ink, _| commit_names(s))
        .build(&kit())
        .key("agent-custom-names");
    col()
        .w_full()
        .gap(6.)
        .py(6.)
        .child(setting_label(
            "Custom names",
            t("Separate names with commas. Leave blank to use client names."),
        ))
        .child(input)
}

fn nudge(
    title: &str,
    edit: &TextEdit,
    pick: fn(&mut super::State) -> &mut TextEdit,
    get: fn(&Prefs) -> f32,
    put: fn(&mut Prefs, f32),
) -> El {
    let input = TextInput::new(edit)
        .label(t(title))
        .width(None)
        .on_edit(move |s: &mut Ink| pick(&mut s.ext.settings))
        .on_submit(|s: &mut Ink, _| commit_nudges(s))
        .on_blur(|s: &mut Ink, _| commit_nudges(s))
        .build(&kit())
        .key(format!("nudge/{title}"));
    let reset = (get(&prefs()) != get(base())).then(|| {
        reset_button(title, move |s| {
            change(|p| put(p, get(base())));
            fill_nudges(s);
        })
    });
    setting_with_reset(title, "", el().w(84.).child(input), reset)
}

fn scroll_speed(p: &Prefs) -> El {
    let k = &*kit();
    let percent = format!("{:.0}%", p.scroll_speed * 100.);
    let slider = crate::widgets::slider(
        Slider::new("scroll-speed", p.scroll_speed)
            .range(SCROLL_SPEED[0]..=SCROLL_SPEED[1])
            .step(0.05)
            .label(t("Scroll speed"))
            .value_text(percent.clone())
            .on_change(|_: &mut Ink, value, done| {
                let set = |p: &mut Prefs| p.scroll_speed = value;
                if done { change(set) } else { preview(set) }
            }),
    )
    .w(150.);
    let control = row()
        .key("scroll-speed-control")
        .gap(space::ROW)
        .items_center()
        .child(
            text(percent)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .child(slider);
    let reset = reset_of(
        "Scroll speed",
        |p| p.scroll_speed,
        |p, v| p.scroll_speed = v,
    );
    setting_with_reset("Scroll speed", "", control, reset)
}

/// One thing in a section. A `title` lets the search field find it.
pub(super) struct Row {
    pub title: &'static str,
    /// What else finds it, besides its title and its section.
    pub words: &'static str,
    pub el: El,
}

fn plain(el: El) -> Row {
    Row {
        title: "",
        words: "",
        el,
    }
}

fn found(title: &'static str, words: &'static str, build: impl FnOnce(&'static str) -> El) -> Row {
    Row {
        title,
        words,
        el: build(title),
    }
}

fn appearance(s: &Ink) -> Vec<Row> {
    let mut rows = vec![
        found("Theme", "dark light system mode", |title| {
            choice(
                title,
                "",
                &[
                    (Theme::System, "System"),
                    (Theme::Light, "Light"),
                    (Theme::Dark, "Dark"),
                ],
                |p| p.theme,
                |p, theme| p.theme = theme,
            )
        }),
        found("Motion", "animation reduced", |title| {
            choice(
                title,
                "",
                &[
                    (Motion::System, "System"),
                    (Motion::Reduced, "Reduced"),
                    (Motion::Full, "Full"),
                ],
                |p| p.motion,
                |p, motion| p.motion = motion,
            )
        }),
    ];
    rows.extend(themes::rows(s).into_iter().map(plain));
    rows.push(plain(heading("Panels")));
    rows.push(found("Compact inspector", "position size fill", |title| {
        switch(
            title,
            "Show only position, size and fill.",
            |p| p.compact,
            |p, on| p.compact = on,
        )
    }));
    rows.push(found(
        "Panel sizes",
        "width layers inspector browser chat",
        |title| {
            let reset = action("panels/reset", "Reset", None, |_, _| {
                change(|p| {
                    p.layers_width = base().layers_width;
                    p.inspector_width = base().inspector_width;
                    p.browser_width = base().browser_width;
                    p.chat_height = base().chat_height;
                });
            });
            setting(title, "", reset)
        },
    ));
    rows.push(found("Wide colour", "display p3 color gamut", |title| {
        switch(
            title,
            "Show Display P3 layers in P3 on screens that support it. Translucent edges and shadows look slightly different. Restart Ink to apply.",
            |p| p.wide_colour,
            |p, on| p.wide_colour = on,
        )
    }));
    rows
}

fn canvas(s: &Ink) -> Vec<Row> {
    let p = prefs();
    let state = &s.ext.settings;
    vec![
        plain(heading("Scrolling").pt(4.)),
        found("Mouse wheel", "scroll pan zoom", |title| {
            choice(
                title,
                "Ctrl and the wheel always zoom.",
                &[(Wheel::Pan, "Pans"), (Wheel::Zoom, "Zooms")],
                |p| p.wheel,
                |p, wheel| p.wheel = wheel,
            )
        }),
        found("Scrolling up", "zoom direction reverse pinch", |title| {
            choice(
                title,
                "Also applies to touchpad pinch gestures.",
                &[(false, "Zooms in"), (true, "Zooms out")],
                |p| p.reverse_zoom,
                |p, on| p.reverse_zoom = on,
            )
        }),
        found("Scroll speed", "wheel", |_| scroll_speed(&p)),
        found("Momentum", "smooth inertia glide coast", |title| {
            switch(
                title,
                "The canvas eases to a stop. Off when motion is reduced.",
                |p| p.momentum,
                |p, on| p.momentum = on,
            )
        }),
        plain(heading("Snapping")),
        found("Snap to layers", "guides align", |title| {
            switch(title, "", |p| p.snap_layers, |p, on| p.snap_layers = on)
        }),
        found("Snap to whole pixels", "round", |title| {
            switch(title, "", |p| p.snap_pixels, |p, on| p.snap_pixels = on)
        }),
        found("Pixel grid", "zoom lines", |title| {
            switch(
                title,
                "Shown when zoomed in far enough.",
                |p| p.pixel_grid,
                |p, on| p.pixel_grid = on,
            )
        }),
        found("Rulers on sheets", "canvas measurements", |title| {
            switch(
                title,
                "Show rulers on the selected sheet.",
                |p| p.rulers,
                |p, on| p.rulers = on,
            )
        }),
        plain(heading("Nudge")),
        found("Arrow keys", "nudge distance move", |title| {
            nudge(
                title,
                &state.small,
                |s| &mut s.small,
                |p| p.nudge_small,
                |p, v| p.nudge_small = v,
            )
        }),
        found("Shift and arrow keys", "nudge distance move", |title| {
            nudge(
                title,
                &state.large,
                |s| &mut s.large,
                |p| p.nudge_large,
                |p, v| p.nudge_large = v,
            )
        }),
    ]
}

fn files() -> Vec<Row> {
    let p = prefs();
    let autosave = (p.autosave != base().autosave).then(|| {
        reset_button("Save changes automatically", |s| {
            set_autosave(s, base().autosave)
        })
    });
    vec![
        found("Save changes automatically", "autosave", |title| {
            toggle(
                title,
                "For designs that already have a file. Recovery copies are kept either way.",
                p.autosave,
                set_autosave,
                autosave,
            )
        }),
        found("Download fonts for imports", "google missing typeface", |title| {
            switch(
                title,
                "When an import uses open fonts this computer lacks, Ink gets them from Google Fonts.",
                |p| p.download_fonts,
                |p, on| p.download_fonts = on,
            )
        }),
    ]
}

fn agents(s: &Ink, popups: &mut Vec<El>) -> Vec<Row> {
    let p = prefs();
    let names = (p.allow_agent_names != base().allow_agent_names).then(|| {
        reset_button("Let agents choose their own names", |s| {
            set_agent_names(s, base().allow_agent_names)
        })
    });
    let mut rows = vec![
        plain(super::providers::list(s).key("providers/list")),
        plain(heading("Chat")),
        found("Open pasted links", "browser url paste", |title| {
            switch(
                title,
                "A link pasted into chat opens in the browser, and a picture of the page is added to your message.",
                |p| p.open_links,
                |p, on| p.open_links = on,
            )
        }),
        plain(heading("Names")),
        found("Naming style", "agent names", |_| {
            naming_style(s, &p, popups)
        }),
    ];
    if p.name_style == NameStyle::Custom {
        rows.push(plain(custom_names(s)));
    }
    rows.extend([
        found("Let agents choose their own names", "rename", |title| {
            toggle(title, "", p.allow_agent_names, set_agent_names, names)
        }),
        found("Show client names", "claude codex cursor", |title| {
            switch(
                title,
                "Show the client below each name in the Agents menu.",
                |p| p.show_client,
                |p, on| p.show_client = on,
            )
        }),
        plain(heading("Access")),
        found("Connect a coding tool", "mcp claude codex cursor opencode", |title| {
            setting(
                title,
                "Add Ink to Claude Code, Codex, Cursor or another MCP client.",
                action("agents/connect", "Show", None, |s, tx| {
                    open(s, Panel::Connect, tx)
                }),
            )
        }),
        found("Agent permissions", "access review edit folders", |title| {
            setting(
                title,
                "Choose which agents can edit, and what they can reach.",
                action("agents/permissions", "Show", None, |s, _| {
                    close(s);
                    crate::extensions::open_extensions(s);
                }),
            )
        }),
    ]);
    rows
}

/// What a section shows, top to bottom.
pub(super) fn rows(s: &Ink, section: Section, popups: &mut Vec<El>) -> Vec<Row> {
    let all = |rows: Vec<El>| rows.into_iter().map(plain).collect();
    match section {
        Section::Appearance => appearance(s),
        Section::Canvas => canvas(s),
        Section::Files => files(),
        Section::Agents => agents(s, popups),
        Section::Voice => all(vec![super::voice::list(s, popups)]),
        Section::Shortcuts => all(super::shortcuts::rows(s)),
        Section::Updates => all(super::about::updates(s)),
        Section::News => all(super::about::news()),
        Section::About => all(super::about::rows()),
    }
}

/// What the search field finds besides single settings, and where each leads.
const PLACES: [(Section, &str, &str, &str); 7] = [
    (
        Section::Appearance,
        "Other colors",
        "Ink Dark, Ink Light, Blume Soft, Ink Classic and imported T3 themes.",
        "color colour themes palette import json dark light",
    ),
    (
        Section::Agents,
        "Chat providers",
        "The programs Ink sends chat messages to.",
        "claude codex acp opencode t3 model",
    ),
    (
        Section::Voice,
        "Voice input",
        "Microphone, shortcut, cleanup and the dictionary.",
        "dictation speech dictate words model",
    ),
    (
        Section::Shortcuts,
        "Keyboard shortcuts",
        "Every command and gesture with its keys.",
        "keys bindings hotkeys",
    ),
    (
        Section::Updates,
        "Updates",
        "This version, and whether Ink looks for new ones.",
        "version upgrade release install check",
    ),
    (
        Section::News,
        "What’s new",
        "Release notes for every version in this build.",
        "changelog changes release notes",
    ),
    (
        Section::About,
        "About Ink",
        "Version, website, source code and licences.",
        "version license notices report problem bug github",
    ),
];

/// The settings that match what was typed, section by section.
pub(super) fn search(s: &Ink, query: &str, popups: &mut Vec<El>) -> (usize, Vec<El>) {
    let fold = rune_kit::search::Fold::default();
    let words: Vec<&str> = query.split_whitespace().collect();
    let matches = |places: &[&str]| {
        words
            .iter()
            .all(|word| places.iter().any(|place| fold.contains(place, word)))
    };
    let (mut count, mut out) = (0, Vec::new());
    for section in Section::all() {
        let name = t(section.title());
        let mut hits: Vec<El> = Vec::new();
        if matches!(
            section,
            Section::Appearance | Section::Canvas | Section::Files | Section::Agents
        ) {
            let rows = rows(s, section, popups).into_iter();
            hits.extend(rows.filter_map(|row| {
                let places = [t(row.title), row.title, row.words, name];
                (!row.title.is_empty() && matches(&places)).then_some(row.el)
            }));
        }
        for (of, title, detail, more) in PLACES {
            if of == section && matches(&[t(title), title, more, name]) {
                let key = format!("settings/found/{}", section.id());
                hits.push(jump(title, detail, &key, section));
            }
        }
        if !hits.is_empty() {
            count += hits.len();
            out.push(heading(section.title()));
            out.extend(hits);
        }
    }
    (count, out)
}

// Defaults

/// Copies the settings a section owns from `from`.
fn restore(section: Section, p: &mut Prefs, from: &Prefs) {
    match section {
        Section::Appearance => {
            p.theme = from.theme;
            p.motion = from.motion;
            p.compact = from.compact;
            p.wide_colour = from.wide_colour;
            Arc::make_mut(&mut p.colours).looks = from.colours.looks.clone();
        }
        Section::Canvas => {
            p.wheel = from.wheel;
            p.reverse_zoom = from.reverse_zoom;
            p.scroll_speed = from.scroll_speed;
            p.momentum = from.momentum;
            p.snap_layers = from.snap_layers;
            p.snap_pixels = from.snap_pixels;
            p.pixel_grid = from.pixel_grid;
            p.rulers = from.rulers;
            p.nudge_small = from.nudge_small;
            p.nudge_large = from.nudge_large;
        }
        Section::Files => {
            p.autosave = from.autosave;
            p.download_fonts = from.download_fonts;
        }
        Section::Agents => {
            p.open_links = from.open_links;
            p.name_style = from.name_style;
            p.allow_agent_names = from.allow_agent_names;
            p.show_client = from.show_client;
        }
        Section::Voice
        | Section::Shortcuts
        | Section::Updates
        | Section::News
        | Section::About => {}
    }
}

/// Whether any setting of a section differs from its default.
pub(super) fn is_changed(section: Section) -> bool {
    let now = prefs();
    let mut reset = (*now).clone();
    restore(section, &mut reset, base());
    reset != *now
}

pub(super) fn reset(s: &mut Ink, section: Section) {
    change(|p| restore(section, p, base()));
    theme::apply(&prefs().colours.looks);
    crate::tabs::set_autosave(s, prefs().autosave);
    crate::tabs::set_agent_naming(s, prefs().naming());
    fill_nudges(s);
}

/// Preferences that couldn’t be written, said above the rows.
pub(super) fn failure() -> Option<El> {
    let k = &*kit();
    prefs::failure().map(|error| {
        text(super::tf("Settings couldn’t be saved: {0}", &[&error]))
            .font(k.ty.ui)
            .color(k.c.danger.fg)
            .wrap()
            .pb(space::ROW)
    })
}
