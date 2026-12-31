//! The Effects section: an ordered list of effects on the selected layers.

use ink_model::{BlurEffect, Effect, EffectKind, Glass, ShadowEffect};
use rune::{El, col, el, row, text};

use super::{
    act,
    field::{self, Dial, Field, build, linked},
    glyphs,
    light::{self, Follower},
    paints::{BLENDS, blend, eye, note},
    picker,
    rows::{self, Entry},
    shaders::{self, Target},
    stack::edit_effects,
};
use crate::{
    icons,
    settings::t,
    state::Ink,
    theme::kit,
    widgets::{CONTROL, is_tight, keyboard_button, mini, pair, section, word_pair},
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
    if kind == name(old) {
        return old.clone();
    }
    let shadow = match old {
        EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => shadow.clone(),
        _ => ShadowEffect::default(),
    };
    let blur = match old {
        EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) => *blur,
        _ => BlurEffect::default(),
    };
    match kind {
        "glow" => EffectKind::DropShadow(ShadowEffect {
            x: 0.,
            y: 0.,
            blur: 16.,
            spread: 2.,
            color: "#0A3BFF".into(),
            opacity: 0.8,
            ..ShadowEffect::default()
        }),
        "gray" | "sharpen" | "invert" => filter(kind),
        "inner_shadow" => EffectKind::InnerShadow(shadow),
        "layer_blur" => EffectKind::LayerBlur(blur),
        "backdrop_blur" => EffectKind::BackdropBlur(blur),
        "shader" => EffectKind::Shader(shaders::starter()),
        "glass" => EffectKind::Glass(Glass::default()),
        _ => EffectKind::DropShadow(shadow),
    }
}

fn filter(kind: &str) -> EffectKind {
    let formula = match kind {
        "gray" => "vec3(dot(src.rgb, vec3(0.2126, 0.7152, 0.0722)))",
        "invert" => "vec3(1.0) - src.rgb",
        _ => {
            "clamp(5.0 * src.rgb
            - texture(uLayer, uv + vec2(px.x, 0.0)).rgb
            - texture(uLayer, uv - vec2(px.x, 0.0)).rgb
            - texture(uLayer, uv + vec2(0.0, px.y)).rgb
            - texture(uLayer, uv - vec2(0.0, px.y)).rgb, 0.0, 1.0)"
        }
    };
    EffectKind::Shader(ink_model::Shader::from_glsl(&format!(
        "void mainImage(out vec4 color, in vec2 point) {{
            vec2 px = vec2(1.0) / iResolution.xy;
            vec2 uv = point * px;
            vec4 src = texture(uLayer, uv);
            color = vec4({formula}, src.a);
        }}"
    )))
}

