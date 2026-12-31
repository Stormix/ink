use super::{Review, active, edit, values};
use crate::{
    icons::{self, icon},
    settings::tf,
    state::Ink,
    theme::{ink, kit, opposite},
    wet,
    widgets::keyboard_button,
};
use rune::{Cursor, Drag, El, Image, Key, Live, Phase, SurfaceFit, Tx, col, el, row, text};

pub(super) struct Swap {
    before: Image,
    front: wet::Spring,
    live: Live<[f32; 4]>,
    at: Option<f64>,
    direction: f32,
}

impl Swap {
    pub fn new(
        before: &super::pictures::Pictures,
        area: ink_model::Rect,
        adding: bool,
    ) -> Option<Self> {
        if crate::settings::reduced_motion() || before.area != area {
            return None;
        }
        let mut front = wet::Spring::new(0., [46., 11.]);
        front.goal = 1.;
        let direction = if adding { 1. } else { -1. };
        Some(Self {
            before: before.after.clone(),
            front,
            live: Live::new([0., 0., 0., direction]),
            at: None,
            direction,
        })
    }

    pub fn step(&mut self, now: f64, tx: &mut Tx) -> bool {
        let dt = (now - self.at.unwrap_or(now)).clamp(0., 0.05) as f32;
        if crate::settings::reduced_motion()
            || !self.front.step(dt, 0.001)
            || self.front.at >= 0.995
        {
            return false;
        }
        self.at = Some(now);
        let wave = (self.front.speed.abs() * 13.).min(26.);
        self.live
            .snap([self.front.at, wave, (now % 60.) as f32, self.direction]);
        tx.wake_at(now);
        true
    }
}

pub(super) fn fit(s: &mut Ink, area: ink_model::Rect, tx: &mut rune::Tx) {
    let place = s.place();
    let [left, top, right, bottom] = place.insets;
    let wide = s.view.size[0] - place.left_width - place.right_width >= 640.;
    let insets = if wide {
        [
            (place.left_width + 79.).max(left + 8.),
            top + 37.,
            (place.right_width + 171.).max(right + 8.),
            bottom + 11.,
        ]
    } else {
        [left + 8., top + 37., right + 8., bottom + 11.]
    };
    let camera = s.view.fit(area, insets, 1.05);
    crate::settings::navigate::travel(s, camera, tx);
}

pub(crate) fn overlay(s: &Ink) -> Vec<El> {
    let Some(review) =
        active(s).filter(|r| r.page == s.page_id && r.current(s) && s.inspector_open)
    else {
        return vec![];
    };
    let mut out = comparison(s, review);
    if let Some(id) = &review.inspecting
        && let Some(area) = super::location(s, review, id)
    {
        let [x, y, w, h] = s.view.rect(area);
        let color = ink().selection;
        out.push(
            el().key("changes/inspected")
                .absolute(x - 2., y - 2.)
                .size(w + 4., h + 4.)
                .border(2., color)
                .outline(1., 0., opposite(color)),
        );
    }
    out
}

fn compared(review: &Review) -> Option<(ink_model::Rect, &Image, bool)> {
    Some(match &review.ready {
        Some(ready) => (
            ready.pictures.area,
            &ready.pictures.after,
            matches!(&ready.token, super::Token::Draft(draft) if draft.new_frames),
        ),
        None => match &review.updating {
            Some(picture) if review.show_parts() => (picture.area, &picture.after, false),
            _ if review.show_parts() && review.choices.selected.is_empty() => {
                let gallery = review.gallery.as_ref()?;
                (gallery.area, &gallery.images[0], false)
            }
            _ => return None,
        },
    })
}

fn captioned(s: &Ink, review: &Review, area: ink_model::Rect) -> bool {
    let [_, y, w, _] = s.view.rect(area);
    y - s.insets()[1] > caption_height(review) && w >= 110.
}

fn caption_height(review: &Review) -> f32 {
    if review.show_parts() { 30. } else { 44. }
}

/// Whether the comparison's own caption takes the place of the name above `frame`.
pub(crate) fn covers_name(s: &Ink, frame: ink_model::Rect) -> bool {
    let shown = active(s)
        .filter(|r| r.show_parts() && r.page == s.page_id && r.current(s) && s.inspector_open);
    shown.is_some_and(|review| {
        compared(review).is_some_and(|(area, ..)| {
            captioned(s, review, area)
                && (frame.y - area.y).abs() * s.view.camera.zoom < 22.
                && frame.x < area.x + area.width
                && frame.x + frame.width > area.x
        })
    })
}

