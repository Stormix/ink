//! Playback for people who ask for less motion. Motion styles say what plays then, and everything
//! else plays as usual.

use std::sync::Arc;

use ink_scene::Scene;

use super::autokey;
use crate::{
    settings::{self, Action, Group, ready},
    state::Ink,
};

#[derive(Default)]
pub struct State {
    /// What someone chose to see here instead of what their settings say.
    chosen: Option<bool>,
    /// The page that was looked at last, and what plays of it.
    made: Option<(Arc<Scene>, Arc<Scene>)>,
}

pub const PREVIEW: Action = Action {
    id: "preview-reduced-motion",
    title: "Turn the reduced motion preview on or off",
    group: Group::Canvas,
    keys: "",
    words: "motion style accessibility animation less calm still",
    ready: can_preview,
    run: |s, _| choose(s, !is_chosen(s)),
};

fn can_preview(s: &Ink) -> ready::Ready {
    ready::document(s)?;
    if !s.shown().scene.has_reduced_motion() {
        return Err("No motion style on this page has a version for reduced motion");
    }
    Ok(())
}

/// Whether the versions for less motion play, by choice or by the person's settings.
pub fn is_chosen(s: &Ink) -> bool {
    let chosen = s.ext.motion.reduced.chosen;
    chosen.unwrap_or_else(settings::reduced_motion)
}

pub fn choose(s: &mut Ink, on: bool) {
    s.ext.motion.reduced.chosen = (on != settings::reduced_motion()).then_some(on);
}

/// `is_chosen`, except while edits become keys, which are those of the full animation.
pub fn is_on(s: &Ink) -> bool {
    is_chosen(s) && !autokey::is_armed(s)
}

/// The scene whose animations play.
pub fn playing(s: &mut Ink, scene: Arc<Scene>) -> Arc<Scene> {
    if !is_on(s) || !scene.has_reduced_motion() {
        s.ext.motion.reduced.made = None;
        return scene;
    }
    let made = &mut s.ext.motion.reduced.made;
    if let Some((of, reduced)) = made
        && Arc::ptr_eq(of, &scene)
    {
        return reduced.clone();
    }
    let reduced = Arc::new(scene.with_reduced_motion());
    *made = Some((scene, reduced.clone()));
    reduced
}
