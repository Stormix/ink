//! Fills, strokes and effects: the inspector sections, the handles on the canvas, linked images and
//! the screen color picker. See `docs/appearance.md`.

mod artwork;
mod clips;
mod color_space;
mod crop;
mod cutout;
mod edges;
mod effects;
pub mod fetch;
mod field;
mod finish;
mod glyphs;
mod gradients;
mod handles;
mod hdr;
mod images;
mod light;
mod masks;
mod mesh;
mod model;
mod motion;
mod paints;
mod patterns;
mod picker;
mod rows;
mod sample;
mod shader_author;
mod shader_cost;
mod shader_links;
mod shaders;
mod stack;
mod strength;
mod stroke_shape;
mod texture;
mod tiles;
mod watch;

pub use color_space::is_wide_window;
pub use field::{Dial, Field, color_code, commit_drafts};
pub use handles::{knob, overlay};
pub use hdr::{brighten, has_room, set_room};
pub use images::{
    Pending, load_pending, loading_images, missing_web_images, review_images, take_pixels,
    update_all as update_images,
};
pub use light::page_section as light_section;
pub use masks::{can_mask, open as open_masks, use_as_mask};
pub use model::{
    can_turn as can_turn_model, hint as model_hint, settle as settle_zoom,
    turn_selected as turn_selected_model, wheel,
};
pub use patterns::pick as pick_pattern_layer;
pub use picker::{join, plain_color, split};
pub use strength::strength;
pub use watch::bar as changed_images;

use ink_model::Command;
use rune::{Drag, El, Tx};

use crate::{inspector, state::Ink};
use stack::{Spot, Stack};

#[derive(Default)]
pub struct State {
    typing: field::Typing,
    picker: picker::State,
    tile: Option<(&'static str, &'static str)>,
    /// The paint and the effect whose settings are unfolded.
    paint: Option<Spot>,
    effect: Option<usize>,
    adjusting: Option<strength::Target>,
    drop: Option<(rows::Entry, bool)>,
    blend: bool,
    more: bool,
    edge: Option<edges::Edge>,
    tool: Option<handles::Tool>,
    scrolled: Option<model::Scrolled>,
    drag: Option<handles::Held>,
    images: images::State,
    cutout: Option<cutout::Job>,
    pattern: patterns::State,
    watch: watch::Watch,
}

/// The Fill, Stroke and Effects sections of the inspector.
pub fn sections(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    if s.selection.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    // Only layers with a shape of their own take paint.
    let shaped = |id: &String| {
        s.shown()
            .node(id)
            .is_some_and(|node| node.kind != ink_model::Kind::Group || node.is_boolean())
    };
    if s.selection.iter().all(shaped) {
        out.push(paints::fills(s, layer));
        out.push(paints::strokes(s, layer));
        out.extend(stroke_shape::build_section(s, layer));
    }
    out.push(effects::build_section(s, layer));
    out.extend(crate::design::recipe_section(s, layer));
    if s.ext.appearance.more || s.ext.appearance.cutout.is_some() {
        out.extend(cutout::section(s));
    }
    if !s.ext.appearance.more {
        return out;
    }
    out.extend(masks::build_section(s, layer));
    out.push(motion::build_section(s, layer));
    out.push(edges::build_section(s, layer));
    out.extend(light::build_section(s));
    out.push(texture::build_section(s, layer));
    out.push(finish::build_section(s));
    out.push(color_space::build_section(s, layer));
    out.push(hdr::build_section(s));
    out
}

/// The top fill and any cutout, for the compact inspector.
pub fn compact(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    cutout::section(s)
        .into_iter()
        .chain(paints::compact(s, layer))
        .collect()
}

/// Whether gradient, mesh or crop handles replace the usual ones on the canvas.
pub fn active(s: &Ink) -> bool {
    handles::current(s).is_some()
}

/// Whether drags on the canvas turn a 3D model, which has a hint where its size would be.
pub fn turns_model(s: &Ink) -> bool {
    model::turning(s).is_some()
}

/// Handles a press or drag on the canvas that belongs to a paint.
pub fn pointer(s: &mut Ink, d: &mut Drag, tx: &mut Tx) -> bool {
    patterns::pointer(s, d, tx) || handles::pointer(s, d, tx)
}

/// Leaves handle editing, or stops picking a color. False when there was nothing to leave.
pub fn escape(s: &mut Ink) -> bool {
    if picker::stop(s) || patterns::stop(s) || cutout::cancel(s) {
        return true;
    }
    if s.ext.appearance.drag.take().is_some() {
        s.cancel_preview();
        return true;
    }
    s.ext.appearance.tool.take().is_some()
}

/// Forgets what belongs to the document or page being left.
pub fn reset(s: &mut Ink) {
    // It belongs to the tab rather than the page, and starts over by itself in another tab.
    let watch = std::mem::take(&mut s.ext.appearance.watch);
    s.ext.appearance = State {
        watch,
        ..State::default()
    };
}

/// Picks up colors from the screen while sampling, and linked files that changed. True when
/// something changed.
pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    let picked = picker::poll(s, tx);
    let cancelled = cutout::poll(s);
    let zoomed = model::poll(s, tx.clock());
    watch::poll(s) || picked || cancelled || zoomed
}

fn action(stack: Stack) -> &'static str {
    match stack {
        Stack::Fill => "Change fill",
        Stack::Stroke => "Change stroke",
    }
}

/// Shows an edit in progress, or commits it on top of the revision it began at.
fn send(s: &mut Ink, label: &str, commands: Vec<Command>, done: bool) {
    if done {
        let base = inspector::grab(s).base;
        s.apply_from(base, label, commands);
    } else {
        s.preview(commands);
    }
}

/// Makes an edit to the selected layers at once.
fn act(s: &mut Ink, label: &str, commands: impl FnOnce(&Ink, &[String]) -> Vec<Command>) {
    s.finish_drafts();
    let ids = s.selection.clone();
    let commands = commands(s, &ids);
    if !commands.is_empty() {
        s.apply(label, commands);
    }
}