fn comparison(s: &Ink, review: &Review) -> Vec<El> {
    let Some((area, after, new)) = compared(review) else {
        return vec![];
    };
    let [x, y, w, h] = s.view.rect(area);
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    if w < 1.
        || h < 1.
        || x + w <= left
        || x >= width - right
        || y + h <= top
        || y >= height - bottom
    {
        return vec![];
    }
    let liquid = (!new && review.proposal.is_some())
        .then(|| {
            wet::split(
                review.key(),
                [x, y, w, h],
                after,
                &review.author,
                review.swap.as_ref().map(|swap| (&swap.before, &swap.live)),
            )
        })
        .flatten();
    let animated = liquid.is_some();
    let offset = if new {
        0.
    } else if animated {
        wet::split_goal(review.key()) * w
    } else {
        (review.split * w).round().min(w)
    };
    let line = x + offset;
    let k = &*kit();
    let mut out = liquid.unwrap_or_else(|| {
        vec![
            el().key("changes/preview")
                .absolute(line, y)
                .size(w - offset, h)
                .clip_rounded(0.)
                .fill(ink().canvas)
                .child(
                    el().absolute(-offset, 0.)
                        .size(w, h)
                        .pixel_snap(false)
                        .pixels_fit(after.pixels(), SurfaceFit::Fit),
                ),
        ]
    });
    if captioned(s, review, area) {
        let offset = caption_height(review);
        let start = if new {
            &review.title
        } else if review.proposal.is_some() {
            "Yours"
        } else {
            "On canvas"
        };
        let end = if review.updating.is_some() {
            crate::settings::t("Updating preview…").to_owned()
        } else if review.show_parts() {
            let (n, total) = review.counts();
            if n == 0 {
                crate::settings::t("With none").to_owned()
            } else {
                tf("With {0} of {1}", &[&n.to_string(), &total.to_string()])
            }
        } else if review.proposal.is_some() {
            "Preview".into()
        } else {
            "After undo".into()
        };
        out.push(
            row()
                .absolute(x, y - offset)
                .size(w, if review.show_parts() { 22. } else { 18. })
                .gap(6.)
                .items_center()
                .child(
                    text(start)
                        .font(if review.show_parts() {
                            k.ty.ui
                        } else {
                            k.ty.small
                        })
                        .color(k.c.text_muted)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(text(end).font(k.ty.ui_medium))
                .children((w > 150.).then(|| review.mark())),
        );
    }
    if new {
        return out;
    }
    let fg = ink().selection;
    let bg = opposite(fg);
    if !animated && line >= left && line <= width - right {
        let handle = (y + h / 2.).clamp(top + 14., (height - bottom - 14.).max(top + 14.));
        out.push(
            el().absolute(line - 1., y - 10.)
                .size(2., h + 20.)
                .fill(fg)
                .outline(1., 0., bg),
        );
        out.push(
            row()
                .key("changes/wipe")
                .absolute(line - 14., handle - 14.)
                .size(28., 28.)
                .center()
                .fill(fg)
                .hover(k.c.bg_accent)
                .cursor(Cursor::ResizeEw)
                .role("slider")
                .label("Compare changes")
                .focusable(true)
                .focus_ring(1., 2., k.c.border_focus)
                .child(icon(&icons::CHEVRON_LEFT, 12.).color(bg))
                .child(icon(&icons::CHEVRON_RIGHT, 12.).color(bg))
                .on_key(|s: &mut Ink, e, tx| {
                    let step = match e.key {
                        Key::Left => -0.05,
                        Key::Right => 0.05,
                        _ => return false,
                    };
                    if let Some(review) = edit(s) {
                        review.split = (review.split + step).clamp(0., 1.);
                    }
                    tx.instant();
                    true
                })
                .on_drag(move |s: &mut Ink, d: &mut Drag, tx| {
                    let Some(review) = edit(s) else { return };
                    if d.phase == Phase::Down {
                        d.data_xy[0] = review.split;
                    }
                    review.split = if d.cancelled() {
                        d.data_xy[0]
                    } else {
                        (d.data_xy[0] + d.dx / w).clamp(0., 1.)
                    };
                    tx.instant();
                }),
        );
    }
    callouts(s, review, &mut out, x + w, line);
    out
}

fn callouts(s: &Ink, review: &Review, out: &mut Vec<El>, edge: f32, split: f32) {
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let room = width - right - edge - 40.;
    if room < 110. || width < 960. {
        return;
    }
    let groups = review
        .gallery
        .as_ref()
        .filter(|_| review.show_parts())
        .map(|gallery| {
            review
                .parts
                .iter()
                .filter_map(|ids| {
                    let area = crate::geometry::union(
                        ids.iter().filter_map(|id| gallery.layers.get(id).copied()),
                    )?;
                    Some((ids[0].clone(), area))
                })
                .collect::<Vec<_>>()
        });
    let Some(marks) = groups
        .as_ref()
        .or_else(|| review.ready.as_ref().map(|r| &r.pictures.marks))
    else {
        return;
    };
    let k = &*kit();
    let mut placed = Vec::<f32>::new();
    for (id, rect) in marks.iter().take(24) {
        let dim = groups.is_some() && review.pointed.as_ref().is_some_and(|pointed| pointed != id);
        let on = groups.is_none()
            || review
                .parts
                .iter()
                .find(|ids| ids[0] == *id)
                .is_some_and(|ids| ids.iter().any(|id| review.choices.checked(id)));
        let opacity = if dim {
            0.15
        } else if on {
            1.
        } else {
            0.42
        };
        let color = if groups.is_some() {
            rune::Color::WHITE.alpha(opacity)
        } else {
            ink().selection
        };
        let [x, y, w, h] = s.view.rect(*rect);
        let visible_left = x.max(if groups.is_some() {
            left + 14.
        } else {
            split + 14.
        });
        let visible_right = (x + w).min(edge - 10.);
        if visible_left > visible_right {
            continue;
        }
        let x = (visible_left + visible_right) / 2.;
        let middle = y + h / 2.;
        let Some(y) = (0..=placed.len())
            .flat_map(|i| [middle + i as f32 * 44., middle - i as f32 * 44.])
            .find(|at| {
                *at >= top + 18.
                    && *at <= height - bottom - 32.
                    && *at >= y
                    && *at <= y + h
                    && placed.iter().all(|other| (at - other).abs() >= 44.)
            })
        else {
            continue;
        };
        placed.push(y);
        let radius = if groups.is_some() { 12. } else { 10. };
        for dx in [-radius, radius] {
            for dy in [-radius, radius] {
                out.push(
                    el().absolute(x + dx - if dx > 0. { 5. } else { 0. }, y + dy)
                        .size(6., 1.)
                        .fill(color),
                );
                out.push(
                    el().absolute(x + dx, y + dy - if dy > 0. { 5. } else { 0. })
                        .size(1., 6.)
                        .fill(color),
                );
            }
        }
        if marks.len() > 6 && review.pointed.as_ref() != Some(id) {
            continue;
        }
        let Some(layer) = review.set.layers().find(|r| &r.id == id) else {
            continue;
        };
        out.push(
            el().absolute(x + radius + 1., y)
                .size(edge - x + 16., 1.)
                .fill(if groups.is_some() {
                    rune::Color::WHITE.alpha(0.5 * opacity)
                } else {
                    color
                }),
        );
        let label = col()
            .absolute(edge + 37., y - 8.)
            .w(room.min(180.))
            .gap(5.)
            .child(
                row()
                    .items_center()
                    .gap(6.)
                    .children(groups.is_none().then(|| review.mark()))
                    .child(
                        text(&layer.name)
                            .font(k.ty.ui_medium)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            )
            .child(
                text(values::summary(layer))
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
                    .truncate(),
            );
        if groups.is_some() {
            let target = id.clone();
            out.push(
                keyboard_button(
                    k.interactive(
                        label
                            .key(format!("changes/mark/{id}"))
                            .role("checkbox")
                            .label(&layer.name)
                            .description(tf("{0}, {1}", &[&review.author, &values::summary(layer)]))
                            .checked(on)
                            .opacity(opacity),
                    ),
                )
                .on_press(move |s: &mut Ink| super::toggle_part(s, &target)),
            );
        } else {
            out.push(label);
        }
    }
}
