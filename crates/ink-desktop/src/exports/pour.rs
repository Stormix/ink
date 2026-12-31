//! Compare the actual encodings of one selection. Only measure while the menu is visible.

use std::sync::OnceLock;

use ink_scene::{PictureStep, film::Cancel};
use rune::{
    Color, El, ElementShader, LiveRegion, ScrollSpec, ShaderSpec, SurfaceFit, Tx, col, el, row,
    text,
};
use rune_kit::{ButtonVariant, Placement, Popover, SegmentedControl, headless::Slider};

use super::{
    Background, Copy, Format, ImageStatus, ImageStep, Key, Output, SCALES, cancel_image, copy,
    export_image, footer::bytes, image_preview, image_status, preview_key, running,
};
use crate::{
    icons::{self, icon},
    link::guard,
    settings::{Action, t, tf, tn},
    state::{Ink, Open},
    theme::{
        ink, kit,
        space::{EDGE, FIELD, ROW},
    },
    wet::{self, Pours as _},
    widgets::{Button, keyboard_button, slider},
};

pub(super) const KEY: &str = "export-menu";
const OPTIONS: &str = "export-options-menu";
const WIDTH: f32 = 276.;
const PICTURE: [f32; 2] = [260., 138.];
const TANK: [f32; 2] = [34., 62.];
const FORMATS: [Format; 5] = [
    Format::Png,
    Format::WebP,
    Format::Jpeg,
    Format::Svg,
    Format::Pdf,
];

type Measurement = Result<Option<usize>, String>;
type Files = [(Format, Measurement); FORMATS.len()];

#[derive(Default)]
pub(super) struct State {
    requested: Option<Key>,
    due: f64,
    active: Option<Cancel>,
    files: Option<Files>,
}

pub(super) fn visible(s: &Ink) -> bool {
    matches!(s.open, Some(Open::Select(KEY | OPTIONS))) && ink().wet.is_some()
}

fn comparison_key(s: &Ink) -> Option<Key> {
    let mut key = preview_key(s)?;
    // Choosing another format changes the thumbnail but keeps all measurements.
    key.format = None;
    Some(key)
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) {
    let open = visible(s);
    if !open && s.ext.exports.pour.requested.is_none() {
        return;
    }
    let key = comparison_key(s);
    let state = &mut s.ext.exports.pour;
    if !open && key == state.requested {
        return;
    }
    let key = open.then_some(key).flatten();
    if key != state.requested {
        if let Some(cancel) = &state.active {
            cancel.cancel();
        }
        state.requested = key.clone();
        state.files = None;
        state.due = now + 0.45;
    }
    let Some(key) = key else { return };
    if state.files.is_some() || state.active.is_some() {
        return;
    }
    if now < state.due {
        tx.wake_at(state.due);
        return;
    }
    measure(s, key);
}

fn measure(s: &mut Ink, key: Key) {
    // Let the inspector's thumbnail finish first. Never encode all three rasters in parallel.
    let selected = super::image_key(s);
    let preview = s.ext.exports.previews.get_mut().read(&selected);
    let previous = s.ext.exports.pour.files.clone();
    if preview.is_none() && previous.is_none() {
        return;
    }
    let cancel = Cancel::default();
    s.ext.exports.pour.active = Some(cancel.clone());
    let document = s.committed().document.clone();
    let scene = s.committed().scene.clone();
    let look = key.look;
    let selection = key.ids.clone();
    s.link.run(
        move || {
            let ids = selection.iter().map(String::as_str).collect::<Vec<_>>();
            FORMATS.map(|format| {
                let measured = guard(|| {
                    if cancel.is_cancelled() {
                        return Ok(None);
                    }
                    if let Some(files) = &previous
                        && let Some((_, Ok(Some(n)))) =
                            files.iter().find(|(kind, _)| *kind == format)
                    {
                        return Ok(Some(*n));
                    }
                    if format == Format::Pdf {
                        let pdf =
                            ink_scene::deck::pdf(&document, &scene, &selection, look.scale.max(2.))
                                .map_err(anyhow::Error::msg)?;
                        return Ok(Some(pdf.bytes.len()));
                    }
                    let Some(image) = format.image() else {
                        let svg = look
                            .svg(&document, &scene, &ids)
                            .map_err(anyhow::Error::msg)?;
                        return Ok(Some(svg.markup.len()));
                    };
                    if selected.format == Some(image)
                        && let Some(preview) = &preview
                        && previous.is_none()
                    {
                        return preview
                            .as_ref()
                            .map(|p| p.bytes)
                            .map_err(|why| anyhow::anyhow!("{why}"));
                    }
                    let pixels = ink_scene::picture_size(&scene, &ids, image, look.scale)
                        .map_err(anyhow::Error::msg)?;
                    if previous.is_none() && !super::image::auto_measure(pixels) {
                        return Ok(None);
                    }
                    look.raster_bytes(&scene, &ids, image, &cancel).map(Some)
                });
                (format, measured.map_err(|why| why.to_string()))
            })
        },
        move |s, files, _| {
            let state = &mut s.ext.exports.pour;
            if state.active.take().is_some_and(|job| !job.is_cancelled())
                && state.requested.as_ref() == Some(&key)
            {
                state.files = Some(files);
            }
        },
    );
}

