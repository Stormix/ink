use super::{
    act,
    field::Field,
    handles, images,
    shader_links::{self, Setting},
    paints::{button, note},
    picker, send, shader_author, shader_cost,
    stack::{Spot, Stack, edit_effects, edit_paint, paint},
};
use crate::{
    inspector,
    overlay::number,
    state::{Ink, Shown, new_id},
    theme::kit,
    widgets::{CONTROL, pair},
};
use ink_model::{Command, EffectKind, Shader, ShaderValue, Source};
use ink_scene::EffectList;
use rune::{ClipboardContent, El, FileDialogOptions, Tx, row, text};
use rune_kit::{Slider, Switch};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Paint(Spot),
    Effect(usize),
}

impl Target {
    /// Counts from 1, like the lists in the inspector.
    fn place(self) -> (EffectList, usize) {
        match self {
            Self::Paint(Spot { stack: Stack::Fill, index }) => (EffectList::Fill, index + 1),
            Self::Paint(Spot { stack: Stack::Stroke, index }) => (EffectList::Stroke, index + 1),
            Self::Effect(index) => (EffectList::Effect, index + 1),
        }
    }

    pub fn source(self, shown: &Shown, id: &str) -> Option<Source> {
        match self {
            Self::Paint(spot) => Some(paint(shown, id, spot)?.source),
            Self::Effect(i) => match &shown.node(id)?.effect_list().get(i)?.kind {
                EffectKind::Shader(shader) => Some(Source::Shader {
                    shader: shader.clone(),
                }),
                _ => None,
            },
        }
    }

    pub fn edit(self, s: &Ink, ids: &[String], edit: impl Fn(&mut Shader) -> bool) -> Vec<Command> {
        match self {
            Self::Paint(spot) => edit_paint(s, ids, spot, |paint, _| match &mut paint.source {
                Source::Shader { shader } => edit(shader),
                _ => false,
            }),
            Self::Effect(i) => edit_effects(s, ids, |effects| {
                match effects.get_mut(i).map(|e| &mut e.kind) {
                    Some(EffectKind::Shader(shader)) => edit(shader),
                    _ => false,
                }
            }),
        }
    }
}

pub fn starter() -> Shader {
    Shader::from_glsl(
        r#"precision highp float;
/** @label Strength @default 0.5 @min 0 @max 1 */
uniform float strength;
/** @label Tint @default #687CF1 */
uniform vec3 tint;
/** @label Invert @type switch @default 0 */
uniform float invert;
/** @label Center @default 0.5,0.5 */
uniform vec2 center;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;
    float light = 1.0 - smoothstep(0.0, 0.8, length(uv - center));
    vec3 base = mix(tint, vec3(1.0), light * strength);
    fragColor = vec4(mix(base, vec3(1.0) - base, invert), 1.0);
}"#,
    )
}

fn paste(s: &mut Ink, target: Target, tx: &mut Tx) {
    s.finish_drafts();
    let (tab, ids, revision) = (s.tab_id, s.selection.clone(), s.revision());
    tx.read_clipboard(move |s: &mut Ink, content: &ClipboardContent, _| {
        if s.tab_id != tab || s.selection != ids {
            return;
        }
        let code = content.text().trim();
        if code.len() > ink_model::MAX_SHADER_BYTES
            || !(code.contains("main") && code.contains("void"))
        {
            return s.say(
                "Couldn’t paste shader",
                "Copy a GLSL fragment with main or mainImage, up to 64 KiB",
            );
        }
        let next = Shader::from_glsl(code);
        let followed = shader_links::followed(s, target, &ids);
        let commands = target.edit(s, &ids, |shader| {
            let mut replace = next.clone();
            shader_links::carry(shader, &mut replace, &followed);
            replace.mask.clone_from(&shader.mask);
            replace.fallback.clone_from(&shader.fallback);
            replace.images.clone_from(&shader.images);
            replace.blend = shader.blend;
            replace.opacity = shader.opacity;
            replace.detail = shader.detail;
            *shader = replace;
            true
        });
        if !commands.is_empty() {
            s.apply_from(revision, "Paste shader", commands);
        }
    })
}

fn choose(s: &mut Ink, target: Target, channel: Option<usize>, tx: &mut Tx) {
    s.finish_drafts();
    let (tab, ids, revision) = (s.tab_id, s.selection.clone(), s.revision());
    let options = FileDialogOptions {
        title: if channel.is_some() {
            "Shader image"
        } else {
            "Shader mask"
        }
        .into(),
        filters: vec![(
            "Images".into(),
            ["png", "jpg", "jpeg", "webp"].map(String::from).to_vec(),
        )],
        ..Default::default()
    };
    tx.open_file(options, move |s: &mut Ink, answer, _| {
        if s.tab_id != tab || s.selection != ids {
            return;
        }
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => return s.fail("The file dialog couldn’t open", e.to_string()),
        };
        let asset = match images::read(&path) {
            Ok(asset) => asset,
            Err(e) => return s.fail("The image couldn’t be used", e),
        };
        let id = new_id("asset");
        let mut commands = target.edit(s, &ids, |shader| {
            if let Some(i) = channel {
                return shader.set_channel(i, id.clone());
            } else {
                shader.set_mask(Some(id.clone()));
            }
            true
        });
        if !commands.is_empty() {
            commands.insert(0, Command::PutAsset { id, asset });
            s.apply_from(revision, "Set shader image", commands);
        }
    })
}

