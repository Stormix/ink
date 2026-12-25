//! The preferences window.

use rune::{El, GridTrack, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Dialog, RadioGroup, RadioItem, SegmentedControl, Slider, Switch,
    TextInput,
};

use super::{
    change, choose_language, close, i18n, number, open,
    prefs::{self, Motion, NUDGE, Prefs, SCROLL_SPEED, Theme, Wheel, prefs},
    preview, t,
};
use crate::{overlay, state::Ink, theme::kit};

/// Loads what the window needs from disk and fills its number fields.
pub fn opened(s: &mut Ink) {
    fill_nudges(s);
    s.link.run(i18n::added, |s, languages, _| {
        s.ext.settings.languages = languages;
    });
}

fn fill_nudges(s: &mut Ink) {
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

/// Saves typed nudge distances. Text that isn’t a distance goes back to the saved one.
pub fn commit_nudges(s: &mut Ink) {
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

fn heading(title: &str) -> El {
    let k = &*kit();
    row()
        .pt(18.)
        .pb(6.)
        .child(text(t(title)).font(k.ty.ui_medium).color(k.c.text_base))
}

/// A named setting with its control on the right.
fn setting(title: &str, detail: &str, control: El) -> El {
    setting_with_detail(title, t(detail), control)
}

fn setting_label(title: &str, detail: &str) -> El {
    let k = &*kit();
    let mut words = col()
        .grow(1.)
        .min_w(0.)
        .gap(1.)
        .child(text(t(title)).font(k.ty.ui).color(k.c.text_base));
    if !detail.is_empty() {
        words = words.child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap());
    }
    words
}

fn setting_with_detail(title: &str, detail: &str, control: El) -> El {
    row()
        .key(format!("setting/{title}"))
        .w_full()
        .min_h(34.)
        .py(5.)
        .gap(20.)
        .items_center()
        .child(setting_label(title, detail))
        .child(control.shrink_by(0.))
}

fn switch(title: &str, detail: &str, on: bool, set: fn(&mut Prefs, bool)) -> El {
    toggle(title, detail, on, move |_, value| change(|p| set(p, value)))
}

fn toggle(title: &str, detail: &str, on: bool, set: impl Fn(&mut Ink, bool) + 'static) -> El {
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
        .min_h(34.)
        .py(5.)
        .gap(20.)
        .items_center()
        .radius(k.radius.sm)
        .hover(k.c.hover)
        .child(label)
}

/// One of a few named choices.
fn choice<T: Copy + PartialEq + 'static>(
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

fn languages(s: &Ink, prefs: &Prefs) -> El {
    let k = &*kit();
    let mut group = RadioGroup::new()
        .key("languages")
        .label(t("Language"))
        .hide_label();
    let built_in = [
        ("system", t("Same as Windows")),
        ("en", "English"),
        ("fr", "Français"),
    ];
    let added = s.ext.settings.languages.iter();
    let added = added.map(|(tag, name)| (tag.as_str(), name.as_str()));
    for (tag, name) in built_in.into_iter().chain(added) {
        let choice = tag.to_owned();
        group = group.item(
            RadioItem::new(name, prefs.language == tag)
                .key(format!("language/{tag}"))
                .on_select(move |s: &mut Ink| choose_language(s, &choice)),
        );
    }
    let add = Button::new(t("Add a translation…"))
        .variant(ButtonVariant::Neutral)
        .on_press(add_translation)
        .build(k);
    col()
        .w_full()
        .gap(10.)
        .child(group.build(k))
        .child(row().child(add))
        .child(
            text(t(
                "Copy template.json to a language file such as de.json, then translate it.",
            ))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap(),
        )
}

fn add_translation(s: &mut Ink, _: &mut Tx) {
    s.link.run(i18n::write_template, |s, result, tx| {
        let opened = result.and_then(|folder| tx.open_path(folder).map_err(|e| e.to_string()));
        if let Err(error) = opened {
            s.fail(t("The languages folder couldn’t be opened"), error);
        }
    });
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

    let mut body = col()
        .w_full()
        .px(18.)
        .pb(18.)
        .children(prefs::failure().map(|error| {
            text(super::tf("Preferences couldn’t be saved: {0}", &[&error]))
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
        }))
        .child(heading("Appearance"))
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
        .child(heading("Language"))
        .child(languages(s, &p))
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
            "Agent permissions",
            "",
            link("Open", |s, _| {
                close(s);
                crate::extensions::open_extensions(s);
            }),
        ))
        .child(setting(
            "Panel sizes",
            "",
            link("Reset", |_, _| {
                let base = Prefs::default();
                change(|p| {
                    p.layers_width = base.layers_width;
                    p.inspector_width = base.inspector_width;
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
}
