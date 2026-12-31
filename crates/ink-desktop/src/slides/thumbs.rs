//! Slide thumbnails, drawn off the UI thread for the rows in view.

use std::{collections::HashMap, ops::Range};

use ink_scene::deck::{Picture, Slide};
use rune::Pixels;

use crate::state::Ink;

/// The space a thumbnail fits in, in points.
pub(super) fn bounds() -> [f32; 2] {
    if crate::theme::ink().wet.is_some() {
        [188., 118.]
    } else {
        [180., 104.]
    }
}
/// Slides drawn before the finished ones are shown.
const BATCH: usize = 6;
/// Thumbnails kept, and how far from the rows in view they may be once there are more.
const KEPT: usize = 120;
const NEAR: usize = 30;

#[derive(Default)]
pub struct Thumbs {
    seen: Range<usize>,
    made: HashMap<String, Thumb>,
    busy: bool,
}

struct Thumb {
    revision: u64,
    scale: f32,
    /// What the slide looked like, so edits elsewhere don't draw it again.
    stamp: u64,
    /// `None` when the slide can't be drawn, such as a frame without a size.
    pixels: Option<Pixels>,
}

struct Job {
    id: String,
    scale: f32,
    stamp: Option<u64>,
}

enum Outcome {
    Same,
    Drawn(u64, Picture),
    Failed,
}

pub fn of<'a>(s: &'a Ink, id: &str) -> Option<&'a Pixels> {
    s.ext.slides.thumbs.made.get(id)?.pixels.as_ref()
}

/// Remembers the rows in view. True when they changed.
pub fn see(s: &mut Ink, rows: Range<usize>) -> bool {
    let thumbs = &mut s.ext.slides.thumbs;
    let changed = thumbs.seen != rows;
    thumbs.seen = rows;
    changed
}

fn draw(document: &ink_model::Document, scene: &ink_scene::Scene, job: &Job) -> Outcome {
    let Ok(slide) = Slide::new(scene, &job.id) else {
        return Outcome::Failed;
    };
    let stamp = slide.stamp();
    if job.stamp == Some(stamp) {
        return Outcome::Same;
    }
    match slide.picture(document, job.scale) {
        Ok(picture) => Outcome::Drawn(stamp, picture),
        Err(_) => Outcome::Failed,
    }
}

/// Draws thumbnails that are in view and out of date.
pub fn request(s: &mut Ink, display: f32) {
    let state = &mut s.ext.slides;
    let Some(deck) = &state.deck else { return };
    if state.thumbs.busy || !state.watched.replace(false) {
        return;
    }
    let revision = deck.document.revision;
    let bounds = bounds();
    let count = deck.slides.len();
    let seen = state.thumbs.seen.start.min(count)..state.thumbs.seen.end.min(count);
    let jobs: Vec<Job> = deck.slides[seen]
        .iter()
        .filter_map(|slide| {
            let [width, height] = slide.size;
            let scale = (bounds[0] / width).min(bounds[1] / height) * display;
            let made = state.thumbs.made.get(&slide.id);
            if made.is_some_and(|thumb| thumb.revision == revision && thumb.scale == scale) {
                return None;
            }
            Some(Job {
                id: slide.id.clone(),
                scale,
                stamp: made
                    .filter(|thumb| thumb.scale == scale && thumb.pixels.is_some())
                    .map(|thumb| thumb.stamp),
            })
        })
        .take(BATCH)
        .collect();
    if jobs.is_empty() {
        return;
    }
    state.thumbs.busy = true;
    let (document, scene) = (deck.document.clone(), deck.scene.clone());
    let tab = state.tab;
    s.link.run(
        move || {
            jobs.into_iter()
                .map(|job| {
                    let outcome = draw(&document, &scene, &job);
                    (job, outcome)
                })
                .collect::<Vec<_>>()
        },
        move |s, results, _| {
            let state = &mut s.ext.slides;
            // Another tab may be showing by now.
            if state.tab != tab {
                return;
            }
            state.thumbs.busy = false;
            for (job, outcome) in results {
                let (stamp, pixels) = match outcome {
                    Outcome::Same => {
                        if let Some(thumb) = state.thumbs.made.get_mut(&job.id) {
                            thumb.revision = revision;
                        }
                        continue;
                    }
                    Outcome::Drawn(stamp, picture) => {
                        let Picture {
                            width,
                            height,
                            rgba,
                        } = picture;
                        (stamp, Some(Pixels::from_shared(width, height, rgba)))
                    }
                    Outcome::Failed => (0, None),
                };
                let thumb = Thumb {
                    revision,
                    scale: job.scale,
                    stamp,
                    pixels,
                };
                state.thumbs.made.insert(job.id, thumb);
            }
            trim(state);
        },
    );
}

fn trim(state: &mut super::State) {
    if state.thumbs.made.len() <= KEPT {
        return;
    }
    let near = state.thumbs.seen.start.saturating_sub(NEAR)..state.thumbs.seen.end + NEAR;
    let slides = state.deck.as_ref().map_or(&[][..], |deck| &deck.slides);
    let keep: Vec<&str> = slides
        .iter()
        .enumerate()
        .filter(|(index, _)| near.contains(index))
        .map(|(_, slide)| slide.id.as_str())
        .collect();
    state
        .thumbs
        .made
        .retain(|id, _| keep.contains(&id.as_str()));
}
