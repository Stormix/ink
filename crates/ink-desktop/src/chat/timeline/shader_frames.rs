//! A proposed shader on its layer at several moments, with what Ink measured.

use rune::{El, SurfaceFit, col, el, row};

use super::{caption, heading, note};
use crate::{
    chat::change::Change,
    settings::{t, tf},
    theme::kit,
};

const PICTURE: f32 = 72.;

/// `None` when the edit has no shader, or one that stands still and has nothing to report.
pub(super) fn view(change: &Change) -> Option<El> {
    let proof = change.proposal.shader.as_ref()?;
    if proof.frames.len() < 2 && proof.findings.is_empty() {
        return None;
    }
    let k = &*kit();
    let mut view = col()
        .w_full()
        .key(format!("chat/shader-frames/{}", change.proposal.id))
        .gap(8.);
    if proof.frames.len() > 1 {
        view = view.child(heading(t("Over time")));
        let frames: Vec<_> = proof.frames.iter().zip(&change.frames).collect();
        for pair in frames.chunks(2) {
            let mut line = row().w_full().gap(10.);
            for (frame, image) in pair {
                let when = ink_agent::seconds(frame.at_ms);
                line = line.child(
                    col()
                        .w(0.)
                        .grow(1.)
                        .gap(4.)
                        .child(
                            el().w_full()
                                .h(PICTURE)
                                .radius(k.radius.md)
                                .fill(k.c.layer_02)
                                .pixels_fit(image.pixels(), SurfaceFit::Fit)
                                .role("img")
                                .label(tf("Proposed at {0}", &[&when])),
                        )
                        .child(caption(when)),
                );
            }
            if pair.len() == 1 {
                line = line.child(el().w(0.).grow(1.));
            }
            view = view.child(line);
        }
    }
    if proof.findings.is_empty() {
        return Some(view.child(note(proof.summary())));
    }
    for finding in &proof.findings {
        view = view.child(note(finding.message()).color(k.c.text_base));
    }
    Some(view)
}
