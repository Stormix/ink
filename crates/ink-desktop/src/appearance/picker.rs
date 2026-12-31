//! The color popover, and picking a color from anywhere on the screen.

mod palette;

use crate::wet::Pours;
use std::sync::mpsc::{Receiver, channel};

use rune::{Color, El, Tx, col, el, row, text};
use rune_kit::{
    Hsv, Placement, Popover,
    headless::{ColorPicker, Slider},
};

use super::{
    field::{Field, Part, build, color_code, shared, write_color},
    glyphs, gradients, sample, send,
};
use crate::{
    design::tokens::{self, Subject},
    inspector,
    settings::t,
    state::{Ink, Open},
    theme::{ink, kit},
    widgets::{keyboard_button, mini},
};

const OPEN: Open = Open::Select("appearance-color");

#[derive(Default)]
pub struct State {
    /// The color the popover edits.
    field: Option<Field>,
    /// What the popover shows. Kept apart from the document so that greys keep their hue.
    shown: Option<(Hsv, f32)>,
    sampling: Option<(Field, sample::Sampler, Receiver<sample::Sample>)>,
    palette: palette::Palette,
}

pub fn split(code: &str) -> (Hsv, f32) {
    let alpha = code
        .get(7..9)
        .and_then(|alpha| u8::from_str_radix(alpha, 16).ok())
        .map_or(1., |alpha| f32::from(alpha) / 255.);
    let color = code.get(..7).and_then(Hsv::from_hex);
    (color.unwrap_or(Hsv::new(0., 0., 0.)), alpha)
}

pub fn join((color, alpha): (Hsv, f32)) -> String {
    let [r, g, b] = color.to_srgb().map(|c| (c * 255.).round() as u8);
    match (alpha * 255.).round() as u8 {
        255 => format!("#{r:02X}{g:02X}{b:02X}"),
        alpha => format!("#{r:02X}{g:02X}{b:02X}{alpha:02X}"),
    }
}

fn current(s: &Ink, field: Field) -> (Hsv, f32) {
    let code = shared(s, field).and_then(|code| color_code(&code));
    let code = code.unwrap_or("#D4D4D8".into());
    match s.ext.appearance.picker.shown {
        Some(shown) if join(shown) == code => shown,
        _ => split(&code),
    }
}

fn pick(s: &mut Ink, field: Field, color: (Hsv, f32), done: bool) {
    s.ext.appearance.picker.shown = Some(color);
    s.ext.appearance.picker.palette.sync(color.0);
    let ids = inspector::grab(s).ids;
    let commands = write_color(s, &ids, field, &join(color));
    send(s, field.action(), commands, done);
}

fn is_open(s: &Ink, field: Field) -> bool {
    s.open == Some(OPEN) && s.ext.appearance.picker.field == Some(field)
}

fn toggle(s: &mut Ink, field: Field) {
    if is_open(s, field) {
        s.open = None;
        return;
    }
    s.finish_drafts();
    s.cancel_preview();
    s.ext.appearance.picker.field = Some(field);
    s.ext.appearance.picker.shown = None;
    let (hsv, _) = current(s, field);
    s.ext.appearance.picker.palette.open(hsv);
    s.open = Some(OPEN);
}

/// A swatch that opens the picker.
pub fn swatch(s: &Ink, layer: &mut Vec<El>, field: Field) -> El {
    let k = &*kit();
    let code = shared(s, field);
    let color = code.as_deref().and_then(rune::color::hex);
    let swatch_key = format!("swatch/{field:?}");
    let compact = matches!(field, Field::Color(_, Part::Solid));
    let size = if compact { 18. } else { 20. };
    let trigger = row()
        .key(swatch_key.clone())
        .size(if compact { 22. } else { 28. }, 28.)
        .mx(if compact { 0. } else { 4. })
        .my(if compact { 0. } else { 3. })
        .shrink_by(0.)
        .center()
        .radius(k.radius.sm)
        .role("button")
        .label(t("Choose a colour"))
        .hover(ink().context.field_hover)
        .press(k.c.pressed)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            toggle(s, field);
            if is_open(s, field) && tx.by_keys() {
                tx.focus("square", true);
            }
        })
        .child(
            el().size(size, size)
                .radius(k.radius.xs)
                .fill(color.unwrap_or(k.c.layer_03))
                .border(1., k.c.border_strong),
        );
    let open = is_open(s, field);
    let inset = if matches!(
        field,
        Field::Color(_, Part::Solid) | Field::Words | Field::Texture(_)
    ) {
        17.
    } else {
        27.
    };
    let wet = ink().wet.is_some();
    let mut popover = Popover::new(format!("color/{field:?}"))
        .label(t("Colour"))
        .open(open)
        .placement(Placement::LeftStart)
        .gutter(inset + 10.)
        .padding(if wet { 8. } else { 12. })
        .focus_return_key(swatch_key)
        .trigger(keyboard_button(trigger))
        .on_close(|s: &mut Ink| {
            s.open = None;
            // Picking from the screen presses outside the popover, and keeps its preview.
            if s.ext.appearance.picker.sampling.is_none() {
                s.cancel_preview();
            }
        });
    if open {
        let (hsv, alpha) = current(s, field);
        let picker = crate::widgets::color_picker(
            ColorPicker::new(hsv)
                .on_change(move |s: &mut Ink, hsv, _| pick(s, field, (hsv, alpha), false))
                .on_commit(move |s: &mut Ink, hsv, _| pick(s, field, (hsv, alpha), true))
                .on_cancel(move |s: &mut Ink, _, _| cancel(s, field)),
            if wet { 212. } else { PICKER_WIDTH },
            if wet { 148. } else { 140. },
        );
        let opacity = crate::widgets::labeled_slider(
            Slider::new("appearance-alpha", alpha)
                .value_text(format!("{}%", (alpha * 100.).round()))
                .on_cancel(move |s: &mut Ink| cancel(s, field))
                .on_change(move |s: &mut Ink, alpha, done| {
                    let (hsv, _) = current(s, field);
                    pick(s, field, (hsv, alpha), done);
                }),
            t("Strength"),
        );
        if wet {
            let body = col()
                .w(212.)
                .gap(8.)
                .children(gradients::preview(s, field))
                .child(picker)
                .child(palette::controls(s, field))
                .children(s.ext.appearance.picker.palette.strength.then_some(opacity))
                .child(palette::swatches(s, field));
            return popover.width(228.).child(body).pour_left(k, layer);
        }
        let screen = row()
            .gap(8.)
            .items_center()
            .child(mini(
                "sample".into(),
                &glyphs::PICK,
                "Pick a colour from the screen",
                move |s, _| start(s, field),
            ))
            .child(
                text(t(if s.ext.appearance.picker.sampling.is_some() {
                    "Click anywhere, or press Escape"
                } else {
                    "Pick from the screen"
                }))
                .font(k.ty.small)
                .color(k.c.text_muted),
            );
        popover = popover.child(
            col()
                .gap(12.)
                .children(gradients::preview(s, field))
                .child(picker)
                .child(opacity)
                .children(sample::AVAILABLE.then_some(screen)),
        );
    }
    popover.pour_left(k, layer)
}

