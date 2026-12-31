use rune::{Color, El, GridTrack, Spring, col, el, row, text};
use rune_kit::headless::Slider;
use serde_json::json;

use super::{Field, field, light, send};
use crate::{
    design::tokens::{self, Subject},
    inspector,
    settings::t,
    state::{Ink, patch},
    theme::{self, kit, space},
    widgets,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Layer,
    Light,
}

pub fn strength(s: &Ink, layer: &mut Vec<El>) -> El {
    let subject = Subject::Property("opacity");
    let bound = tokens::is_bound(s, subject);
    if theme::ink().wet.is_some() && !crate::settings::prefs().compact {
        let k = kit();
        let mut bind = None;
        let control = tokens::control(s, layer, subject, "", |_, link| {
            bind = Some(link);
            let value = s.fields["opacity"].text.parse().ok();
            let input = widgets::field(s, "opacity", "", "Strength in percent");
            scale(s, Target::Layer, value, input, None)
        });
        return col()
            .key("strength")
            .hover_group()
            .px(space::EDGE)
            .pt(10.)
            .pb(10.)
            .gap(5.)
            .child(
                row()
                    .w_full()
                    .h(space::SMALL)
                    .items_center()
                    .child(
                        text(t("Look"))
                            .font(theme::ink().panel_title)
                            .color(k.c.text_base),
                    )
                    .child(el().grow(1.))
                    .children(bind.map(|link| link.group_opacity(0., 1.))),
            )
            .child(control);
    }
    let control = tokens::control(s, layer, subject, "", |_, link| {
        let value = s.fields["opacity"].text.parse().ok();
        let input = widgets::field(s, "opacity", "", "Strength in percent");
        scale(s, Target::Layer, value, input, Some(link))
    });
    let mut line = row()
        .key("strength")
        .hover_group()
        .px(space::EDGE)
        .py(space::ROW)
        .gap(space::ROW)
        .items_center();
    if bound {
        line = line.child(caption());
    }
    line.child(control.grow(1.).min_w(0.))
}

pub(super) fn screen_light(s: &Ink) -> El {
    let field = Field::Light(light::Knob::Strength);
    let value = field::shared(s, field).and_then(|v| v.parse().ok());
    let input = field::build(s, field, "", "Screen light strength in percent");
    scale(s, Target::Light, value, input, None)
}

fn caption() -> El {
    text(t("Strength"))
        .font(kit().ty.ui)
        .color(kit().c.text_muted)
        .truncate()
}

fn scale(s: &Ink, target: Target, value: Option<f32>, input: El, link: Option<El>) -> El {
    let k = &*kit();
    let (key, label) = match target {
        Target::Layer => ("layer-strength", "Layer strength"),
        Target::Light => ("light-strength", "Screen light strength"),
    };
    let said = value.map_or_else(|| t("Mixed").to_owned(), |v| format!("{v}%"));
    let slider = Slider::new(key, value.unwrap_or_default())
        .label(t(label))
        .value_text(said)
        .range(0.0..=100.0)
        .mixed(value.is_none())
        .knob_size(3.)
        .step(5.)
        .on_change(move |s: &mut Ink, value, done| change(s, target, value, done))
        .on_cancel(|s: &mut Ink| {
            s.ext.appearance.adjusting = None;
            s.cancel_preview();
        });
    let wet = s.ext.appearance.adjusting == Some(target) && s.grab.is_some();
    if theme::ink().wet.is_some() && target == Target::Layer && link.is_none() {
        return row()
            .key(format!("{key}/row"))
            .w_full()
            .items_center()
            .gap(space::FIELD)
            .child(widgets::slider(slider).grow(1.).min_w(0.))
            .child(
                input
                    .fill(Color::TRANSPARENT)
                    .w(if value.is_some() { 34. } else { 54. })
                    .h(space::SMALL)
                    .children(value.map(|_| text("%").font(k.ty.mono).color(k.c.text_base))),
            );
    }
    let input = input
        .fill(Color::TRANSPARENT)
        .h(space::REGULAR)
        .w(if value.is_some() { 48. } else { 54. })
        .children(value.map(|_| text("%").font(k.ty.mono).color(k.c.text_base)));
    row()
        .key(format!("{key}/row"))
        .items_center()
        .child(caption())
        .child(match link {
            Some(link) => link.group_opacity(0., 1.),
            None => el().w(space::EDGE),
        })
        .child(track(slider, wet).grow(1.).min_w(0.))
        .child(input)
}

fn change(s: &mut Ink, target: Target, value: f32, done: bool) {
    if s.ext.appearance.adjusting != Some(target) {
        if !s.finish_drafts() {
            return;
        }
        s.cancel_preview();
    }
    s.ext.appearance.adjusting = (!done).then_some(target);
    let grab = inspector::grab(s);
    let (action, commands) = match target {
        Target::Layer => {
            let fields = patch([("opacity", json!(value / 100.))]);
            let commands = grab
                .ids
                .iter()
                .flat_map(|id| s.set(id, fields.clone()))
                .collect();
            ("Change strength", commands)
        }
        Target::Light => (
            "Change screen light",
            light::write(s, light::Knob::Strength, value),
        ),
    };
    send(s, action, commands, done);
}

fn track(slider: Slider, wet: bool) -> El {
    let k = &*kit();
    let spec = slider.spec();
    let at = spec.frac(spec.value);
    let mut body = el()
        .h(space::SMALL)
        .grid_columns(&[
            GridTrack::new(0., at * 2.),
            GridTrack::fixed(spec.knob),
            GridTrack::new(0., (1. - at) * 2.),
        ])
        .child(
            el().key("track")
                .grid_place(0, 3, 0, 1)
                .mt(11.)
                .h(1.)
                .fill(k.c.layer_03),
        )
        .child(
            row()
                .key("ticks")
                .grid_place(0, 3, 0, 1)
                .mt(15.)
                .justify_between()
                .children((0..=10).map(|_| el().size(1., 3.).fill(k.c.layer_03))),
        );
    if !spec.mixed {
        let blue = Color::srgb(0x0a2bff);
        let sky = Color::srgb(0x4f97ff);
        let tip = if theme::is_dark() {
            Color::srgb(0xc2dcff)
        } else {
            blue
        };
        let light = el()
            .key("wet")
            .grid_place(0, 1, 0, 1)
            .mt(10.)
            .h(3.)
            .linear_gradient(
                std::f32::consts::FRAC_PI_2,
                [(0., blue), (0.8, sky), (1., tip)],
            )
            .animated_changes()
            .opacity(if wet { 1. } else { 0. })
            .opacity_motion(Spring::from_stiffness_damping(200., 26., 1.));
        body = body
            .child(
                el().key("fill")
                    .grid_place(0, 1, 0, 1)
                    .mt(11.)
                    .h(1.)
                    .fill(k.c.text_base),
            )
            .child(light)
            .child(
                el().key("knob")
                    .grid_place(1, 1, 0, 1)
                    .mt(5.)
                    .h(13.)
                    .fill(k.c.text_base),
            );
    }
    slider.content(k.interactive(body)).build()
}