fn checks() -> El {
    const SIDE: f32 = 8.;
    let across = (PICTURE[0] / SIDE).ceil() as usize;
    let down = (PICTURE[1] / SIDE).ceil() as usize;
    let color = kit().c.layer_02;
    let light = (0..down).flat_map(|y| (y % 2..across).step_by(2).map(move |x| (x, y)));
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .inert()
        .shape(light.fold(rune::Shape::new(), |shape, (x, y)| {
            shape.rect([x as f32 * SIDE, y as f32 * SIDE, SIDE, SIDE], color)
        }))
}

fn choose(s: &mut Ink, set: impl FnOnce(&mut super::State)) {
    if !running(s) {
        let state = &mut s.ext.exports;
        state.last = None;
        state.output = Output::Image;
        state.batch.open = false;
        set(state);
    }
}

fn level(motion: [f32; 4], [deep, blue, edge]: [Color; 3]) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("level.wgsl")));
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .inert()
        .shader(
            ElementShader::new(spec.clone())
                .uniform_vec4(motion)
                .uniform_color(deep)
                .uniform_color(blue)
                .uniform_color(edge),
        )
}

fn tanks(s: &Ink, files: &[(Format, Measurement)]) -> El {
    let k = &*kit();
    let size = |f| {
        files
            .iter()
            .find(|(format, _)| *format == f)
            .map(|(_, file)| file)
    };
    let most = files
        .iter()
        .filter_map(|(_, file)| file.as_ref().ok().copied().flatten())
        .max()
        .unwrap_or(1)
        .max(1);
    row()
        .w_full()
        .role("radiogroup")
        .label(t("Format"))
        .focus_group()
        .focus_follows()
        .h(120.)
        .children(FORMATS.map(|format| {
            let on = format == s.ext.exports.format;
            let file = size(format);
            let weight = match file {
                None => "…".into(),
                Some(Ok(Some(n))) => bytes(*n).replace(' ', ""),
                _ => "—".into(),
            };
            let description = match file {
                Some(Err(why)) => why.as_str(),
                Some(Ok(None)) => t("Choose Measure file sizes to compare large images"),
                None => t("Measuring…"),
                _ => &weight,
            };
            // Square-root scaling keeps small files visible alongside large ones.
            let goal = match file {
                Some(Ok(Some(n))) => (4. + (*n as f32 / most as f32).sqrt() * 50.).clamp(5., 56.),
                _ => 0.,
            };
            let colors = match ink().wet {
                Some(wet) if on => [wet.deep, wet.blue, wet.edge],
                _ => [k.c.border_strong; 3],
            };
            let key = format!("export/{}", format.name());
            let [front, speed, phase, _] = wet::level_front(key.clone(), goal, [75., 9.]);
            let wave = if crate::settings::reduced_motion() || goal == 0. {
                0.
            } else {
                (speed.abs() * 0.05).min(5.) + if on { 0.9 } else { 0. }
            };
            col()
                .key(key.clone())
                .grow(1.)
                .w(0.)
                .pt(8.)
                .pb(7.)
                .items_center()
                .fill(if on { ink().row } else { k.c.surface_raised })
                .hover(k.c.layer_02)
                .role("radio")
                .label(format.name())
                .description(description)
                .help(description)
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .keyboard_focus_only()
                .press_on_return()
                .focus_ring(1.5, -1., k.c.border_focus)
                .disabled(running(s))
                .on_press(move |s: &mut Ink| {
                    wet::kick_level(&key, -60.);
                    choose(s, |state| state.format = format);
                })
                .child(
                    el().size(TANK[0], TANK[1])
                        .fill(k.c.bg_deep)
                        .clip_soft(0.)
                        .child(level([front, wave, phase, 0.], colors)),
                )
                .child(
                    text(format.name())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .mt(5.),
                )
                .child(
                    text(weight)
                        .font(rune::TextStyle::new(10., 400.).mono().lh(13.))
                        .color(k.c.text_muted)
                        .mt(5.),
                )
        }))
}

