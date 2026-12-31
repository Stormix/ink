//! The Look page illustrates the preferences that change the canvas.

use super::super::window;
use super::*;
use crate::{icons::icon, theme::ink};

pub(in crate::settings) fn look(s: &Ink, small: bool, popups: &mut Vec<El>) -> El {
    let width = window::content_width(s);
    let motion = motion(s, popups);
    let reset = reset_of("Theme", |p| p.theme, |p, theme| p.theme = theme);
    if small {
        return col()
            .w_full()
            .gap(2.)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.)
                    .mb(14.)
                    .child(theme_control())
                    .children(reset)
                    .child(el().grow(1.))
                    .child(themes::other_colors()),
            )
            .child(motion)
            .child(wide_color())
            .child(compact())
            .child(panel_sizes(142.))
            .child(
                setting(
                    "Canvas",
                    "Scrolling, snapping, rulers and arrow keys.",
                    action("settings/canvas", "Show canvas", None, show_canvas).w(142.),
                )
                .mt(10.),
            );
    }
    let columns = if width >= 948. { 3 } else { 2 };
    let cell = (width - space::GROUP * (columns - 1) as f32) / columns as f32;
    let scheme = themes::appearances(width, reset);
    if ink().wet.is_some() {
        return col()
            .w_full()
            .child(scheme.mb(16.))
            .child(compact())
            .child(panel_sizes(142.))
            .child(wide_color())
            .child(motion);
    }
    let canvas = row()
        .w_full()
        .h(28.)
        .items_center()
        .mb(6.)
        .child(text(t("Canvas")).font(ink().reading))
        .child(el().grow(1.))
        .child(
            Button::new(t("More canvas settings"))
                .variant(ButtonVariant::Ghost)
                .on_press(show_canvas)
                .build(&kit())
                .key("settings/canvas"),
        );
    let mut cards = row().w_full().flex_wrap().gap(space::GROUP);
    for (picture, control) in [
        (align(cell), snap_layers()),
        (pixels(cell), snap_pixels()),
        (zoom(cell), wheel(s, popups, true)),
        (glide(cell), momentum()),
        (grid(cell), pixel_grid()),
        (arrows(cell), distances()),
    ] {
        cards = cards.child(
            col()
                .w(cell)
                .shrink_by(0.)
                .min_h(152.)
                .child(picture.a11y_hidden())
                .child(control.min_h(44.).py(4.)),
        );
    }
    let panels = col()
        .min_w(0.)
        .grow(1.)
        .gap(4.)
        .child(compact())
        .child(panel_sizes(84.));
    let display = col()
        .min_w(0.)
        .grow(1.)
        .gap(4.)
        .child(motion)
        .child(wide_color());
    let footer = if width >= 900. {
        row()
            .gap(space::GROUP)
            .child(panels.w((width - space::GROUP) / 2.))
            .child(display.w((width - space::GROUP) / 2.))
    } else {
        col().child(display).child(panels)
    };
    col()
        .w_full()
        .child(scheme.mb(16.))
        .child(canvas)
        .child(cards)
        .child(footer.mt(34.))
}

fn show_canvas(s: &mut Ink, tx: &mut Tx) {
    open(s, Panel::Settings(Section::Canvas), tx);
}

fn distances() -> El {
    let p = prefs();
    let value = format!(
        "{}   Shift {}",
        overlay::number(p.nudge_small),
        overlay::number(p.nudge_large)
    );
    let button = Button::new(value)
        .variant(ButtonVariant::Neutral)
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            show_canvas(s, tx);
            tx.scroll_into_view("nudge/Arrow keys");
            tx.focus("nudge/Arrow keys", true);
        })
        .build(&kit())
        .key("settings/distances")
        .label(t("Change arrow key distances"));
    setting("Arrow keys", "The second distance is with Shift.", button)
}

fn drawing(width: f32) -> El {
    el().size(width, 100.)
        .clip_rounded(0.)
        .fill(ink().context.cell)
}

fn block(x: f32, y: f32, w: f32, h: f32) -> El {
    el().size(w, h).absolute(x, y)
}

