//! The Effects section: an ordered list of effects on the selected layers.

use ink_model::{BlurEffect, Effect, EffectKind, Glass, ShadowEffect};
use rune::{El, col, row, text};
use rune_kit::Switch;

use super::{
    act,
    field::{Dial, Field, build, linked},
    glyphs,
    light::{self, Follower},
    paints::{BLENDS, blend, eye, note},
    picker,
    shaders::{self, Target},
    stack::edit_effects,
};
use crate::{
    icons,
    settings::t,
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, control_inset, is_tight, mini, pair, section, select, word_pair},
};

const KINDS: [(&str, &str); 6] = [
    ("drop_shadow", "Drop shadow"),
    ("inner_shadow", "Inner shadow"),
    ("layer_blur", "Layer blur"),
    ("backdrop_blur", "Background blur"),
    ("glass", "Glass"),
    ("shader", "Shader"),
];

fn name(kind: &EffectKind) -> &'static str {
    match kind {
        EffectKind::DropShadow(_) => "drop_shadow",
        EffectKind::InnerShadow(_) => "inner_shadow",
        EffectKind::LayerBlur(_) => "layer_blur",
        EffectKind::BackdropBlur(_) => "backdrop_blur",
        EffectKind::Glass(_) => "glass",
        EffectKind::Shader(_) => "shader",
    }
}

/// Another kind of effect that keeps what both have in common.
fn convert(old: &EffectKind, kind: &str) -> EffectKind {
    let shadow = match old {
        EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => shadow.clone(),
        _ => ShadowEffect::default(),
    };
    let blur = match old {
        EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) => *blur,
        _ => BlurEffect::default(),
    };
    match kind {
        "inner_shadow" => EffectKind::InnerShadow(shadow),
        "layer_blur" => EffectKind::LayerBlur(blur),
        "backdrop_blur" => EffectKind::BackdropBlur(blur),
        "shader" => EffectKind::Shader(shaders::starter()),
        "glass" => EffectKind::Glass(Glass::default()),
        _ => EffectKind::DropShadow(shadow),
    }
}

