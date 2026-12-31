use super::{
    Review,
    panel::{caption, disclosure, layer_row},
    pictures::Gallery,
    toggle_part, values,
};
use crate::{
    geometry::union,
    icons::{self, icon},
    settings::{t, tf, tn},
    state::Ink,
    theme::{kit, space::ROW},
    wet,
    widgets::keyboard_button,
};
use ink_engine::{LayerChange, LayerKind};
use ink_model::Rect;
use rune::{El, ElementShader, Image, Live, ShaderSpec, SurfaceFit, Tx, col, el, row, text};
use std::{collections::BTreeMap, sync::OnceLock};

const HEIGHT: f32 = 62.;
const INDENT: f32 = 26.;

pub(super) struct Level {
    fill: wet::Spring,
    count: f32,
    live: Live<[f32; 4]>,
    at: Option<f64>,
}

impl Level {
    pub fn new() -> Self {
        Self {
            fill: wet::Spring::new(1., [70., 9.]),
            count: 1.,
            live: Live::new([1., 0., 0., 0.]),
            at: None,
        }
    }

    pub fn set(&mut self, taken: usize, total: usize) {
        self.count = total.max(1) as f32;
        self.fill.goal = taken as f32 / self.count;
        if crate::settings::reduced_motion() {
            self.fill.at = self.fill.goal;
            self.fill.speed = 0.;
            self.live.snap([self.fill.goal, 0., 0., 0.]);
        }
    }

    pub fn poll(&mut self, now: f64, tx: &mut Tx) {
        let dt = (now - self.at.unwrap_or(now)).clamp(0., 0.05) as f32;
        if !self.fill.step(dt, 0.001) {
            self.at = None;
            return;
        }
        self.at = Some(now);
        let wave = if crate::settings::reduced_motion() {
            0.
        } else {
            (self.fill.speed.abs() * self.count * 4.).min(10.) + 1.4
        };
        self.live.snap([self.fill.at, wave, (now % 60.) as f32, 0.]);
        tx.wake_at(now);
    }
}

pub(super) fn take(review: &Review, label: &str, enabled: bool) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let k = &*kit();
    let mut button = row()
        .key(format!("chat/apply/{}", review.key()))
        .role("button")
        .label(label)
        .h(36.)
        .w(0.)
        .min_w(0.)
        .grow(1.)
        .center()
        .fill(k.c.bg_button_neutral);
    if let Some(ink) = crate::theme::ink().wet
        && !review.choices.selected.is_empty()
    {
        button = button.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .inert()
                .shader(
                    ElementShader::new(
                        SPEC.get_or_init(|| ShaderSpec::new(include_str!("take.wgsl"))),
                    )
                    .live_vec4(&review.take.live)
                    .uniform_color(ink.deep)
                    .uniform_color(ink.blue)
                    .uniform_color(ink.edge),
                ),
        );
    }
    let color = if review.choices.selected.is_empty() {
        k.c.text_muted
    } else {
        rune::Color::WHITE
    };
    button = button.child(text(label).font(k.ty.ui_medium).color(color).truncate());
    if enabled {
        keyboard_button(k.interactive(button)).on_press(super::commit)
    } else {
        button.disabled(true)
    }
}

fn crop(image: &Image, frame: Rect, area: Rect, width: f32, label: &str) -> El {
    let pad = (area.width.max(area.height) * 0.06).max(4.);
    let scale = (width / (area.width + pad * 2.)).min(HEIGHT / (area.height + pad * 2.));
    let x = width / 2. - (area.x - frame.x + area.width / 2.) * scale;
    let y = HEIGHT / 2. - (area.y - frame.y + area.height / 2.) * scale;
    el().size(width, HEIGHT)
        .role("img")
        .label(label)
        .clip_soft(0.)
        .fill(kit().c.layer_01)
        .child(
            el().absolute(x, y)
                .size(frame.width * scale, frame.height * scale)
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        )
}

fn pair(gallery: &Gallery, ids: &[String], width: f32, on: bool) -> Option<El> {
    let area = union(ids.iter().filter_map(|id| gallery.layers.get(id).copied()))?;
    let width = ((width - 4. * ROW - INDENT - 26.) / 2.).floor().max(1.);
    let [before, after] = &gallery.images;
    Some(
        row()
            .w_full()
            .pl(INDENT)
            .items_center()
            .justify_between()
            .child(
                crop(before, gallery.area, area, width, t("Before")).opacity(if on {
                    0.45
                } else {
                    1.
                }),
            )
            .child(icon(&icons::CHEVRON_RIGHT, 12.).color(kit().c.icon_muted))
            .child(
                crop(after, gallery.area, area, width, t("Proposed")).opacity(if on {
                    1.
                } else {
                    0.45
                }),
            ),
    )
}

