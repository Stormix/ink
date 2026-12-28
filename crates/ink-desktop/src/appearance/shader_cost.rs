//! How closely a shader is drawn, and what that costs on this computer.

use ink_model::{Shader, ShaderDetail};
use ink_scene::{ShaderCost, ShaderLevel};
use rune::{El, col, row, text};

use super::{act, shaders::Target};
use crate::{
    settings::{t, tf},
    state::Ink,
    theme::kit,
    widgets::select,
};

const DETAILS: [(&str, &str); 3] = [
    ("full", "Full"),
    ("balanced", "Balanced, 1/4 of the pixels"),
    ("light", "Light, 1/16 of the pixels"),
];

pub fn rows(s: &Ink, layer: &mut Vec<El>, target: Target, shader: &Shader) -> Vec<El> {
    let mut rows = vec![select(
        s,
        layer,
        "shader-detail",
        "Detail",
        &DETAILS,
        Some(shader.detail.name()),
        move |s, name, _| {
            let picked = ShaderDetail::ALL.into_iter().find(|d| d.name() == name);
            let Some(detail) = picked else { return };
            act(s, "Change shader detail", |s, ids| {
                target.edit(s, ids, |shader| {
                    std::mem::replace(&mut shader.detail, detail) != detail
                })
            });
        },
    )];
    if let [id] = s.selection.as_slice()
        && let Some(cost) = s.shown().scene.shader_cost(id, shader)
    {
        rows.push(meter(target, &cost));
    }
    rows
}

fn meter(target: Target, cost: &ShaderCost) -> El {
    let k = &*kit();
    let estimate = &cost.estimate;
    let (filled, word) = match estimate.level {
        ShaderLevel::Low => (1, "Low"),
        ShaderLevel::Medium => (2, "Medium"),
        ShaderLevel::High => (3, "High"),
    };
    let bars = (0..3).map(|index| {
        let color = if index < filled {
            k.c.icon_base
        } else {
            k.c.layer_03
        };
        row().w(14.).h(4.).radius(2.).fill(color)
    });
    let level = row()
        .gap(8.)
        .items_center()
        .child(row().gap(3.).items_center().children(bars))
        .child(
            row()
                .w(48.)
                .justify_end()
                .child(text(t(word)).font(k.ty.ui).color(k.c.text_muted)),
        );
    let work = format!("{:.0}", estimate.work_per_pixel.ceil());
    let mut why = tf(
        "Worked out from the shader’s code: {0} units for each pixel at this detail.",
        &[&work],
    );
    if estimate.level == ShaderLevel::High {
        why.push(' ');
        why.push_str(t(
            "That is more than a canvas tile has room for, so Ink draws it more coarsely by itself.",
        ));
    }
    let (time, how) = match &cost.measured {
        Some(timing) => (
            text(took(timing.layer_ms)),
            t(
                "Processor time on this computer to draw the whole layer once at 100%, going by the draws so far.",
            ),
        ),
        None => (
            text(t("Not drawn yet")),
            t("Ink measures the shader when it draws it on the canvas."),
        ),
    };
    let time = time.font(k.ty.ui).color(k.c.text_muted);
    col()
        .key(format!("shader-cost/{target:?}"))
        .child(line("estimate", "Estimate", level).help(why))
        .child(line("measured", "Measured", time).help(how))
}

fn line(key: &str, label: &str, value: El) -> El {
    let k = &*kit();
    row()
        .key(key.to_owned())
        .h(26.)
        .gap(8.)
        .items_center()
        .child(
            text(t(label))
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(value)
}

/// Two digits are as much as a measurement repeats.
fn took(ms: f64) -> String {
    if ms < 0.1 {
        return tf("Under {0} ms", &["0.1"]);
    }
    let shown = if ms < 10. {
        format!("{ms:.1}")
    } else if ms < 100. {
        format!("{ms:.0}")
    } else {
        format!("{:.0}", (ms / 10.).round() * 10.)
    };
    tf("{0} ms", &[&shown])
}