fn change(s: &mut Ink, label: &str, edit: impl Fn(&mut Vec<Effect>) -> bool) {
    act(s, label, |s, ids| edit_effects(s, ids, edit));
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> El {
    let add = mini("add-effect".into(), &icons::PLUS, "Add effect", |s, _| {
        change(s, "Add effect", |effects| {
            let room = effects.len() < ink_model::MAX_EFFECTS;
            if room {
                effects.push(Effect::default());
            }
            room
        });
        let first = s.selection.first().and_then(|id| s.shown().node(id));
        s.ext.appearance.effect = first.and_then(|node| node.effect_list().len().checked_sub(1));
    });
    let shown = s.shown();
    let nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let mut all = nodes.map(ink_model::Node::effect_list);
    let first = all.next().unwrap_or_default();
    let kinds = |effects: &[Effect]| effects.iter().map(|e| name(&e.kind)).collect::<Vec<_>>();
    if !all.all(|other| kinds(&other) == kinds(&first)) {
        let message = note(t("These layers have different effects."));
        return section("Effects", vec![], vec![message]);
    }
    let mut body = vec![];
    if !first.is_empty() || crate::design::has_effect_styles(s) {
        body.push(crate::design::style_picker(
            s,
            layer,
            ink_model::StyleKind::Effects,
        ));
    }
    for (index, effect) in first.iter().enumerate() {
        body.push(line(s, index, effect));
        if s.ext.appearance.effect == Some(index) {
            body.push(settings(s, layer, index, effect, first.len()));
        }
    }
    section("Effects", vec![add], body)
}

fn line(s: &Ink, index: usize, effect: &Effect) -> El {
    let k = &*kit();
    let open = s.ext.appearance.effect == Some(index);
    let toggle = move |s: &mut Ink| {
        s.finish_drafts();
        s.ext.appearance.effect = (!open).then_some(index);
    };
    let label = crate::design::effect_label(effect);
    let visible = effect.visible;
    row()
        .key(format!("effect/{index}"))
        .gap(4.)
        .items_center()
        .child(
            k.interactive(
                row()
                    .key(format!("effect-name/{index}"))
                    .h(CONTROL)
                    .px(control_inset())
                    .grow(1.)
                    .min_w(0.)
                    .items_center()
                    .radius(k.radius.sm)
                    .fill(ink().field)
                    .role("button"),
            )
            .on_press(toggle)
            .child(
                text(t(label))
                    .font(if is_tight() { k.ty.small } else { k.ty.ui })
                    .color(k.c.text_base)
                    .truncate(),
            ),
        )
        .child(eye(format!("effect-eye/{index}"), visible, move |s| {
            change(s, "Change effect", |effects| {
                effects.get_mut(index).is_some_and(|effect| {
                    effect.visible = !visible;
                    true
                })
            });
        }))
        .child(mini(
            format!("effect-fold/{index}"),
            if open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            if open { "Fold" } else { "Show settings" },
            move |s, _| toggle(s),
        ))
        .child(mini(
            format!("effect-remove/{index}"),
            &icons::MINUS,
            "Remove",
            move |s, _| {
                s.ext.appearance.effect = None;
                change(s, "Remove effect", |effects| {
                    let found = index < effects.len();
                    if found {
                        effects.remove(index);
                    }
                    found
                });
            },
        ))
}

fn swap(s: &mut Ink, a: usize, b: usize) {
    change(s, "Reorder effects", |effects| {
        let found = a.max(b) < effects.len();
        if found {
            effects.swap(a, b);
        }
        found
    });
    s.ext.appearance.effect = Some(b);
}

fn blend_picker(s: &Ink, layer: &mut Vec<El>, index: usize, current: ink_model::Blend) -> El {
    select(
        s,
        layer,
        "effect-blend",
        "",
        &BLENDS,
        Some(current.css()),
        move |s, name, _| {
            let blend = blend(name);
            change(s, "Change effect", |effects| {
                effects.get_mut(index).is_some_and(|effect| {
                    match &mut effect.kind {
                        EffectKind::DropShadow(e) | EffectKind::InnerShadow(e) => e.blend = blend,
                        EffectKind::Shader(shader) => shader.blend = blend,
                        _ => return false,
                    }
                    true
                })
            });
        },
    )
}

fn progressive(index: usize, on: bool) -> El {
    let k = &*kit();
    let label = text(t("Progressive")).font(k.ty.ui).color(k.c.text_base);
    row()
        .h(CONTROL)
        .gap(8.)
        .items_center()
        .child(label.truncate().grow(1.).min_w(0.))
        .child(
            Switch::new(on)
                .key(format!("effect-progressive/{index}"))
                .label(t("Progressive"))
                .hide_label()
                .on_toggle(move |s: &mut Ink| {
                    change(s, "Change effect", |effects| {
                        let kind = effects.get_mut(index).map(|effect| &mut effect.kind);
                        let Some(EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur)) =
                            kind
                        else {
                            return false;
                        };
                        blur.progressive = (!on).then(Default::default);
                        true
                    });
                })
                .build(k),
        )
}

