//! The preferences window.

use rune::{El, GridTrack, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Dialog, SegmentedControl, Select, SelectAppearance, SelectOption,
    Slider, Switch, TextInput,
};

use super::{
    change, close, number, open,
    prefs::{self, Motion, NUDGE, NameStyle, Prefs, SCROLL_SPEED, Theme, Wheel, prefs},
    preview, t,
};
use crate::{overlay, state::Ink, theme::kit};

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
        .build(&crate::theme::menu_kit(), popups);
    let pool = p.name_style.pool(&s.ext.settings.custom_names.text);
    let sample = ink_agent::Naming::new(pool, p.allow_agent_names).examples();
    setting_with_detail("Naming style", &sample, picker)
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
            "Separate names with commas. Leave blank to use client names.",
        ))
        .child(input)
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

pub(super) fn heading(title: &str) -> El {
    let k = &*kit();
    row()
        .pt(16.)
        .pb(6.)
        .child(text(t(title)).font(k.ty.ui_medium).color(k.c.text_base))
}

/// A named setting with its control on the right.
pub(super) fn setting(title: &str, detail: &str, control: El) -> El {
    setting_with_detail(title, t(detail), control)
}

fn setting_label(title: &str, detail: &str) -> El {
    let k = &*kit();
    let mut words = col()
        .grow(1.)
        .min_w(0.)
        .gap(2.)
        .child(text(t(title)).font(k.ty.ui).color(k.c.text_base));
    if !detail.is_empty() {
        words = words.child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap());
    }
    words
}

pub(super) fn setting_with_detail(title: &str, detail: &str, control: El) -> El {
    row()
        .key(format!("setting/{title}"))
        .w_full()
        .min_h(38.)
        .py(6.)
        .gap(16.)
        .items_center()
        .child(setting_label(title, detail))
        .child(control.shrink_by(0.))
}

pub(super) fn switch(title: &str, detail: &str, on: bool, set: fn(&mut Prefs, bool)) -> El {
    toggle(title, detail, on, move |_, value| change(|p| set(p, value)))
}

pub(super) fn toggle(
    title: &str,
    detail: &str,
    on: bool,
    set: impl Fn(&mut Ink, bool) + 'static,
) -> El {
    let k = &*kit();
    let detail = t(detail);
    let label = setting_label(title, detail)
        .grid_place(0, 1, 0, 1)
        .a11y_hidden();
    Switch::new(on)
        .key(format!("switch/{title}"))
        .label(t(title))
        .hide_label()
        .on_toggle(move |s: &mut Ink| set(s, !on))
        .build(k)
        .description(detail)
        .grid_columns(&[GridTrack::new(0., 1.), GridTrack::auto()])
        .px(8.)
        .mx(-8.)
        .min_h(38.)
        .py(6.)
        .gap(16.)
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
    current: T,
    set: fn(&mut Prefs, T),
) -> El {
    let labels: Vec<&str> = options.iter().map(|(_, label)| t(label)).collect();
    let at = options.iter().position(|(value, _)| *value == current);
    let control = SegmentedControl::new(&labels, at)
        .key(format!("choice/{title}"))
        .label(t(title))
        .on_pick(move |_: &mut Ink, index, _| change(|p| set(p, options[index].0)))
        .build(&kit());
    setting(title, detail, control)
}

