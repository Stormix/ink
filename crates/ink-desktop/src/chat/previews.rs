use super::timeline::Actor;
use crate::{
    requests::changes,
    settings::{navigate, t},
    state::Ink,
    theme::{ink, kit, opposite},
};
use ink_agent::LivePreview;
use ink_model::Rect;
use rune::{El, Image, ImageCache, SurfaceFit, Tx, el, row, text};

/// A picture of what a program does so far, while the agent is still writing it.
pub(super) struct Live {
    preview: LivePreview,
    image: Image,
}

/// Takes the newest pictures. Returns whether any is different.
pub(super) fn follow(shown: &mut Vec<Live>, newest: Vec<LivePreview>, images: &ImageCache) -> bool {
    let same = shown.len() == newest.len()
        && shown
            .iter()
            .zip(&newest)
            .all(|(old, new)| old.preview.version == new.version);
    if !same {
        *shown = newest
            .into_iter()
            .map(|preview| Live {
                image: images.load(preview.png.clone()),
                preview,
            })
            .collect();
    }
    !same
}

pub(crate) fn clock(time_ms: u64) -> String {
    let minutes = time_ms / 60_000;
    format!("{:02}:{:02} UTC", minutes / 60 % 24, minutes % 60)
}

/// Fits an edit in what the panels leave of the canvas, with room around it.
pub(crate) fn go_to(s: &mut Ink, page: &str, area: Rect, tx: &mut Tx) {
    if s.show_page(page) {
        let mut insets = s.insets();
        insets[0] += 12.;
        insets[1] += 48.;
        insets[2] += 12.;
        insets[3] += 48.;
        let camera = s.view.fit(area, insets, 2.);
        navigate::travel(s, camera, tx);
    }
}

/// The pictures of programs that are being written on this page.
fn writing(s: &Ink) -> impl Iterator<Item = (&super::Thread, &Live)> {
    s.chat
        .threads
        .iter()
        .flat_map(|thread| thread.live.iter().map(move |live| (thread, live)))
        .filter(|(_, live)| live.preview.page_id == s.page_id)
}

pub fn bounds(s: &Ink) -> impl Iterator<Item = Rect> + '_ {
    writing(s).map(|(_, live)| live.preview.area)
}

/// A picture over the canvas with a border and its title above it.
fn picture(
    s: &Ink,
    elements: &mut Vec<El>,
    key: String,
    area: Rect,
    image: &Image,
    actor: Actor<'_>,
    title: &str,
) {
    let k = &*kit();
    let [width, height] = s.view.size;
    let [x, y, w, h] = s.view.rect(area);
    if x > width || x + w < 0. || y > height + 40. || y + h < -44. {
        return;
    }
    elements.push(
        el().key(key)
            .absolute(x, y)
            .size(w, h)
            .pixel_snap(false)
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .role("img")
            .label(title),
    );
    let outline = ink().selection;
    elements.push(
        el().absolute(x - 1., y - 1.)
            .size(w + 2., h + 2.)
            .border(1., outline)
            .outline(1., 0., opposite(outline)),
    );
    if w >= 54. {
        elements.push(
            row()
                .absolute(x, y - 23.)
                .max_w(w)
                .items_center()
                .gap(6.)
                .px(6.)
                .h(20.)
                .fill(k.c.layer_01)
                .child(actor.mark())
                .child(
                    text(title)
                        .min_w(0.)
                        .shrink()
                        .font(k.ty.small_medium)
                        .color(k.c.text_base)
                        .truncate()
                        .help_when_truncated(title),
                ),
        );
    }
}

pub fn build(s: &Ink) -> Vec<El> {
    let mut elements = Vec::new();
    for (thread, Live { preview: p, image }) in writing(s) {
        let actor = thread.actor(s);
        let title = if p.label.is_empty() {
            format!("{}: {}", t("Drawing"), actor.name)
        } else {
            format!("{}: {}, {}", t("Drawing"), p.label, actor.name)
        };
        let key = format!("preview/live/{}", p.call);
        picture(s, &mut elements, key, p.area, image, actor, &title);
    }
    elements.extend(changes::overlay(s));
    elements
}