fn line(id: &'static str, label: &str, glyph: &'static rune::Icon) -> El {
    let k = &*kit();
    let action = Action::find(id).expect("registered export action");
    let key = format!("export/{id}");
    let button = keyboard_button(
        row()
            .key(key.clone())
            .w_full()
            .h(32.)
            .px(8.)
            .gap(10.)
            .items_center()
            .role("button")
            .label(t(label))
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.open = None;
                action.perform(s, tx);
            })
            .child(icon(glyph, 16.).color(k.c.icon_muted))
            .child(
                text(t(label))
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .min_w(0.)
                    .truncate(),
            ),
    );
    wet::quiet(key, wet::From::Left, k.c.surface_raised, button)
}

fn measure_large(s: &Ink) -> El {
    let label = if s.ext.exports.pour.active.is_some() {
        t("Stop measuring")
    } else {
        t("Measure file sizes")
    };
    Button::new(label)
        .on_press(|s: &mut Ink| {
            if let Some(cancel) = &s.ext.exports.pour.active {
                cancel.cancel();
            } else if let Some(key) = comparison_key(s)
                && s.ext.exports.pour.requested.as_ref() == Some(&key)
            {
                measure(s, key);
            }
        })
        .build(&kit())
        .key("export/measure")
        .w_full()
        .mt(8.)
}

fn go(s: &Ink, name: &str, count: Option<usize>) -> El {
    let k = &*kit();
    let state = &s.ext.exports;
    let status = image_status(s);
    let saved = matches!(status, Some(ImageStatus::Saved { .. }));
    let goal = match state.running.as_ref().map(|run| run.step) {
        Some(Some(ImageStep::Writing { .. })) => 1.,
        Some(Some(ImageStep::Svg)) => 0.8,
        Some(Some(ImageStep::Picture(PictureStep::Drawing))) => 0.25,
        Some(Some(ImageStep::Picture(_))) => 0.6,
        Some(None) => 0.12,
        None if saved => 1.,
        None => 0.,
    };
    let [front, speed, phase, _] =
        wet::level_front("export/progress".to_owned(), goal * 204., [70., 14.]);
    let wave = if crate::settings::reduced_motion() {
        0.
    } else {
        (speed.abs() * 4. / 204. + 0.6).min(5.)
    };
    if let Some(run) = &state.running {
        let stopping = run.cancel.is_cancelled();
        let label = if stopping {
            t("Stopping…")
        } else {
            t("Stop exporting")
        };
        let detail = if stopping {
            label.to_owned()
        } else {
            tf("Making {0}", &[state.format.name()])
        };
        let mut stop = keyboard_button(
            row()
                .key("export/go")
                .role("button")
                .label(label)
                .description(&detail)
                .help(tf("Stop exporting {0}", &[&run.name]))
                .w_full()
                .h(36.)
                .center()
                .clip_soft(0.)
                .fill(ink().wet.map_or(k.c.bg_deep, |wet| wet.deep))
                .disabled(stopping)
                .on_press(cancel_image),
        );
        if let Some(wet) = ink().wet {
            stop = stop.child(level([front, wave, phase, -1.], [wet.blue; 3]));
        }
        return stop.child(
            text(detail)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .live_region(LiveRegion::Polite),
        );
    }
    if let Some(ImageStatus::Saved { bytes: n }) = status {
        let label = tf("Saved, {0}", &[&bytes(n)]);
        return row()
            .key("export/go")
            .role("button")
            .label(&label)
            .disabled(true)
            .w_full()
            .h(36.)
            .center()
            .clip_soft(0.)
            .fill(ink().wet.map_or(k.c.bg_deep, |wet| wet.deep))
            .children(
                ink()
                    .wet
                    .map(|wet| level([front, wave, phase, -1.], [wet.blue; 3])),
            )
            .child(
                text(label)
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .live_region(LiveRegion::Polite),
            );
    }
    let short;
    let name = if name.chars().nth(15).is_some() {
        short = format!("{}…", name.chars().take(14).collect::<String>());
        &short
    } else {
        name
    };
    let label = match status {
        Some(ImageStatus::Cancelled) => t("Export stopped").to_owned(),
        Some(ImageStatus::Failed { taken: true, .. }) => t("Choose another name…").to_owned(),
        _ => match count {
            Some(n) => tf("Export {0}, {1}", &[name, &bytes(n)]),
            None => tf("Export {0}", &[name]),
        },
    };
    Button::new(&label)
        .label_with(move |font, color| {
            text(&label)
                .font(font)
                .color(color)
                .min_w(0.)
                .truncate()
                .help_when_truncated(label)
        })
        .variant(ButtonVariant::Contrast)
        .disabled(running(s))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            s.settle_nudge();
            export_image(s, tx);
        })
        .build(k)
        .key("export/go")
        .w_full()
        .h(36.)
}