fn nudge(title: &str, edit: &TextEdit, pick: fn(&mut super::State) -> &mut TextEdit) -> El {
    let input = TextInput::new(edit)
        .label(t(title))
        .width(None)
        .on_edit(move |s: &mut Ink| pick(&mut s.ext.settings))
        .on_submit(|s: &mut Ink, _| commit_nudges(s))
        .on_blur(|s: &mut Ink, _| commit_nudges(s))
        .build(&kit())
        .key(format!("nudge/{title}"));
    setting(title, "", el().w(84.).child(input))
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let p = prefs();
    let state = &s.ext.settings;
    let speed = Slider::new("scroll-speed", p.scroll_speed)
        .range(SCROLL_SPEED[0]..=SCROLL_SPEED[1])
        .step(0.05)
        .label(t("Scroll speed"))
        .hide_label()
        .value_text(format!("{:.0}%", p.scroll_speed * 100.))
        .width(150.)
        .on_change(|_: &mut Ink, value, done| {
            let set = |p: &mut Prefs| p.scroll_speed = value;
            if done { change(set) } else { preview(set) }
        })
        .build(k);
    let link = |title: &str, action: fn(&mut Ink, &mut Tx)| {
        Button::new(t(title))
            .variant(ButtonVariant::Neutral)
            .on_press(action)
            .build(k)
    };

    let mut popups = Vec::new();
    let mut body = col()
        .w_full()
        .px(16.)
        .pb(16.)
        .children(prefs::failure().map(|error| {
            text(super::tf("Preferences couldn’t be saved: {0}", &[&error]))
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
        }))
        .child(heading("Appearance").pt(2.))
        .child(choice(
            "Theme",
            "",
            &[
                (Theme::System, "System"),
                (Theme::Light, "Light"),
                (Theme::Dark, "Dark"),
            ],
            p.theme,
            |p, theme| p.theme = theme,
        ))
        .child(setting_with_detail(
            "Colour themes",
            super::themes::current(&p.colours),
            link("Choose or import…", |s, tx| {
                open(s, super::Panel::Themes, tx)
            })
            .key("colours/open"),
        ))
        .child(choice(
            "Motion",
            "",
            &[
                (Motion::System, "System"),
                (Motion::Reduced, "Reduced"),
                (Motion::Full, "Full"),
            ],
            p.motion,
            |p, motion| p.motion = motion,
        ))
        .child(switch(
            "Compact inspector",
            "Show only position, size and fill.",
            p.compact,
            |p, on| p.compact = on,
        ))
        .child(switch(
            "Open pasted links",
            "A link pasted into chat opens in the browser, and a picture of the page is added to your message.",
            p.open_links,
            |p, on| p.open_links = on,
        ))
        .child(heading("Canvas"))
        .child(choice(
            "Mouse wheel",
            "Ctrl and the wheel always zoom.",
            &[(Wheel::Pan, "Pans"), (Wheel::Zoom, "Zooms")],
            p.wheel,
            |p, wheel| p.wheel = wheel,
        ))
        .child(choice(
            "Scrolling up",
            "Also applies to touchpad pinch gestures.",
            &[(false, "Zooms in"), (true, "Zooms out")],
            p.reverse_zoom,
            |p, on| p.reverse_zoom = on,
        ))
        .child(setting("Scroll speed", "", speed))
        .child(switch(
            "Momentum",
            "The canvas eases to a stop. Off when motion is reduced.",
            p.momentum,
            |p, on| p.momentum = on,
        ))
        .child(switch("Snap to layers", "", p.snap_layers, |p, on| {
            p.snap_layers = on
        }))
        .child(switch(
            "Snap to whole pixels",
            "",
            p.snap_pixels,
            |p, on| p.snap_pixels = on,
        ))
        .child(switch(
            "Pixel grid",
            "Shown when zoomed in far enough.",
            p.pixel_grid,
            |p, on| p.pixel_grid = on,
        ))
        .child(switch(
            "Wide colour",
            "Show Display P3 layers in P3 on screens that support it. Translucent edges and shadows look slightly different. Restart Ink to apply.",
            p.wide_colour,
            |p, on| p.wide_colour = on,
        ))
        .child(heading("Nudge"))
        .child(nudge("Arrow keys", &state.small, |s| &mut s.small))
        .child(nudge("Shift and arrow keys", &state.large, |s| {
            &mut s.large
        }))
        .child(heading("Files"))
        .child(toggle(
            "Save changes automatically",
            "For designs that already have a file. Recovery copies are kept either way.",
            p.autosave,
            set_autosave,
        ))
        .child(heading("Agents"))
        .child(setting(
            "Chat providers",
            "Send messages from Ink using a local agent.",
            link("Manage…", |s, tx| open(s, super::Panel::Providers, tx)).key("providers/manage"),
        ))
        .child(setting(
            "Voice input",
            "Dictate chat messages.",
            link("Open", |s, tx| open(s, super::Panel::Voice, tx)).key("voice/open-settings"),
        ))
        .child(naming_style(s, &p, &mut popups))
        .children((p.name_style == NameStyle::Custom).then(|| custom_names(s)))
        .child(toggle(
            "Let agents choose their own names",
            "",
            p.allow_agent_names,
            |s, on| {
                change(|p| p.allow_agent_names = on);
                crate::tabs::set_agent_naming(s, prefs().naming());
            },
        ))
        .child(switch(
            "Show client names",
            "Show the client below each name in the Agents menu.",
            p.show_client,
            |p, on| p.show_client = on,
        ))
        .child(setting(
            "Agent permissions",
            "",
            link("Open", |s, _| {
                close(s);
                crate::extensions::open_extensions(s);
            }),
        ))
        .child(heading("More"));
    if crate::updates::ready().is_ok() {
        body = body.child(switch(
            "Look for new versions",
            "Asks GitHub once a day. Nothing is installed until you say so.",
            p.check_updates,
            |p, on| p.check_updates = on,
        ));
    }
    body = body
        .child(setting(
            "Keyboard shortcuts",
            "",
            link("Show", |s, tx| open(s, super::Panel::Shortcuts, tx)),
        ))
        .child(setting(
            "Panel sizes",
            "",
            link("Reset", |_, _| {
                let base = Prefs::default();
                change(|p| {
                    p.layers_width = base.layers_width;
                    p.inspector_width = base.inspector_width;
                    p.browser_width = base.browser_width;
                    p.chat_height = base.chat_height;
                });
            }),
        ));
    let height = (s.view.size[1] - 80.).clamp(320., 620.);
    Dialog::new("preferences", t("Preferences"))
        .open(true)
        .width(520.)
        .height(height)
        .body_scrollable(true)
        .child(body)
        .on_close(close)
        .build(k, layer);
    layer.extend(popups);
}