fn apply_preset(s: &mut Ink, target: Target, preset: &ink_model::ShaderPreset) {
    let source = preset.shader();
    act(s, "Choose shader preset", |s, ids| {
        target.edit(s, ids, |shader| {
            if shader.preset().is_some_and(|p| p.id == preset.id) {
                return false;
            }
            let mut next = source.clone();
            next.mask.clone_from(&shader.mask);
            next.blend = shader.blend;
            next.opacity = shader.opacity;
            next.detail = shader.detail;
            *shader = next;
            true
        })
    });
}

fn library(s: &Ink, layer: &mut Vec<El>, target: Target, shader: &Shader) -> Vec<El> {
    use crate::widgets::select;
    use ink_model::SHADER_PRESETS;

    let current = shader.preset();
    let category = current.map_or("", |p| p.category);
    let mut groups = Vec::new();
    if current.is_none() {
        groups.push(("", "Custom"));
    }
    for p in SHADER_PRESETS {
        if groups.last() != Some(&(p.category, p.category)) {
            groups.push((p.category, p.category));
        }
    }
    let mut rows = vec![select(
        s, layer, "shader-category", "Category", &groups, Some(category),
        move |s, group, _| {
            if group != category && let Some(p) = SHADER_PRESETS.iter().find(|p| p.category == group) {
                apply_preset(s, target, p);
            }
        },
    )];
    if let Some(current) = current {
        let choices: Vec<_> = SHADER_PRESETS.iter()
            .filter(|p| p.category == category)
            .map(|p| (p.id, p.name))
            .collect();
        rows.push(select(
            s, layer, "shader-preset", "Preset", &choices, Some(current.id),
            move |s, id, _| {
                if let Some(p) = SHADER_PRESETS.iter().find(|p| p.id == id) {
                    apply_preset(s, target, p);
                }
            },
        ));
    }
    rows
}

pub fn settings(s: &Ink, layer: &mut Vec<El>, target: Target, shader: &Shader) -> Vec<El> {
    let k = &*kit();
    let has_mask = shader.mask.is_some();
    let mut rows = library(s, layer, target, shader);
    rows.push(
        pair(
            button(
                format!("shader-paste/{target:?}"),
                "Paste GLSL",
                move |s, tx| paste(s, target, tx),
            ),
            button(
                format!("shader-mask/{target:?}"),
                if has_mask { "Clear mask" } else { "Mask…" },
                move |s, tx| {
                    if has_mask {
                        act(s, "Clear shader mask", |s, ids| {
                            target.edit(s, ids, |shader| {
                                shader.set_mask(None);
                                true
                            })
                        });
                    } else {
                        choose(s, target, None, tx)
                    }
                },
            ),
        )
        .gap(8.),
    );
    rows.extend(shader_author::rows(s, target, shader));
    rows.extend(shader_cost::rows(s, layer, target, shader));
    rows.extend(crate::exports::effect_rows(s, target.place(), shader));
    let code = shader.pen_ref()["code"]
        .as_str()
        .or(shader.linked_code.as_deref())
        .unwrap_or_default();
    for i in 0..ink_model::MAX_SHADER_IMAGES {
        let name = format!("iChannel{i}");
        if shader.image_uniforms.get(i).is_some()
            || (shader.image_uniforms.is_empty() && code.contains(&name))
        {
            let title = shader.image_uniforms.get(i).unwrap_or(&name);
            rows.push(button(
                format!("shader-channel/{target:?}/{i}"),
                &format!("{title}…"),
                move |s, tx| choose(s, target, Some(i), tx),
            ));
        }
    }
    if s.selection.len() != 1 {
        rows.push(note("Select one layer to edit shader settings."));
        return rows;
    }
    for (index, control) in shader.controls().into_iter().enumerate() {
        let name = control.name;
        let key = format!("shader/{target:?}/{name}");
        let label = control.label;
        let line = row().h(CONTROL).gap(6.).items_center().child(
            text(label.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        );
        rows.push(match control.value {
            ShaderValue::Number {
                value,
                min,
                max,
                step,
            } => {
                let slider = Slider::new(key, value)
                    .range(min..=max)
                    .step(step)
                    .label(label)
                    .hide_label()
                    .value_text(number(value))
                    .width(82.)
                    .on_change(move |s: &mut Ink, value, done| {
                        let ids = inspector::grab(s).ids;
                        let commands =
                            target.edit(s, &ids, |shader| shader.set_uniform(&name, json!(value)));
                        send(s, "Change shader setting", commands, done);
                    })
                    .build(k);
                let shown = text(number(value))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .w(40.)
                    .truncate();
                let field = Field::Setting(target, index, Setting::Number);
                shader_links::control(s, layer, line, field, |link| {
                    let line = row().gap(6.).items_center();
                    line.child(slider).child(shown).child(link)
                })
            }
            ShaderValue::Color(_) => {
                line.child(picker::color(s, layer, Field::ShaderColor(target, index)).w(122.))
            }
            ShaderValue::Switch(on) => {
                let switch = Switch::new(on)
                    .key(key)
                    .label(label)
                    .hide_label()
                    .on_toggle(move |s: &mut Ink| {
                        act(s, "Change shader setting", |s, ids| {
                            target.edit(s, ids, |shader| {
                                shader.set_uniform(&name, json!(u8::from(!on)))
                            })
                        })
                    })
                    .build(k);
                let field = Field::Setting(target, index, Setting::Switch);
                shader_links::control(s, layer, line, field, |link| {
                    row().gap(6.).items_center().child(switch).child(link)
                })
            }
            ShaderValue::Point(_) => rune::col()
                .w_full()
                .gap(8.)
                .child(line.child(handles::point_toggle(s, target, index, key)))
                .child(shader_links::coordinates(s, layer, target, index)),
        })
    }
    rows
}