fn align(w: f32) -> El {
    let k = &*kit();
    let x = w / 2.;
    let mut picture = drawing(w)
        .child(
            block(x - 110., 22., 84., 56.)
                .fill(k.c.bg_base)
                .border(1., k.c.border_strong),
        )
        .child(
            block(x + 22., 40., 88., 38.)
                .fill(k.c.bg_base)
                .border(1., k.c.text_base),
        )
        .child(block(30., 78., w - 60., 1.).fill(k.c.text_base))
        .child(
            text("48")
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .absolute(x - 12., 52.),
        );
    for left in [x - 110., x + 109.] {
        picture = picture.child(block(left, 74., 1., 9.).fill(k.c.text_base));
    }
    for i in 0..10 {
        picture = picture.child(block(x - 24. + 5. * i as f32, 70., 2., 1.).fill(k.c.text_muted));
    }
    picture
}

fn lattice(w: f32, step: f32) -> El {
    let line = kit().c.text_base.alpha(0.2);
    let mut picture = drawing(w);
    for i in 0..=(w / step) as i32 {
        picture = picture.child(block(i as f32 * step, 0., 1., 100.).fill(line));
    }
    for i in 0..=(100. / step) as i32 {
        picture = picture.child(block(0., i as f32 * step, w, 1.).fill(line));
    }
    picture
}

fn pixels(w: f32) -> El {
    let k = &*kit();
    let x = (w / 2.).floor() - 60.;
    let mut picture = lattice(w, 20.);
    for i in 0..20 {
        picture = picture.child(block(x + 10. + 5. * i as f32, 88., 2., 1.).fill(k.c.icon_muted));
    }
    for i in 0..12 {
        picture = picture.child(block(x + 109., 28. + 5. * i as f32, 1., 2.).fill(k.c.icon_muted));
    }
    picture.child(
        block(x, 20., 100., 60.)
            .fill(k.c.layer_02)
            .border(1., k.c.text_base),
    )
}

fn zoom(w: f32) -> El {
    let k = &*kit();
    let x = w / 2.;
    let mut picture = drawing(w)
        .child(block(x - 83., 4., 166., 92.).border(1., k.c.border_strong))
        .child(
            block(x - 50., 21., 100., 58.)
                .fill(k.c.layer_02)
                .border(1., k.c.text_base),
        );
    for (left, angle) in [(x - 114., std::f32::consts::PI), (x + 114., 0.)] {
        picture = picture.child(
            icon(&icons::UP, 20.)
                .rotate(angle)
                .absolute(left - 10., 40.)
                .color(k.c.text_muted),
        );
    }
    picture
}

fn glide(w: f32) -> El {
    let k = &*kit();
    let mut picture = drawing(w);
    for (i, offset) in [-120., -56., -8., 26., 48.].into_iter().enumerate() {
        let x = w / 2. + offset;
        let edge = if i == 4 {
            k.c.text_base
        } else {
            k.c.text_base.alpha(0.09 + 0.07 * i as f32)
        };
        let mut frame = block(x, 28., 64., 44.).border(1., edge);
        if i == 4 {
            frame = frame.fill(k.c.layer_02);
        }
        picture = picture
            .child(frame)
            .child(block(x, 82., 1., 4.).fill(k.c.text_muted));
    }
    picture
}

fn grid(w: f32) -> El {
    let k = &*kit();
    let mut picture = lattice(w, 16.);
    let x = (w / 32.).floor() * 16. - 96.;
    for (i, (start, width)) in [(4, 1), (3, 2), (2, 4), (1, 6), (0, 8)]
        .into_iter()
        .enumerate()
    {
        picture = picture.child(
            block(
                x + 16. * start as f32,
                2. + 16. * i as f32,
                16. * width as f32,
                16.,
            )
            .fill(k.c.text_muted.alpha(0.82)),
        );
    }
    picture
}

fn arrows(w: f32) -> El {
    let k = &*kit();
    let x = w / 2.;
    let mut picture = drawing(w)
        .child(
            block(x - 100., 24., 50., 36.)
                .fill(k.c.bg_base)
                .border(1., k.c.border_strong),
        )
        .child(block(x - 90., 24., 50., 36.).border(1., k.c.text_muted))
        .child(
            block(x, 24., 50., 36.)
                .fill(k.c.layer_02)
                .border(1., k.c.text_base),
        )
        .child(
            text("1")
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .absolute(x - 94., 82.),
        )
        .child(
            text("10")
                .font(k.ty.mono)
                .color(k.c.text_base)
                .absolute(x - 6., 82.),
        );
    for i in -15..=15 {
        let h = if i % 5 == 0 { 10. } else { 5. };
        picture = picture.child(block(x + 10. * i as f32, 78. - h, 1., h).fill(k.c.text_muted));
    }
    picture
}