fn selection_name(s: &Ink) -> String {
    s.single()
        .and_then(|id| s.committed().node(id))
        .map(|node| node.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| tn(s.selection.len(), "{0} layer", "{0} layers"))
}

fn files(s: &Ink) -> &[(Format, Measurement)] {
    let state = &s.ext.exports;
    state
        .pour
        .files
        .as_ref()
        .filter(|_| state.pour.requested == comparison_key(s))
        .map_or(&[][..], |all| all.as_slice())
}

fn selected_file(s: &Ink) -> Option<&Measurement> {
    files(s)
        .iter()
        .find(|(format, _)| *format == s.ext.exports.format)
        .map(|(_, file)| file)
}

fn size_slider(s: &Ink) -> El {
    let k = &*kit();
    let scale = s.ext.exports.scale;
    let value = format!("{scale}×");
    let control = Slider::new("export/size", scale)
        .label(t("Image scale"))
        .value_text(value.clone())
        .range(1.0..=4.0)
        .step(1.)
        .on_change(|s: &mut Ink, scale, _| {
            let scale = scale.round().clamp(1., 4.);
            if s.ext.exports.scale != scale {
                choose(s, |state| state.scale = scale);
            }
        });
    row()
        .h(38.)
        .pt(6.)
        .items_center()
        .px(6.)
        .gap(10.)
        .child(text(t("Size")).font(k.ty.ui).color(k.c.text_muted))
        .child(slider(control).grow(1.).min_w(0.).disabled(running(s)))
        .child(
            row()
                .w(22.)
                .justify_end()
                .child(text(value).font(k.ty.mono).color(k.c.text_base)),
        )
}

fn background(s: &Ink) -> El {
    const OPTIONS: [Background; 3] = [Background::Clear, Background::Black, Background::White];
    let k = &*kit();
    let choice = SegmentedControl::new(
        &[t("Clear"), t("Black"), t("White")],
        OPTIONS
            .iter()
            .position(|option| *option == s.ext.exports.background),
    )
    .key("export/behind")
    .label(t("Background"))
    .width(None)
    .on_pick(|s: &mut Ink, index, _| choose(s, |state| state.background = OPTIONS[index]))
    .build(k)
    .disabled(running(s));
    row()
        .h(37.)
        .px(6.)
        .items_center()
        .gap(10.)
        .child(text(t("Behind")).font(k.ty.ui).color(k.c.text_muted))
        .child(choice.grow(1.).min_w(0.).h(29.))
}

fn grounded(node: &ink_model::Node) -> bool {
    let opaque = |color: &str| ink_model::parse_color(color).is_some_and(|s| s.len() == 7);
    node.kind == ink_model::Kind::Frame
        && node.opacity == 1.
        && node.radius == 0.
        && node.fills(node.width, node.height).iter().any(|paint| {
            paint.opacity == 1.
                && paint.pattern.is_none()
                && match &paint.source {
                    ink_model::Source::Solid { color } => opaque(color),
                    ink_model::Source::Gradient { stops, .. } => {
                        !stops.is_empty() && stops.iter().all(|stop| opaque(&stop.color))
                    }
                    _ => false,
                }
        })
}

