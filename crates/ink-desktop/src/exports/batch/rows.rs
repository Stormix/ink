use crate::{
    design::{item, menu, small},
    exports::SCALES,
    icons,
    settings::{t, tf},
    state::{Ink, patch},
    theme::{
        ink, kit,
        space::{LABEL, REGULAR, ROW, SMALL},
        weighted,
    },
    widgets::keyboard_button,
};
use ink_model::{ExportFormat as Format, ExportSetting as Setting, MAX_EXPORT_SETTINGS};
use rune::{El, Key, TextEdit, Tx, row, text, text_input};
use rune_kit::Placement;
use serde_json::json;

const EDIT: &str = "batch-suffix";

#[derive(Default)]
pub(super) struct Suffix {
    editing: Option<Editing>,
    edit: TextEdit,
}

struct Editing {
    tab: u64,
    base: u64,
    ids: Vec<String>,
    index: usize,
    settings: Vec<Setting>,
}

fn settings<'a>(s: &'a Ink, id: &str) -> &'a [Setting] {
    s.committed()
        .node(id)
        .map_or(&[], |node| &node.export_settings)
}

pub(super) fn can_add(s: &Ink) -> bool {
    !s.selection.is_empty()
        && s.selection
            .iter()
            .all(|id| settings(s, id).len() < MAX_EXPORT_SETTINGS)
}

fn next(rows: &[Setting]) -> Setting {
    for (format, scale, suffix) in [
        (Format::Png, 1., ""),
        (Format::Png, 2., "@2x"),
        (Format::Svg, 1., ""),
        (Format::Pdf, 1., ""),
    ] {
        if !rows
            .iter()
            .any(|row| row.format == format && row.suffix.eq_ignore_ascii_case(suffix))
        {
            return Setting {
                format,
                scale,
                suffix: suffix.into(),
            };
        }
    }
    let index = (2..)
        .find(|index| !rows.iter().any(|row| row.suffix == format!("-{index}")))
        .unwrap();
    Setting {
        format: Format::Png,
        scale: 1.,
        suffix: format!("-{index}"),
    }
}

fn update(s: &Ink, id: &str, rows: &[Setting]) -> Vec<ink_model::Command> {
    s.set(id, patch([("export_settings", json!(rows))]))
}

pub(super) fn add(s: &mut Ink) {
    if !s.finish_drafts() || !can_add(s) {
        return;
    }
    let commands = s
        .selection
        .iter()
        .flat_map(|id| {
            let mut rows = settings(s, id).to_vec();
            rows.push(next(&rows));
            update(s, id, &rows)
        })
        .collect();
    s.apply(t("Add export setting"), commands);
}

fn change(s: &mut Ink, index: usize, edit: impl Fn(&mut Vec<Setting>)) {
    if !s.finish_drafts() || !s.selection.iter().all(|id| settings(s, id).len() > index) {
        return;
    }
    let commands = s
        .selection
        .iter()
        .flat_map(|id| {
            let mut rows = settings(s, id).to_vec();
            edit(&mut rows);
            update(s, id, &rows)
        })
        .collect();
    s.apply(t("Edit export settings"), commands);
}

fn finish(s: &mut Ink) {
    let suffix = &mut s.ext.exports.batch.suffix;
    let Some(Editing {
        tab,
        base,
        ids,
        index,
        mut settings,
    }) = suffix.editing.take()
    else {
        return;
    };
    let value = &suffix.edit.text;
    if tab != s.tab_id || *value == settings[index].suffix {
        return;
    }
    settings[index].suffix.clone_from(value);
    if let Err(message) = settings[index].validate() {
        return s.fail(t("Suffix wasn’t saved"), message);
    }
    let commands = ids.iter().flat_map(|id| update(s, id, &settings)).collect();
    s.apply_from(base, t("Edit export suffix"), commands);
}

fn suffix(s: &Ink, index: usize, value: &str) -> El {
    let k = kit();
    let state = &s.ext.exports.batch.suffix;
    let label = tf("Suffix for export {0}", &[&(index + 1).to_string()]);
    let field = row()
        .h(REGULAR)
        .min_w(0.)
        .grow(1.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field);
    if state
        .editing
        .as_ref()
        .is_some_and(|e| e.index == index && e.tab == s.tab_id && e.ids == s.selection)
    {
        let input = text_input(&state.edit, weighted(k.ty.ui, 450.))
            .key(EDIT)
            .label(&label)
            .single_line()
            .grow(1.)
            .min_w(0.)
            .px(ROW)
            .color(k.c.text_base)
            .caret(k.c.text_base, ink().selection.alpha(0.4))
            .no_focus_ring()
            .select_all_on_focus(true)
            .on_edit(|s: &mut Ink| &mut s.ext.exports.batch.suffix.edit)
            .on_submit(|s: &mut Ink, tx| {
                finish(s);
                tx.blur();
            })
            .on_focus_change(|s: &mut Ink, focused, _| {
                if !focused {
                    finish(s);
                }
            })
            .on_input_key(|s: &mut Ink, e, tx| {
                if e.key != Key::Escape {
                    return false;
                }
                s.ext.exports.batch.suffix.editing = None;
                tx.blur();
                true
            });
        return field
            .focus_within_ring(1., 0., k.c.border_focus)
            .child(input);
    }
    let (shown, color) = if value.is_empty() {
        (t("Suffix"), k.c.text_muted)
    } else {
        (value, k.c.text_base)
    };
    k.interactive(
        field
            .key(format!("batch-suffix/{index}"))
            .px(ROW)
            .role("button"),
    )
    .keyboard_focus_only()
    .label(&label)
    .help(&label)
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        finish(s);
        let Some(id) = s.selection.first() else {
            return;
        };
        let settings = settings(s, id).to_vec();
        let Some(row) = settings.get(index) else {
            return;
        };
        s.ext.exports.batch.suffix.edit = TextEdit::new(&row.suffix);
        s.ext.exports.batch.suffix.editing = Some(Editing {
            tab: s.tab_id,
            base: s.revision(),
            ids: s.selection.clone(),
            index,
            settings,
        });
        tx.focus(EDIT, false);
    })
    .child(
        text(shown)
            .font(weighted(k.ty.ui, 450.))
            .color(color)
            .truncate()
            .grow(1.),
    )
}

