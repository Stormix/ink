//! Light above white: the HDR section, and the canvas tiles that show it.
//!
//! Rune takes pictures of 8 bits per channel up to white. A bright tile therefore comes as two of
//! them, and a shader multiplies the first by the stops in the second. Its output reaches a wide
//! window as floating point, without a limit at white.

use std::sync::{
    OnceLock,
    atomic::{AtomicU32, Ordering},
};

use ink_model::{Command, MAX_HEADROOM, Patch};
use rune::{EdrHeadroom, El, ElementShader, Pixels, ShaderSpec, row, text};
use rune_kit::headless::Slider;
use serde_json::json;

use super::{is_wide_window, paints::note, send};
use crate::{
    inspector,
    overlay::number,
    settings::{t, tf},
    state::Ink,
    theme::kit,
    widgets::{CONTROL, folded_section, section},
};

/// Uniforms: the element's size, where the whole picture goes in it, the stops at full gain and the
/// stops the screen has room for.
const BRIGHTEN: &str = r#"
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let color = rune_sample(in.uv);
    if (u_rune.srgb_blend != 0u) {
        return color;
    }
    let size = vec2<f32>(rune_param(0u), rune_param(1u));
    let origin = vec2<f32>(rune_param(2u), rune_param(3u));
    let extent = vec2<f32>(rune_param(4u), rune_param(5u));
    let gain = rune_to_srgb(rune_tex0((in.uv * size - origin) / extent)).r;
    let stops = min(gain * rune_param(6u), rune_param(7u));
    return vec4<f32>(color.rgb * exp2(stops), color.a);
}
"#;

/// Stops the screen can go above white, as bits.
static ROOM: AtomicU32 = AtomicU32::new(0);

fn room() -> f32 {
    f32::from_bits(ROOM.load(Ordering::Relaxed))
}

/// Keeps what the screen can do. True when that changed.
pub fn set_room(headroom: EdrHeadroom) -> bool {
    // A Mac only raises `current` once something brighter than white is on screen.
    let stops = headroom.potential.max(1.).log2();
    ROOM.swap(stops.to_bits(), Ordering::Relaxed) != stops.to_bits()
}

/// Whether tiles should come with a gain map.
pub fn has_room() -> bool {
    is_wide_window() && room() > 0.
}

/// Brightens a tile that fills `size` with a picture placed at `picture`.
pub fn brighten(tile: El, gain: &Pixels, size: [f32; 2], picture: [f32; 4]) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    if !has_room() {
        return tile;
    }
    let spec = SPEC.get_or_init(|| ShaderSpec::new(BRIGHTEN));
    let shader = ElementShader::new(spec)
        .texture(gain)
        .uniform_vec2(size)
        .uniform_vec4(picture)
        .uniform_vec2([MAX_HEADROOM, room()]);
    tile.shader(shader)
}

fn set(s: &Ink, ids: &[String], stops: f32) -> Vec<Command> {
    let stops = (stops > 0.).then_some(stops.min(MAX_HEADROOM));
    let one = |id: &String| {
        let node = s.committed().node(id)?;
        (node.appearance.headroom != stops).then(|| {
            let look = json!({ "headroom": stops });
            s.set(id, Patch::from_iter([("appearance".to_owned(), look)]))
        })
    };
    ids.iter().filter_map(one).flatten().collect()
}

pub fn build_section(s: &Ink) -> El {
    let k = &*kit();
    let shown = s.shown();
    let nodes = s.selection.iter().filter_map(|id| shown.node(id));
    let all: Vec<f32> = nodes
        .map(|node| node.appearance.headroom.unwrap_or(0.))
        .collect();
    let first = all.first().copied().unwrap_or(0.);
    let value = if all.iter().any(|stops| *stops != first) {
        t("Mixed").to_owned()
    } else if first > 0. {
        tf("+{0} stops", &[&number(first)])
    } else {
        t("Off").to_owned()
    };
    let slider = crate::widgets::slider(
        Slider::new("headroom", first)
            .range(0. ..=MAX_HEADROOM)
            .step(0.1)
            .label(t("Brightness"))
            .value_text(value.clone())
            .on_change(|s: &mut Ink, stops, done| {
                let ids = inspector::grab(s).ids;
                let commands = set(s, &ids, stops);
                send(s, "Change HDR brightness", commands, done);
            }),
    );
    let mut body = vec![
        row()
            .h(CONTROL)
            .gap(8.)
            .items_center()
            .child(text(t("Brightness")).font(k.ty.ui).color(k.c.text_base))
            .child(slider.grow(1.).min_w(0.))
            .child(text(value).font(k.ty.small).color(k.c.text_muted)),
    ];
    let is_bright = all.iter().any(|stops| *stops > 0.);
    if !is_bright {
        return folded_section("hdr", "HDR", body);
    }
    body.push(if !is_wide_window() {
        note(t(
            "Turn on Wide colour in Settings to see this. JPEG exports keep it.",
        ))
    } else if room() > 0. {
        note(&tf(
            "This screen can show +{0} stops. JPEG exports keep all of it.",
            &[&number((room() * 10.).round() / 10.)],
        ))
    } else {
        note(t(
            "This screen has no room above white. JPEG exports keep it.",
        ))
    });
    section("HDR", vec![], body)
}