fn settings(s: &Ink, layer: &mut Vec<El>, index: usize, effect: &Effect, count: usize) -> El {
    let k = &*kit();
    let kinds = select(
        s,
        layer,
        "effect-kind",
        "",
        &KINDS,
        Some(name(&effect.kind)),
        move |s, kind, _| {
            change(s, "Change effect", |effects| {
                effects.get_mut(index).is_some_and(|effect| {
                    effect.kind = convert(&effect.kind, kind);
                    true
                })
            });
        },
    );
    let dial = |layer: &mut Vec<El>, dial, label, help| {
        linked(s, layer, Field::Effect(index, dial), label, help)
    };
    let mut body = vec![];
    match &effect.kind {
        EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
            body.push(pair(kinds, blend_picker(s, layer, index, shadow.blend)));
            let color = picker::color(s, layer, Field::Effect(index, Dial::Color));
            let opacity = build(
                s,
                Field::Effect(index, Dial::Opacity),
                "%",
                "Shadow opacity",
            );
            body.push(if is_tight() {
                col().gap(8.).child(color).child(opacity)
            } else {
                row()
                    .gap(4.)
                    .child(color.grow(1.).min_w(0.))
                    .child(opacity.w(74.))
            });
            body.push(pair(
                dial(layer, Dial::X, "X", "Shadow x"),
                dial(layer, Dial::Y, "Y", "Shadow y"),
            ));
            body.push(word_pair(
                dial(layer, Dial::Blur, "Blur", "Shadow blur"),
                dial(layer, Dial::Spread, "Spread", "Shadow spread"),
            ));
            body.extend(Follower::of(&effect.kind).and_then(|own| light::notice(s, own)));
        }
        EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) => {
            body.push(kinds);
            body.push(progressive(index, blur.progressive.is_some()));
            if blur.progressive.is_some() {
                body.push(word_pair(
                    dial(layer, Dial::Start, "Start", "Blur radius where it starts"),
                    dial(layer, Dial::Blur, "End", "Blur radius where it ends"),
                ));
                body.push(dial(
                    layer,
                    Dial::Angle,
                    "∠",
                    "Direction the blur changes in",
                ));
                body.push(word_pair(
                    dial(layer, Dial::From, "From %", "Where the change begins"),
                    dial(layer, Dial::To, "To %", "Where the change ends"),
                ));
            } else {
                body.push(dial(layer, Dial::Blur, "Radius", "Blur radius"));
            }
        }
        EffectKind::Shader(shader) => {
            body.push(kinds);
            body.push(word_pair(
                blend_picker(s, layer, index, shader.blend),
                build(
                    s,
                    Field::Effect(index, Dial::Opacity),
                    "%",
                    "Shader opacity",
                ),
            ));
            body.extend(shaders::settings(s, layer, Target::Effect(index), shader));
        }
        EffectKind::Glass(_) => {
            body.push(kinds);
            body.push(picker::color(s, layer, Field::Effect(index, Dial::Color)));
            body.push(word_pair(
                dial(layer, Dial::Depth, "Depth", "Width of the curved edge"),
                dial(
                    layer,
                    Dial::Refraction,
                    "Bend %",
                    "How far the edge bends the background",
                ),
            ));
            body.push(word_pair(
                dial(layer, Dial::Blur, "Frost", "Blur behind the glass"),
                dial(layer, Dial::Light, "Light %", "Strength of the lit edge"),
            ));
            body.push(word_pair(
                dial(
                    layer,
                    Dial::ColorSplit,
                    "Split %",
                    "How far the edge pulls colours apart",
                ),
                dial(
                    layer,
                    Dial::LightSpread,
                    "Spread %",
                    "How far the light reaches across the edge",
                ),
            ));
            body.push(light::notice(s, Follower::Glass).unwrap_or_else(|| {
                dial(layer, Dial::Angle, "∠", "Direction of the light")
            }));
        }
    }
    let mut order = row().gap(4.).justify_end();
    if index + 1 < count {
        order = order.child(mini(
            "effect-forward".into(),
            &glyphs::FORWARD,
            "Bring forward",
            move |s, _| swap(s, index, index + 1),
        ));
    }
    if index > 0 {
        order = order.child(mini(
            "effect-backward".into(),
            &glyphs::BACKWARD,
            "Send backward",
            move |s, _| swap(s, index, index - 1),
        ));
    }
    col()
        .key(format!("effect-settings/{index}"))
        .gap(8.)
        .pl(8.)
        .pb(4.)
        .border_sides([0., 0., 0., 1.], k.c.border_base)
        .children(body)
        .children((count > 1).then_some(order))
}