fn name(format: Format) -> &'static str {
    match format {
        Format::Png => "PNG",
        Format::Jpeg => "JPEG",
        Format::Webp => "WebP",
        Format::Svg => "SVG",
        Format::Pdf => "PDF",
    }
}

fn trigger(label: &str, value: &str) -> El {
    let k = kit();
    keyboard_button(
        k.interactive(
            row()
                .h(REGULAR)
                .w_full()
                .min_w(0.)
                .pl(ROW)
                .pr(7.)
                .items_center()
                .radius(k.radius.sm)
                .fill(ink().field),
        ),
    )
    .hover(ink().context.field_hover)
    .label(label)
    .child(
        text(value)
            .font(k.ty.ui)
            .color(k.c.text_base)
            .grow(1.)
            .min_w(0.)
            .truncate(),
    )
    .child(icons::icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_muted))
}

fn scale_to(setting: &mut Setting, scale: f32) {
    let suffix = |scale: f32| {
        if scale == 1. {
            String::new()
        } else {
            format!("@{scale}x")
        }
    };
    if setting.suffix == suffix(setting.scale) {
        setting.suffix = suffix(scale);
    }
    setting.scale = scale;
}

fn control(s: &Ink, layer: &mut Vec<El>, index: usize, setting: &Setting) -> El {
    let label = t("Export format");
    let format = menu(
        s,
        layer,
        format!("batch-format/{index}"),
        label,
        trigger(label, name(setting.format)),
        |mut popup| {
            for format in [
                Format::Png,
                Format::Jpeg,
                Format::Webp,
                Format::Svg,
                Format::Pdf,
            ] {
                popup = popup.item(
                    item(name(format), move |s, _| {
                        change(s, index, |rows| {
                            rows[index].format = format;
                            if format.is_vector() {
                                scale_to(&mut rows[index], 1.);
                            }
                        })
                    })
                    .checked(format == setting.format),
                );
            }
            popup.placement(Placement::TopStart)
        },
    );
    let label = t("Export scale");
    let scale = if setting.format.is_vector() {
        row()
            .h(REGULAR)
            .center()
            .help(t("Uses the layer’s size"))
            .child(
                text("1×")
                    .font(weighted(kit().ty.ui, 450.))
                    .color(kit().c.text_muted),
            )
    } else {
        menu(
            s,
            layer,
            format!("batch-scale/{index}"),
            label,
            trigger(label, &format!("{}×", setting.scale)),
            |mut popup| {
                for scale in SCALES {
                    popup = popup.item(
                        item(format!("{scale}×"), move |s, _| {
                            change(s, index, |rows| scale_to(&mut rows[index], scale))
                        })
                        .checked(scale == setting.scale),
                    );
                }
                popup.placement(Placement::TopEnd)
            },
        )
    };
    let remove = tf("Remove export setting {0}", &[&(index + 1).to_string()]);
    let narrow = crate::extensions::right_width(s) < 260.;
    row()
        .h(REGULAR + LABEL)
        .pb(LABEL)
        .items_center()
        .gap(if narrow { 4. } else { LABEL })
        .child(format.w(if narrow { 64. } else { 72. }).shrink_by(0.))
        .child(
            scale
                .w(if setting.scale.fract() == 0. {
                    52.
                } else {
                    60.
                })
                .shrink_by(0.),
        )
        .child(suffix(s, index, &setting.suffix))
        .child(
            small(&icons::MINUS, &remove)
                .key(format!("batch-remove/{index}"))
                .size(SMALL, SMALL)
                .on_press(move |s: &mut Ink| {
                    change(s, index, |rows| {
                        rows.remove(index);
                    });
                }),
        )
}

pub(super) fn controls(s: &Ink, layer: &mut Vec<El>, body: &mut Vec<El>) -> f32 {
    let Some(id) = s.selection.first() else {
        return 0.;
    };
    let rows = settings(s, id);
    if s.selection.iter().skip(1).any(|id| settings(s, id) != rows) {
        body.push(super::super::note(t(
            "Settings differ. Select one layer to edit its exports.",
        )));
        return 40.;
    }
    for (index, setting) in rows.iter().enumerate() {
        body.push(control(s, layer, index, setting));
    }
    rows.len() as f32 * (REGULAR + LABEL)
}