pub(super) const PICKER_WIDTH: f32 = 208.;

fn cancel(s: &mut Ink, field: Field) {
    s.cancel_preview();
    let (hsv, _) = current(s, field);
    s.ext.appearance.picker.palette.sync(hsv);
}

/// A swatch and the color's code, which also takes CSS names, `rgb()` and `hsl()`.
/// It shows the variable instead while the color follows one.
pub fn color(s: &Ink, layer: &mut Vec<El>, field: Field) -> El {
    tokens::control(s, layer, Subject::Look(field), "", |layer, link| {
        with_code(s, layer, field, Some(link))
    })
}

/// `color` for one that can't follow a variable.
pub fn plain_color(s: &Ink, layer: &mut Vec<El>, field: Field) -> El {
    with_code(s, layer, field, None)
}

fn with_code(s: &Ink, layer: &mut Vec<El>, field: Field, link: Option<El>) -> El {
    row()
        .fill(ink().field)
        .hover(ink().context.field_hover)
        .radius(kit().radius.sm)
        .focus_within_ring(1., 0., kit().c.border_focus)
        .child(swatch(s, layer, field))
        .child(
            build(s, field, "", "Colour code, CSS name, rgb() or hsl()")
                .grow(1.)
                .min_w(0.)
                .no_focus_ring()
                .fill(Color::TRANSPARENT)
                .children(link),
        )
}

// Sampling

fn start(s: &mut Ink, field: Field) {
    stop(s);
    s.finish_drafts();
    s.cancel_preview();
    let (report, samples) = channel();
    let link = s.link.clone();
    let sampler = sample::start(move |sample| {
        report.send(sample).ok();
        link.wake();
    });
    match sampler {
        Some(sampler) => {
            // The edit belongs to the layers selected now, wherever the click lands.
            inspector::grab(s);
            s.ext.appearance.picker.sampling = Some((field, sampler, samples));
        }
        None => s.fail("The screen can’t be sampled", "Windows refused the request"),
    }
}

/// Ends sampling without a color. False when there was none.
pub fn stop(s: &mut Ink) -> bool {
    let stopped = s.ext.appearance.picker.sampling.take().is_some();
    if stopped {
        s.cancel_preview();
    }
    stopped
}

pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    let moving = s.open == Some(OPEN) && s.ext.appearance.picker.palette.poll(tx);
    let Some((field, _, samples)) = &s.ext.appearance.picker.sampling else {
        return moving;
    };
    let field = *field;
    // Only the newest color matters, and the last report ends the sampling.
    let Some(newest) = samples.try_iter().last() else {
        return moving;
    };
    let (_, alpha) = current(s, field);
    let color = |[r, g, b]: [u8; 3]| {
        let (hsv, _) = split(&format!("#{r:02X}{g:02X}{b:02X}"));
        // A clear color picked from the screen would stay invisible.
        (hsv, if alpha > 0. { alpha } else { 1. })
    };
    match newest {
        sample::Sample::Moved(rgb) => pick(s, field, color(rgb), false),
        sample::Sample::Picked(rgb) => {
            s.ext.appearance.picker.sampling = None;
            pick(s, field, color(rgb), true);
        }
        sample::Sample::Cancelled => {
            stop(s);
        }
    }
    true
}