fn selection(s: &Ink, compact: bool) -> El {
    let k = &*kit();
    let state = &s.ext.exports;
    let name = selection_name(s);
    let files = files(s);
    let file = selected_file(s);
    let preview = image_preview(s);
    let current = state
        .running
        .as_ref()
        .is_none_or(|run| run.key == super::image_key(s));
    let ready = preview
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .filter(|_| current);
    let count = file
        .and_then(|m| m.as_ref().ok().copied().flatten())
        .or_else(|| ready.and_then(|result| result.bytes));
    let problem = match image_status(s) {
        Some(ImageStatus::Failed { title, detail, .. }) => Some(format!("{title} {detail}")),
        Some(ImageStatus::Cancelled) => Some(t("Export stopped").to_owned()),
        _ => file
            .and_then(|result| result.as_ref().err())
            .cloned()
            .or_else(|| {
                preview
                    .as_ref()
                    .and_then(|result| result.as_ref().err())
                    .cloned()
            }),
    };
    let dimensions = if state.format == Format::Pdf {
        Some(tn(s.selection.len(), "{0} page", "{0} pages"))
    } else {
        ready.map(|preview| format!("{} × {}", preview.pixels.0, preview.pixels.1))
    };
    let caption = if compact {
        let source = if s.selection.len() == 1 {
            &name
        } else {
            &s.committed().document.name
        };
        let stem = super::file_stem(source, state.format, state.scale);
        format!("{stem}.{}", state.format.endings()[0])
    } else {
        name.clone()
    };
    let mut picture = el()
        .size(PICTURE[0], PICTURE[1])
        .clip_soft(0.)
        .fill(k.c.layer_01)
        .child(checks());
    if let Some(pixels) = ready.and(state.preview_pixels.as_ref()) {
        picture = picture.child(
            el().pin(Some(8.), Some(8.), Some(8.), Some(8.))
                .pixels_fit(pixels, SurfaceFit::Fit)
                .role("img")
                .label(name.as_str()),
        );
    }
    let mut body = col()
        .w_full()
        .child(picture)
        .child(
            row()
                .w_full()
                .h(if compact { 34. } else { 32. })
                .px(6.)
                .gap(8.)
                .items_center()
                .child(
                    text(&caption)
                        .font(k.ty.ui)
                        .color(if compact {
                            k.c.text_muted
                        } else {
                            k.c.text_base
                        })
                        .grow(1.)
                        .min_w(0.)
                        .truncate()
                        .help_when_truncated(&caption),
                )
                .children(
                    dimensions.map(|label| text(label).font(k.ty.mono).color(k.c.text_muted)),
                ),
        )
        .child(tanks(s, files))
        .children(
            files
                .iter()
                .any(|(_, file)| matches!(file, Ok(None)))
                .then(|| measure_large(s)),
        );
    if compact {
        let grounded = s
            .single()
            .and_then(|id| s.committed().node(id))
            .is_some_and(grounded);
        body = body.child(size_slider(s));
        if !grounded && state.format != Format::Pdf {
            body = body.child(background(s));
        }
    } else {
        let scale = SegmentedControl::new(
            &SCALES.map(|scale| format!("{scale}×")),
            SCALES.iter().position(|option| *option == state.scale),
        )
        .key("export/scale")
        .label(t("Image scale"))
        .width(None)
        .on_pick(|s: &mut Ink, index, _| choose(s, |state| state.scale = SCALES[index]))
        .build(k)
        .disabled(running(s));
        body = body.child(scale.mt(8.));
        if state.format != Format::Pdf {
            let behind = SegmentedControl::new(
                &Background::ALL.map(|option| t(option.name())),
                Background::ALL
                    .iter()
                    .position(|option| *option == state.background),
            )
            .key("export/behind")
            .label(t("Background"))
            .width(None)
            .on_pick(|s: &mut Ink, index, _| {
                choose(s, |state| state.background = Background::ALL[index])
            })
            .build(k)
            .disabled(running(s));
            body = body.child(behind.mt(6.));
        }
    }
    if let Some(why) = problem {
        body = body.child(
            text(why)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .live_region(LiveRegion::Polite)
                .wrap()
                .mt(8.),
        );
    }
    if compact {
        return body;
    }
    let copies = row()
        .w_full()
        .gap(6.)
        .children([Copy::Png, Copy::Svg, Copy::Html].map(|kind| {
            Button::new(kind.name())
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    s.open = None;
                    copy(s, kind, tx);
                })
                .build(k)
                .key(format!("export/copy-{}", kind.name()))
                .label(tf("Copy selection as {0}", &[kind.name()]))
                .w(0.)
                .grow(1.)
        }));
    body.child(go(s, &name, count).mt(8.))
        .child(
            text(t("Copy as"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .mt(12.)
                .mb(6.),
        )
        .child(copies)
}

fn options(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(OPTIONS));
    let label = t("Format and size");
    let trigger = keyboard_button(
        row()
            .key("export-options-button")
            .size(36., 36.)
            .role("button")
            .center()
            .label(label)
            .help(label)
            .fill(if open {
                ink().wet.map_or(ink().row, |wet| wet.blue)
            } else {
                ink().field
            })
            .hover(if open { k.c.border_focus } else { ink().row })
            .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.text_base))
            .on_press(move |s: &mut Ink| {
                s.open = (!open).then_some(Open::Select(OPTIONS));
            }),
    );
    let mut popup = Popover::new(OPTIONS)
        .label(label)
        .trigger(trigger)
        .placement(Placement::TopEnd)
        .gutter(6.)
        .open(open)
        .width(WIDTH)
        .padding(8.)
        .non_blocking_dismiss(true)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        popup = popup.child(
            col()
                .key("export/options")
                .w_full()
                .max_h((s.view.size[1] - 92.).max(120.))
                .scroll(ScrollSpec::default())
                .child(selection(s, true).shrink_by(0.)),
        );
    }
    popup.pour_up(k, layer).shrink_by(0.)
}