fn tick(key: &str, on: bool, mixed: bool) -> El {
    let k = &*kit();
    let glyph = if mixed { &icons::MINUS } else { k.glyph.check };
    let frame = row().size(16., 16.).shrink_by(0.).center();
    let frame = if on || mixed {
        frame
    } else {
        frame.border(1., k.c.icon_muted)
    };
    frame
        .children(wet::level(key.to_owned(), on || mixed, 16.))
        .children((on || mixed).then(|| icon(glyph, 12.).color(rune::Color::WHITE)))
}

fn summary(layer: &LayerChange) -> El {
    let k = &*kit();
    if layer.kind != LayerKind::Changed || layer.properties.is_empty() {
        return caption(values::summary(layer)).wrap_anywhere();
    }
    let mut body = col().w_full().gap(3.);
    for prop in &layer.properties {
        if prop.field == "layout" || prop.field.starts_with("design.bindings.") {
            body = body.children(
                values::details(prop)
                    .into_iter()
                    .map(|line| caption(line).font(k.ty.mono).wrap_anywhere()),
            );
            continue;
        }
        let word = |label: String| {
            text(&label)
                .font(k.ty.mono.lh(14.))
                .w(0.)
                .grow(1.)
                .truncate()
                .help_when_truncated(label)
        };
        body = body.child(
            row()
                .w_full()
                .gap(12.)
                .child(word(values::field(&prop.field)).color(k.c.text_muted))
                .child(word(values::value(&prop.field, prop.before.as_ref())).color(k.c.text_muted))
                .child(word(values::value(&prop.field, prop.after.as_ref()))),
        );
    }
    body
}

pub(super) fn list(s: &Ink, review: &Review, mut list: El) -> El {
    let k = &*kit();
    let layers: BTreeMap<_, _> = review.set.layers().map(|l| (l.id.as_str(), l)).collect();
    for ids in &review.parts {
        let first = layers[ids[0].as_str()];
        if review.choices.blocked.contains(&first.id) {
            list = list.child(layer_row(s, review, first, false));
            continue;
        }
        let n = ids.iter().filter(|id| review.choices.checked(id)).count();
        let on = n == ids.len();
        let mixed = !on && n != 0;
        let linked = ids
            .iter()
            .any(|id| !layers[id.as_str()].dependencies.is_empty());
        let label = match ids.len() {
            1 => first.name.clone(),
            2 => tf("{0} and {1}", &[&first.name, &layers[ids[1].as_str()].name]),
            count => tf("{0} and {1} more", &[&first.name, &(count - 1).to_string()]),
        };
        let status = if mixed {
            tf("{0} of {1}", &[&n.to_string(), &ids.len().to_string()])
        } else if on {
            tf("{0}’s", &[&review.author])
        } else {
            t("Yours").to_owned()
        };
        let id = first.id.clone();
        let key = format!("changes/part/{}/{id}", review.key());
        let control = keyboard_button(
            k.interactive(
                row()
                    .key(&key)
                    .w_full()
                    .h(32.)
                    .items_center()
                    .gap(10.)
                    .role("checkbox")
                    .label(&label)
                    .description(tf("{0}, {1}", &[&review.author, &values::summary(first)]))
                    .checked(on)
                    .a11y_value(&status)
                    .child(tick(&key, on, mixed))
                    .child(
                        text(&label)
                            .font(k.ty.ui_medium)
                            .min_w(0.)
                            .grow(1.)
                            .truncate()
                            .help_when_truncated(&label),
                    )
                    .child(
                        caption(&status)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .help_when_truncated(status),
                    ),
            ),
        )
        .on_press(move |s: &mut Ink| toggle_part(s, &id));
        let mut item = col()
            .key(format!("changes/part-row/{}", first.id))
            .w_full()
            .px(ROW)
            .pb(7.)
            .gap(5.)
            .shrink_by(0.)
            .on_hover_change({
                let id = first.id.clone();
                move |s: &mut Ink, on, _| {
                    if let Some(review) = super::edit(s) {
                        if on {
                            review.pointed = Some(id.clone());
                        } else if review.pointed.as_ref() == Some(&id) {
                            review.pointed = None;
                        }
                    }
                }
            })
            .child(control)
            .children(
                review
                    .gallery
                    .as_ref()
                    .and_then(|g| pair(g, ids, s.place().right_width, on)),
            );
        if !linked {
            item = item.child(summary(first).pl(INDENT).pt(3.));
        }
        if ids.len() > 1 {
            let key = format!("changes/members/{}", first.id);
            let open = review.expanded.contains(&key);
            let label = if linked {
                t("Linked layers")
            } else {
                t("Choose layers")
            };
            item = item.child(disclosure(
                key,
                label,
                tn(ids.len(), "{0} layer", "{0} layers"),
                open,
            ));
            if open {
                item = item.children(
                    ids.iter()
                        .map(|id| layer_row(s, review, layers[id.as_str()], true)),
                );
            }
        }
        list = list.child(item);
    }
    list
}
