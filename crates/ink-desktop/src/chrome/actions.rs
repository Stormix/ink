use rune::{El, Icon, Tx, row, text};

use super::{Action, Ink, icon, icons, keyboard_button, kit, place, t};
use crate::{theme::ink, wet, widgets};

pub(super) fn bar(s: &Ink, layer: &mut Vec<El>, shell: El, width: f32) -> El {
    let k = &*kit();
    let short = width == place::SHORT_ACTIONS;
    let control = |key: &'static str, glyph: &'static Icon, label: &'static str, on: bool| {
        let word = !short && matches!(key, "timeline-button" | "links-button");
        let button = row()
            .key(key)
            .role("button")
            .label(t(label))
            .help(t(label))
            .size(if word { 55. } else { 28. }, 28.)
            .center()
            .gap(4.)
            .child(icon(glyph, if word { 14. } else { 16. }).color(if on {
                k.c.text_base
            } else {
                k.c.icon_base
            }))
            .children(word.then(|| text(t(label)).font(k.ty.small).truncate()));
        keyboard_button(k.overlay_state(button, rune_kit::State::Rest, on, true))
    };
    let action = |id, key, glyph, label, on| {
        let command = Action::find(id).unwrap();
        let button = control(key, glyph, label, on)
            .help_keys(command.caps())
            .on_press(move |s: &mut Ink, tx: &mut Tx| command.perform(s, tx));
        wet::quiet(key, wet::From::Foot, ink().context.glass, button)
    };
    let bar = shell
        .w(width)
        .px(3.)
        .py(3.)
        .gap(1.)
        .child(action(
            "play-prototype",
            "play-prototype-button",
            &icons::PLAY,
            "Play prototype",
            false,
        ))
        .child(crate::browser::panel::button(s).size(28., 28.))
        .child(action(
            "timeline",
            "timeline-button",
            &icons::TIMELINE,
            "Motion",
            crate::motion::timeline::is_shown(s),
        ))
        .child(action(
            "prototype-links",
            "links-button",
            &icons::LINK,
            "Links",
            crate::prototype::links_shown(s),
        ));
    let bar = if short {
        bar
    } else {
        let export = control("export", &icons::EXPORT, "Export", false);
        bar.child(crate::exports::menu(s, layer, export))
    };
    widgets::pass_wheel(bar)
}