pub(super) fn footer(s: &Ink, layer: &mut Vec<El>, room: f32, warning: Option<El>) -> (El, f32) {
    let preview = image_preview(s);
    let count = selected_file(s)
        .and_then(|result| result.as_ref().ok().copied().flatten())
        .or_else(|| preview.as_ref()?.as_ref().ok()?.bytes);
    let mut height = 36. + EDGE + FIELD;
    let mut out = col()
        .key("section/inspector/export")
        .role("group")
        .label(t("Export"))
        .shrink_by(0.);
    let notice = match image_status(s) {
        Some(ImageStatus::Failed { title, detail, .. }) => {
            Some(super::note(&format!("{title} {detail}")))
        }
        _ => match preview {
            Some(Err(error)) => Some(super::note(&error)),
            _ => warning,
        },
    };
    if let Some(message) = notice {
        let extra = (room - height).clamp(28., 70.);
        out = out.child(
            col()
                .h(extra)
                .px(EDGE)
                .scroll(ScrollSpec::default())
                .child(message.shrink_by(0.)),
        );
        height += extra;
    }
    let primary = go(s, &selection_name(s), count)
        .key("export-selection")
        .w(0.)
        .grow(1.)
        .min_w(0.);
    let controls = row()
        .key("export-footer")
        .px(EDGE)
        .pt(FIELD)
        .pb(EDGE)
        .gap(ROW)
        .child(primary)
        .children((!s.selection.is_empty()).then(|| options(s, layer)));
    (out.child(controls).h(height), height)
}

pub(super) fn menu(s: &Ink, layer: &mut Vec<El>, trigger: El) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Select(KEY));
    let mut panel = Popover::new(KEY)
        .label(t("Export"))
        .trigger(trigger.on_press(move |s: &mut Ink| {
            s.open = (!open).then_some(Open::Select(KEY));
        }))
        .placement(Placement::BottomEnd)
        .open(open)
        .width(WIDTH)
        .padding(8.)
        .close_on_escape(true)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        let mut body = col().w_full();
        if s.selection.is_empty() {
            body = body.child(
                text(t("Select something to export"))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .px(8.)
                    .py(8.),
            );
            if s.ext.exports.running.is_some() {
                body = body.child(go(s, "", None));
            }
        } else {
            body = body
                .child(selection(s, false))
                .child(el().w_full().h(1.).my(8.).fill(k.c.border_base))
                .child(line("export-code-css", "HTML and CSS…", &icons::CODE))
                .child(line(
                    "export-code-tailwind",
                    "Tailwind CSS…",
                    &icons::TAILWIND,
                ));
            for (id, label, glyph) in [
                ("export-motion", "Export motion…", &icons::PLAY),
                ("export-effect", "Export effect code…", &icons::CODE),
            ] {
                if Action::find(id).is_some_and(|action| (action.ready)(s).is_ok()) {
                    body = body.child(line(id, label, glyph));
                }
            }
            body = body.child(line("export-batch", "Batch export", &icons::LAYERS));
        }
        let start = crate::prototype::selected_name(s)
            .map(|name| tf("Starts on {0}", &[name]))
            .unwrap_or_else(|| t("Choose a starting screen").into());
        body = body
            .child(line("export-clickable", "Clickable HTML…", &icons::CLICK).description(start));
        panel = panel.child(
            col()
                .key("export/scroll")
                .w_full()
                .max_h((s.view.size[1] - 84.).max(200.))
                .scroll(ScrollSpec::default())
                .child(body.shrink_by(0.)),
        );
    }
    panel.pour(k, layer)
}
