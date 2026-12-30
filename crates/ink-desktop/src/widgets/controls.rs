//! Ink draws these controls. Rune handles focus, keys, accessibility and pointer input.

use std::f32::consts::FRAC_PI_2;

use rune::{Color, El, GridTrack, col, el, row, text};
use rune_kit::{Hsv, RadioLook, SwitchMetrics, headless};

use crate::theme::{ink, kit};

pub fn switch(on: bool, label: impl Into<String>) -> headless::Switch {
    switch_row(on, label.into(), false)
}

pub fn labeled_switch(on: bool, label: impl Into<String>) -> headless::Switch {
    switch_row(on, label.into(), true)
}

fn switch_row(on: bool, label: String, visible: bool) -> headless::Switch {
    let k = &*kit();
    let m = k.metrics.switch.unwrap_or(SwitchMetrics::NS_SWITCH).mini;
    let (x, track, knob) = if on {
        (
            m.track_width - m.knob_width - m.inset,
            k.c.bg_accent,
            k.c.submit_fg,
        )
    } else {
        (m.inset, k.c.layer_02, k.c.text_muted)
    };
    let thumb = el()
        .key("thumb")
        .size(m.knob_width, m.knob_height)
        .absolute(x, m.inset)
        .motion(k.motion.control)
        .fill(knob);
    let track = el()
        .key("control")
        .size(m.track_width, m.track_height)
        .shrink_by(0.)
        .fill(track)
        .child(thumb)
        .a11y_hidden();
    let track = if on {
        k.interactive_with(track, k.c.contrast_hover, k.c.contrast_pressed)
    } else {
        k.interactive(track)
    };
    let mut line = row().gap(8.).items_center();
    if visible {
        line = line.child(
            text(label.as_str())
                .key("label")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .a11y_hidden(),
        );
    }
    headless::Switch::new(on, line.child(k.focus_ring(track, 1., 2.))).label(label)
}

pub fn radio_group(key: &str, label: &str) -> headless::RadioGroup {
    let k = &*kit();
    let heading = text(label)
        .key("label")
        .font(k.ty.small)
        .color(k.c.text_muted)
        .a11y_hidden();
    headless::RadioGroup::new(key)
        .label(label)
        .container(col().gap(8.).child(heading))
        .items_container(col().key("items").gap(8.))
}

pub fn radio_item(key: String, label: String, selected: bool) -> headless::RadioItem {
    let k = &*kit();
    let m = k.metrics.radio_look.unwrap_or_else(|| RadioLook::flat(k));
    let mark = el()
        .key("control")
        .size(m.size, m.size)
        .shrink_by(0.)
        .a11y_hidden();
    let mark = if selected {
        mark.fill(k.c.bg_accent).center().child(
            el().key("dot")
                .size(m.dot_size, m.dot_size)
                .fill(k.c.submit_fg),
        )
    } else {
        mark.border(m.border_width, m.unchecked_border.unwrap_or(k.c.layer_03))
    };
    let labels = ink();
    let item = row().key(key.as_str()).gap(12.).items_start();
    let item = if selected {
        item.fill(labels.row)
    } else {
        k.interactive(item)
    };
    let words = text(label.as_str())
        .key("text")
        .font(k.ty.ui)
        .color(if selected {
            labels.on_row
        } else {
            k.c.text_base
        })
        .wrap_anywhere()
        .shrink()
        .min_w(0.)
        .a11y_hidden();
    let item = item.child(mark.mt(1.)).child(words);
    headless::RadioItem::new(key, label)
        .checked(selected)
        .visual(k.focus_ring(item, 1., 2.))
}

pub fn labeled_slider(control: headless::Slider, label: &str) -> El {
    let k = &*kit();
    col()
        .key(format!("{}-field", control.key()))
        .w_full()
        .gap(4.)
        .child(
            text(label)
                .key("label")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .a11y_hidden(),
        )
        .child(slider(control.label(label)).w_full())
}

pub fn slider(control: headless::Slider) -> El {
    let k = &*kit();
    let control = control.knob_size(4.);
    let span = control.spec();
    let at = span.frac(span.value);
    let mut body = el()
        .h(24.)
        .min_w(span.knob)
        .grid_columns(&[
            GridTrack::new(0., at * 2.),
            GridTrack::fixed(span.knob),
            GridTrack::new(0., (1. - at) * 2.),
        ])
        .child(
            el().key("track")
                .grid_place(0, 3, 0, 1)
                .mt(11.)
                .h(1.)
                .fill(k.c.layer_03)
                .a11y_hidden(),
        )
        .child(
            row()
                .grid_place(0, 3, 0, 1)
                .mt(17.)
                .justify_between()
                .a11y_hidden()
                .children((0..=10).map(|i| {
                    el().w(1.)
                        .h(if i % 5 == 0 { 5. } else { 3. })
                        .fill(k.c.layer_03)
                })),
        );
    if !control.is_mixed() && span.min >= 0. {
        body = body.child(
            el().key("fill")
                .grid_place(0, 1, 0, 1)
                .mt(11.)
                .h(2.)
                .fill(k.c.text_base)
                .a11y_hidden(),
        );
    }
    let grip = el()
        .key("knob")
        .grid_place(1, 1, 0, 1)
        .mt(6.)
        .h(12.)
        .fill(k.c.text_base)
        .a11y_hidden();
    let body = if control.is_mixed() {
        k.focus_ring(body, 1., 2.)
    } else {
        body.child(k.focus_ring(grip, 1., 2.))
    };
    control.content(k.interactive(body)).build()
}

pub fn color_picker(picker: headless::ColorPicker, width: f32, height: f32) -> El {
    let k = &*kit();
    let hsv = picker.hsv();
    let pure = |h| Hsv { h, s: 1., v: 1. }.to_color();
    let handle = |key: &'static str, x: f32, y: f32| {
        el().key(key)
            .absolute(x - 5., y - 5.)
            .size(10., 10.)
            .border(2., Color::WHITE)
            .outline(1., 0., Color::BLACK)
            .a11y_hidden()
    };
    let plane = el()
        .key("square")
        .size(width, height)
        .linear_gradient(FRAC_PI_2, [(0., Color::WHITE), (1., pure(hsv.h))])
        .child(
            el().key("blacks")
                .absolute(0., 0.)
                .size(width, height)
                .gradient(Color::BLACK.alpha(0.), Color::BLACK)
                .a11y_hidden(),
        )
        .child(handle("square-thumb", hsv.s * width, (1. - hsv.v) * height));
    let hues: [(f32, Color); 7] = std::array::from_fn(|i| (i as f32 / 6., pure(i as f32 * 60.)));
    let strip = el()
        .key("hue")
        .size(width, 12.)
        .linear_gradient(FRAC_PI_2, hues)
        .child(handle("hue-thumb", hsv.h / 360. * width, 6.));
    let hue = picker.wire_hue(k.focus_ring(strip, 1., 2.));
    let square = picker.wire_plane(k.focus_ring(plane, 1., 2.));
    let view = col()
        .w(width)
        .gap(10.)
        .items_start()
        .child(square)
        .child(el().key("hue-pad").w(width).py(1.).child(hue));
    picker.wire_group(view, None)
}
