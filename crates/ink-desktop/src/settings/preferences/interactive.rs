use super::super::{show, window};
use super::*;

use crate::chat;

fn card(width: f32, picture: El, control: El) -> El {
    col()
        .w(width)
        .shrink_by(0.)
        .child(picture)
        .child(control.min_h(32.).py(0.).mt(11.))
        .mb(7.)
}

pub(super) fn participants(s: &Ink) -> impl Iterator<Item = El> {
    chat::participants(s, window::content_width(s)).into_iter()
}

pub(super) fn files(s: &Ink, save: El) -> El {
    let width = window::content_width(s);
    let each = show::card_width(width);
    let past = show::versions(s, each);
    let swatch = show::wide(s, each);
    let history = setting_label(
        "Older versions",
        t(if s.at_home || s.history.is_empty() {
            "Drag to try a time range"
        } else {
            "Drag to see what changed"
        }),
    );
    let wide = switch(
        "Wide color",
        "Display P3 on supported screens. Restart to apply.",
        |p| p.wide_colour,
        |p, on| p.wide_colour = on,
    )
    .key("switch/Wide colour");
    let updates = crate::updates::ready().is_ok().then(|| {
        col().w(each).shrink_by(0.).child(
            switch(
                "New versions",
                "Checks daily, installs when you say so",
                |p| p.check_updates,
                |p, on| p.check_updates = on,
            )
            .min_h(32.)
            .py(0.)
            .mt(11.),
        )
    });
    row()
        .w_full()
        .gap(show::GAP)
        .flex_wrap()
        .child(card(each, show::saving(s, each), save))
        .child(card(each, past, history))
        .child(card(each, swatch, wide))
        .children(updates)
}

fn pick<T: Copy + PartialEq + 'static>(
    title: &'static str,
    detail: &'static str,
    options: &'static [(T, &'static str)],
    get: fn(&Prefs) -> T,
    put: fn(&mut Prefs, T),
    width: f32,
) -> El {
    let labels: Vec<_> = options.iter().map(|(_, label)| t(label)).collect();
    let value = get(&prefs());
    let control = SegmentedControl::new(&labels, options.iter().position(|(v, _)| *v == value))
        .width(Some(width))
        .key(format!("choice/{title}"))
        .label(t(title))
        .on_pick(move |_: &mut Ink, index, _| change(|p| put(p, options[index].0)))
        .build(&kit());
    setting_with_reset(title, t(detail), control, reset_of(title, get, put))
}

fn step(s: &Ink, large: bool) -> El {
    let name = if large {
        "Shift and arrow keys"
    } else {
        "Arrow keys"
    };
    let number = if large {
        &s.ext.settings.large
    } else {
        &s.ext.settings.small
    };
    let button = |icon, label: &'static str, dir: f32| {
        mini(
            format!("nudge/{name}/{label}"),
            icon,
            label,
            move |s, tx| {
                commit_nudges(s);
                let mut next = 0.;
                change(|p| {
                    let value = if large {
                        &mut p.nudge_large
                    } else {
                        &mut p.nudge_small
                    };
                    next = (*value + dir * if large { 5. } else { 1. }).clamp(NUDGE[0], NUDGE[1]);
                    *value = next;
                });
                fill_nudges(s);
                show::nudge(s, next * dir, tx);
            },
        )
        .size(20., 28.)
    };
    let k = kit();
    let width: f32 = if number.text.len() > 2 { 56. } else { 34. };
    // Digits are 6.6 wide, and the caret needs a little room after them.
    let side = ((width - number.text.len() as f32 * 6.6) / 2.).max(3.);
    let input = rune::text_input(number, k.ty.mono)
        .single_line()
        .label(t(name))
        .size(width, 28.)
        .pt(7.)
        .pl(side)
        .color(k.c.text_base)
        .select_all_on_focus(true)
        .on_edit(move |s: &mut Ink| {
            let state = &mut s.ext.settings;
            if large {
                &mut state.large
            } else {
                &mut state.small
            }
        })
        .on_submit(move |s: &mut Ink, tx| {
            commit_nudges(s);
            let p = prefs();
            show::nudge(s, if large { p.nudge_large } else { p.nudge_small }, tx);
        })
        .on_focus_change(|s: &mut Ink, focused, _| {
            if !focused {
                commit_nudges(s);
            }
        })
        .key(format!("nudge/{name}"));
    row()
        .items_center()
        .fill(k.c.layer_01)
        .role("group")
        .label(t(name))
        .child(button(&icons::MINUS, "Decrease", -1.))
        .child(input)
        .child(button(&icons::PLUS, "Increase", 1.))
}

pub(in crate::settings) fn interactive_canvas(s: &Ink, popups: &mut Vec<El>) -> El {
    let width = window::content_width(s);
    let cell = show::card_width(width);
    let motion = pick(
        "Ink moves",
        "How lively everything is",
        &[
            (Motion::System, "System"),
            (Motion::Reduced, "Still"),
            (Motion::Full, "Lively"),
        ],
        |p| p.motion,
        |p, v| p.motion = v,
        250.,
    );
    let wheel = pick(
        "Mouse wheel",
        "Control always zooms",
        &[(Wheel::Zoom, "Zooms"), (Wheel::Pan, "Scrolls")],
        |p| p.wheel,
        |p, v| p.wheel = v,
        (cell - 148.).clamp(120., 150.),
    );
    let momentum = if super::super::reduced_motion() {
        momentum()
    } else {
        switch(
            "Glide",
            "Things keep going when you let go",
            |p| p.momentum,
            |p, v| p.momentum = v,
        )
    };
    let arrows = setting(
        "Arrow keys",
        "The second one is with Shift",
        row().gap(2.).child(step(s, false)).child(step(s, true)),
    );
    let cards = [
        (
            show::snap(s, cell),
            switch(
                "Snap to layers",
                "Lines things up while you drag",
                |p| p.snap_layers,
                |p, on| p.snap_layers = on,
            ),
        ),
        (
            show::pixels(s, cell),
            switch(
                "Snap to whole pixels",
                "Keeps edges sharp",
                |p| p.snap_pixels,
                |p, on| p.snap_pixels = on,
            ),
        ),
        (show::wheel(s, cell), wheel),
        (show::glide(s, cell), momentum),
        (
            show::grid(s, cell),
            switch(
                "Pixel grid",
                "Shown from 800%",
                |p| p.pixel_grid,
                |p, on| p.pixel_grid = on,
            ),
        ),
        (show::arrows(s, cell), arrows),
    ];
    let more = canvas_details(s, popups).map(|item| item.el);
    col()
        .w_full()
        .gap(show::GAP)
        .child(card(width, show::water(s, width), motion))
        .child(
            row().w_full().flex_wrap().gap(show::GAP).children(
                cards
                    .into_iter()
                    .map(|(picture, control)| card(cell, picture, control)),
            ),
        )
        .child(col().w_full().max_w(640.).children(more))
}
