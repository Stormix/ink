//! The two sleeves are studies of the same ring with different openings.

use std::fmt::Write;

use rune::{El, Icon, Image, ImageCache, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    icons, onboarding,
    settings::{self, Panel, t},
    state::Ink,
    theme::kit,
    widgets::mini,
};

const WIDTH: f32 = 520.;
const HEIGHT: f32 = 248.;

static ARROW: Icon = Icon {
    name: "ink-open-sample",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M7 17L17 7M7 7H17V17"/>"#,
};

pub(super) fn covers(images: &ImageCache) -> Image {
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="520" height="248" viewBox="0 0 520 248" stroke="#101016" fill="none">"##,
    );
    for (x, y, angle, paper, hole, number) in [
        (
            123,
            125,
            -8,
            "#ff602f",
            40,
            "M2 1L4 0V6M9 7L12 -1M16 6L18 0L20 6M17 4H19",
        ),
        (
            383,
            123,
            8,
            "#b6a3ff",
            46,
            "M2 1Q6 -2 6 1T2 6H6M9 7L12 -1M16 0V6H18Q22 5 18 3Q22 1 18 0ZM16 3H18",
        ),
    ] {
        write!(svg, r#"<g transform="translate({x} {y}) rotate({angle})">
            <rect x="-109" y="-109" width="218" height="218" rx="3" stroke="none" fill="{paper}"/>
            <g stroke-width="1.65" transform="translate(-98 -98)">
            <path d="M0 7V0H5M0 3H4M17 7V0H20C23 0 23 4 20 4H17M20 4L22 7M24 7V0L27 4L30 0V7M32 7L35 0L38 7M33 5H37"/>
            <circle cx="10.5" cy="3.5" r="3.5"/><circle cx="41" cy="1" r="2" stroke-width="1"/>
            </g>
            <g transform="translate(78 92)"><ellipse cx="-2" cy="3" rx="1.8" ry="3"/><path d="{number}"/></g>"#).unwrap();
        for rotation in (0..180).step_by(3) {
            write!(svg, r#"<ellipse rx="94" ry="{hole}" stroke-width="1.45" transform="rotate({rotation})"/>"#).unwrap();
        }
        svg.push_str("</g>");
    }
    svg.push_str(r##"<g transform="translate(463 138)">
        <path d="M-14 -17L-7 1L-4 -6L4 -9Z" fill="#9cdcc6" stroke-width="2" stroke-linejoin="round"/>
        <rect width="57" height="22" rx="5" fill="#9cdcc6" stroke="none"/>
        <g transform="translate(10 7)" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round">
        <path d="M5 1C4 -1 0 0 0 2C0 5 5 3 5 6C5 9 1 9 0 7M9 1V7Q9 9 11 8M7 3H11M13 3V6Q13 10 17 7M17 3V8M24 0V8M27 3V8M27 0V.3"/>
        <ellipse cx="22" cy="5.5" rx="2.2" ry="2.65"/>
        <ellipse cx="32.5" cy="5.5" rx="2.5" ry="2.65"/>
        </g></g></svg>"##);
    images.svg(svg.into_bytes(), WIDTH, 2.)
}

pub(super) fn view(covers: &Image, width: f32, compact: bool) -> El {
    let k = &*kit();
    let inset = if compact { 22. } else { 36. };
    let end = if compact { 42. } else { 81. };
    let art_width = (width - inset - end - 376.).clamp(0., if compact { 390. } else { WIDTH });
    let headline = TextStyle::new(if compact { 24. } else { 30. }, 630.)
        .tracking(-0.8)
        .lh(if compact { 30. } else { 36. });
    let actions = row()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(if compact { 4. } else { 12. })
        .mt(if compact { 8. } else { 22. })
        .child(
            super::action("Open sample", &ARROW, true)
                .on_press(|s: &mut Ink| {
                    onboarding::add_sample(s);
                })
                .build(k)
                .key("home-sample")
                .min_w(144.)
                .h(38.),
        )
        .child(
            Button::new(t("Connect an agent"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .trailing_with(|color| icon(&icons::CHEVRON_RIGHT, 15.).color(color))
                .on_press(|s: &mut Ink, tx: &mut Tx| settings::open(s, Panel::Connect, tx))
                .build(k)
                .key("home-connect")
                .h(38.),
        );
    let copy = col()
        .grow(1.)
        .min_w(0.)
        .gap(if compact { 10. } else { 16. })
        .child(text(t("Design with an agent")).font(headline).color(k.c.text_base).wrap())
        .child(
            text(t("Open the sample, ask for a different cover and compare both versions on the canvas."))
                .font(TextStyle::new(15., 400.).lh(22.))
                .color(k.c.text_muted)
                .max_w(350.)
                .wrap(),
        )
        .child(actions);
    row()
        .key("home-intro")
        .w_full()
        .min_h(if compact { 198. } else { 278. })
        .pl(inset)
        .pr(end)
        .py(15.)
        .items_center()
        .radius(k.radius.xl)
        .fill(k.c.bg_base)
        .child(copy)
        .children((art_width >= 210.).then(|| {
            el().size(art_width, art_width * HEIGHT / WIDTH)
                .pixels(covers.pixels())
                .a11y_hidden()
        }))
        .child(
            mini("home-dismiss".into(), &icons::CLOSE, "Dismiss", |s, _| {
                s.home.covers = None
            })
            .size(32., 32.)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., -2., k.c.border_focus)
            .pin(None, Some(10.), Some(15.), None),
        )
}