fn change(s: &mut Ink, label: &str, edit: impl Fn(&mut Vec<Effect>) -> bool) {
    act(s, label, |s, ids| edit_effects(s, ids, edit));
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> El {
    let more = s.ext.appearance.more;
    let advanced = mini(
        "effects-more".into(),
        &icons::MORE,
        "More effects",
        move |s, _| {
            s.finish_drafts();
            rows::reveal("Effects");
            s.ext.appearance.more = !more;
        },
    )
    .expanded(more);
    let add = mini("add-effect".into(), &icons::PLUS, "Add effect", |s, _| {
        rows::reveal("Effects");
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
    // Keep the trigger in place while the canvas previews differently sized effect sections.
    let shown = if matches!(s.ext.appearance.tile, Some(("effect-kind", _))) {
        s.committed()
    } else {
        s.shown()
    };
    let nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let mut all = nodes.map(ink_model::Node::effect_list);
    let first = all.next().unwrap_or_default();
    let kinds = |effects: &[Effect]| effects.iter().map(|e| name(&e.kind)).collect::<Vec<_>>();
    if !all.all(|other| kinds(&other) == kinds(&first)) {
        let message = note(t("These layers have different effects."));
        return section("Effects", vec![advanced, add], vec![message]);
    }
    let mut body = vec![];
    if (more || s.ext.appearance.effect.is_some())
        && (!first.is_empty() || crate::design::has_effect_styles(s))
    {
        body.push(crate::design::style_picker(
            s,
            layer,
            ink_model::StyleKind::Effects,
        ));
    }
    for (index, effect) in first.iter().enumerate().rev() {
        body.push(line(s, index, effect, first.len() > 1));
        if s.ext.appearance.effect == Some(index) {
            body.push(settings(s, layer, index, effect, first.len()));
        }
    }
    section("Effects", vec![advanced, add], body)
}

fn line(s: &Ink, index: usize, effect: &Effect, reorderable: bool) -> El {
    let k = &*kit();
    let open = s.ext.appearance.effect == Some(index);
    let toggle = move |s: &mut Ink| {
        s.finish_drafts();
        s.ext.appearance.effect = (!open).then_some(index);
    };
    let entry = Entry::Effect(index);
    let label = crate::design::effect_label(effect);
    let visible = effect.visible;
    let same_visibility = s.selection.iter().skip(1).all(|id| {
        s.shown()
            .node(id)
            .and_then(|n| n.effect_list().get(index).map(|other| other.visible))
            == Some(visible)
    });
    let shown = visible && same_visibility;
    let read = |dial| field::shared(s, Field::Effect(index, dial));
    let (summary, amount) = match effect.kind {
        EffectKind::DropShadow(_) | EffectKind::InnerShadow(_) => {
            let parts = [Dial::X, Dial::Y, Dial::Blur]
                .into_iter()
                .map(read)
                .collect::<Option<Vec<_>>>();
            (parts.map(|values| values.join(" ")), Some(Dial::Opacity))
        }
        EffectKind::LayerBlur(_) | EffectKind::BackdropBlur(_) => (read(Dial::Blur), None),
        EffectKind::Glass(_) => (read(Dial::Blur), Some(Dial::Light)),
        EffectKind::Shader(_) => (Some(String::new()), Some(Dial::Opacity)),
    };
    let summary = summary.as_deref().unwrap_or(t("Mixed"));
    let icon = if matches!(
        effect.kind,
        EffectKind::DropShadow(_) | EffectKind::InnerShadow(_)
    ) {
        el().size(18., 18.)
            .child(
                el().absolute(6., 6.)
                    .size(11., 11.)
                    .fill(k.c.text_base.alpha(0.25)),
            )
            .child(el().absolute(1., 1.).size(11., 11.).fill(k.c.text_base))
    } else {
        icons::icon(&icons::LAYERS, 16.).color(k.c.icon_muted)
    };
    let title = rows::title(
        entry,
        format!("effect-name/{index}"),
        t(label),
        open,
        visible,
        reorderable,
        toggle,
    );
    let visibility = eye(format!("effect-eye/{index}"), shown, move |s| {
        change(s, "Change effect", |effects| {
            effects.get_mut(index).is_some_and(|effect| {
                effect.visible = !shown;
                true
            })
        });
    });
    let remove = mini(
        format!("effect-remove/{index}"),
        &icons::MINUS,
        "Remove effect",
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
    );
    rows::line(s, entry, format!("effect/{index}"))
        .child(keyboard_button(
            row()
                .key(format!("effect-fold/{index}"))
                .role("button")
                .label(t("Effect settings"))
                .expanded(open)
                .size(22., 28.)
                .center()
                .on_press(toggle)
                .child(icon.opacity(if visible { 1. } else { 0.5 })),
        ))
        .child(title)
        .child(rows::actions(summary, shown, visibility, remove))
        .children(amount.map(|dial| {
            let value =
                read(dial).map_or_else(|| t("Mixed").to_owned(), |value| format!("{value}%"));
            row()
                .w(51.)
                .justify_end()
                .child(text(value).font(k.ty.mono).color(k.c.text_muted).truncate())
        }))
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
    super::tiles::choose(
        s,
        layer,
        "effect-blend",
        "",
        &BLENDS,
        Some(current.css()),
        "Change effect",
        move |s, ids, name| {
            let blend = blend(name);
            edit_effects(s, ids, |effects| {
                effects.get_mut(index).is_some_and(|effect| {
                    match &mut effect.kind {
                        EffectKind::DropShadow(e) | EffectKind::InnerShadow(e) => e.blend = blend,
                        EffectKind::Shader(shader) => shader.blend = blend,
                        _ => return false,
                    }
                    true
                })
            })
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
            crate::widgets::switch(on, t("Progressive"))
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
                .build()
                .key(format!("effect-progressive/{index}")),
        )
}

fn settings(s: &Ink, layer: &mut Vec<El>, index: usize, effect: &Effect, count: usize) -> El {
    let k = &*kit();
    let kinds = super::tiles::choose(
        s,
        layer,
        "effect-kind",
        "",
        &KINDS,
        Some(name(&effect.kind)),
        "Change effect",
        move |s, ids, kind| {
            edit_effects(s, ids, |effects| {
                effects.get_mut(index).is_some_and(|effect| {
                    effect.kind = convert(&effect.kind, kind);
                    true
                })
            })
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
                "Shadow strength",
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
                    "Shader strength",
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
            body.push(
                light::notice(s, Follower::Glass)
                    .unwrap_or_else(|| dial(layer, Dial::Angle, "∠", "Direction of the light")),
            );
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
