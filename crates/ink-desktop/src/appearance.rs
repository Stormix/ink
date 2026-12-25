//! Fills, strokes and effects: the inspector sections, the handles on the canvas, linked images and
//! the screen color picker. See `docs/appearance.md`.

mod crop;
mod effects;
pub mod fetch;
mod field;
mod glyphs;
mod handles;
mod images;
mod mesh;
mod paints;
mod picker;
mod sample;
mod stack;
mod watch;

pub use field::{Dial, Field, commit_drafts};
pub use handles::{knob, overlay, pointer};
pub use images::{
    Pending, load_pending, loading_images, missing_web_images, review_images, take_pixels,
    update_all as update_images,
};
pub use picker::{join, split};
pub use watch::bar as changed_images;

use ink_model::Command;
use rune::{El, Tx};

use crate::{inspector, state::Ink};
use stack::{Spot, Stack};

#[derive(Default)]
pub struct State {
    typing: field::Typing,
    picker: picker::State,
    /// The paint and the effect whose settings are unfolded.
    paint: Option<Spot>,
    effect: Option<usize>,
    tool: Option<handles::Tool>,
    drag: Option<handles::Held>,
    images: images::State,
    watch: watch::Watch,
}

/// The Fill, Stroke and Effects sections of the inspector.
pub fn sections(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    if s.selection.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    // Only layers with a shape of their own take paint.
    let shaped = |id: &String| {
        s.shown()
            .node(id)
            .is_some_and(|node| node.kind != ink_model::Kind::Group)
    };
    if s.selection.iter().all(shaped) {
        out.push(paints::fills(s, layer));
        out.push(paints::strokes(s, layer));
    }
    out.push(effects::build_section(s, layer));
    out
}

/// Only the top fill, for the compact inspector.
pub fn compact(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    paints::compact(s, layer).into_iter().collect()
}

/// Whether gradient, mesh or crop handles replace the usual ones on the canvas.
pub fn active(s: &Ink) -> bool {
    handles::current(s).is_some()
}

/// Leaves handle editing, or stops picking a color. False when there was nothing to leave.
pub fn escape(s: &mut Ink) -> bool {
    if picker::stop(s) {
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
    watch::poll(s) || picked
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
