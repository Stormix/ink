//! Who reserved a frame, above it on the canvas. Only a hint: the user can edit it all the same.

use rune::El;

use super::tag;
use crate::{
    canvas::{LABEL_HEIGHT, others},
    chrome,
    settings::tf,
    state::Ink,
    theme::ink,
};

const HEIGHT: f32 = 19.;

pub fn tags(s: &Ink) -> Vec<El> {
    let shown = s.shown();
    let [width, height] = s.view.size;
    let [left, ..] = s.insets();
    let top = chrome::panel_top();
    others(s)
        .flat_map(|other| other.reserved.iter().map(move |id| (other, id)))
        .filter_map(|(other, id)| {
            let item = shown.item(id).filter(|item| item.visible)?;
            let [x, y, w, h] = s.view.rect(item.bounds);
            if x > width || y > height || x + w < 0. || y + h < 0. {
                return None;
            }
            // Frames directly on the page have their own name in between.
            let titled = shown.document.roots.contains(id);
            let above = y - HEIGHT - if titled { LABEL_HEIGHT } else { 0. };
            // The name stays in view while the user looks at a lower part of the frame. It moves
            // inside the frame rather than over the frame's own name.
            let label_y = if above < top {
                y.max(top).min(y + h - HEIGHT)
            } else {
                above
            };
            let at = [x.max(left.min(x + w)), label_y];
            Some(tag(
                format!("reserved/{id}"),
                at,
                &tf("Reserved by {0}", &[&other.name]),
                s.colors.color(&other.session),
                ink().on_presence,
            ))
        })
        .collect()
}
