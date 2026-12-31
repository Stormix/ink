//! Compare the two editor pictures without changing Ink's process-wide theme.

use crate::wet::Pours;
use rune::{Color, Cursor, Drag, El, Key, Phase, Tx, el, row, text};
use rune_kit::{ButtonVariant, Menu, MenuItem};

use super::{Step, art, button, go, panel, previous, skip};
use crate::{
    icons::{self, icon},
    settings::{self, Theme, change, t, tf},
    state::{Ink, Open},
    theme::{self, Look, ink, kit},
};

const COLORS: &str = "setup/colors";
const HANDLE: &str = "setup/divider";

pub(super) fn rim(height: f32) -> f32 {
    height * 0.412 - ((730. - height) / 250.).clamp(0., 1.) * 48.
}

pub(super) fn view(s: &Ink, width: f32, height: f32, layer: &mut Vec<El>) -> El {
    let edge = if width < 1000. { 122. } else { 160. };
    let position = (s.ext.onboarding.divider * width)
        .round()
        .clamp(edge, width - edge);
    let footer = ((height - 480.) / 420.).clamp(0., 1.);
    let card_height = 272.;
    let top = (height - card_height - (18. + 52. * footer)).round();
    let line = divider(width, height, position, edge, 130. + 200. * footer);
    let light = el()
        .absolute(position, 0.)
        .size(width - position, height)
        .clip_soft(0.)
        .child(art::workspace(false, width, height).absolute(-position, 0.));
    let choice = |key, label, theme, w, variant| {
        button(key, label, variant, w, move |s, tx| {
            change(|p| p.theme = theme);
            go(s, Step::Agents, tx);
        })
    };
    let card = panel(Step::Look, 488., card_height, t("Dark or light?"))
        .absolute((width - 488.) / 2., top)
        .child(colors(s, layer).absolute(366., 16.))
        .child(
            text(t(
                "Drag the line to compare. You can change this later in Settings.",
            ))
            .font(ink().reading)
            .color(kit().c.text_muted)
            .absolute(24., 94.),
        )
        .child(
            text(t("Your designs keep their own colors."))
                .font(ink().reading)
                .color(kit().c.text_muted)
                .absolute(24., 114.),
        )
        .child(
            settings::preset_picker(s, layer)
                .w(440.)
                .absolute(24., 150.),
        )
        .child(previous(54.).absolute(12., 226.))
        .child(skip().absolute(70., 226.))
        .child(
            row()
                .absolute(240., 226.)
                .gap(4.)
                .child(choice(
                    "setup/theme/Dark",
                    "Dark",
                    Theme::Dark,
                    58.,
                    ButtonVariant::Neutral,
                ))
                .child(choice(
                    "setup/theme/Light",
                    "Light",
                    Theme::Light,
                    58.,
                    ButtonVariant::Neutral,
                ))
                .child(choice(
                    "setup/theme/System",
                    "System",
                    Theme::System,
                    100.,
                    ButtonVariant::Contrast,
                )),
        );
    let mut scene = el()
        .size(width, height)
        .child(art::workspace(true, width, height).absolute(0., 0.))
        .child(light)
        .child(line)
        .child(card);
    if let Some(reveal) = &s.ext.onboarding.reveal {
        scene = scene.child(transition(width, height, reveal.progress));
    }
    scene
}

fn transition(w: f32, h: f32, t: f32) -> El {
    let mut x = 0.;
    let mut y = rim(h);
    let mut width = w;
    let mut height = h;
    let reduced = settings::reduced_motion();
    if !reduced {
        let [left, top, length] = art::ask_line(w, h);
        x = left * t;
        y += (top - y) * t;
        width += (length - w) * t;
        height += (4. - h) * t;
    }
    art::horizon()
        .key("setup/horizon")
        .absolute(x, y - 0.412 * height)
        .size(width, height)
        .opacity(if reduced {
            1. - t
        } else {
            (1. - t * t * t).min(1.)
        })
}

fn divider(width: f32, height: f32, x: f32, edge: f32, top: f32) -> El {
    let k = &*kit();
    let label = t("Compare dark and light");
    let handle = row()
        .size(28., 28.)
        .center()
        .absolute(0., top.round())
        .fill(Color::WHITE)
        .focus_ring_for(HANDLE, 2., 2., k.c.border_focus)
        .child(icon(&icons::CHEVRON_LEFT, 12.).color(k.c.black))
        .child(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.black));
    let percent = f64::from(x) * 100. / f64::from(width);
    let bound = f64::from(edge) * 100. / f64::from(width);
    let set = move |s: &mut Ink, tx: &mut Tx, at: f32| {
        s.ext.onboarding.divider = at.clamp(edge, width - edge) / width;
        tx.instant();
    };
    el().key(HANDLE)
        .size(28., height)
        .absolute(x - 14., 0.)
        .role("slider")
        .label(label)
        .focusable(true)
        .no_focus_ring()
        .cursor(Cursor::ResizeEw)
        .description(t("Use the left and right arrow keys to move the divider."))
        .range_value(percent.clamp(bound, 100. - bound), bound, 100. - bound)
        .a11y_value(tf("{0}% dark", &[&percent.round().to_string()]))
        .on_step(move |s: &mut Ink, by, tx| set(s, tx, x + by as f32 * 16.))
        .on_drag(move |s: &mut Ink, d: &mut Drag, tx| {
            if d.phase == Phase::Down {
                d.data_xy = [x, 0.];
                return;
            }
            set(s, tx, d.data_xy[0] + if d.cancelled() { 0. } else { d.dx });
        })
        .on_key(move |s: &mut Ink, event, tx| {
            let at = match event.key {
                Key::Left => x - 16.,
                Key::Right => x + 16.,
                Key::Home => edge,
                Key::End => width - edge,
                _ => return false,
            };
            set(s, tx, at);
            true
        })
        .child(el().absolute(13., 0.).size(2., height).fill(Color::WHITE))
        .child(handle)
}

fn colors(s: &Ink, layer: &mut Vec<El>) -> El {
    let label = t("Other colors");
    let k = &*kit();
    let open = s.open == Some(Open::Select(COLORS));
    let trigger = k.interactive(
        row()
            .size(104., 26.)
            .center()
            .focus_ring(1., 1., k.c.border_focus)
            .child(text(label).font(k.ty.ui_medium)),
    );
    let mut menu = Menu::new(COLORS)
        .label(label)
        .open(open)
        .trigger(trigger)
        .min_width(156.)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(COLORS)))
        .on_close(|s: &mut Ink| s.open = None);
    let current = settings::dark_look();
    for (name, look) in [
        ("Ink Dark", Look::Standard),
        ("Wet ink", Look::Wet),
        ("Blume Soft", Look::Blume),
        ("Ink Classic", Look::Classic),
    ] {
        menu = menu.item(
            MenuItem::new(t(name))
                .key(format!("setup/dark/{name}"))
                .checked(look == current)
                .on_select(move |s: &mut Ink| {
                    s.open = None;
                    settings::use_dark_look(look.clone());
                }),
        );
    }
    menu.pour(&theme::menu_kit(), layer)
}
