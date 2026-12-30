use super::{Review, active, edit, values};
use crate::{
    icons::{self, icon},
    state::Ink,
    theme::{ink, kit, opposite},
};
use rune::{Cursor, Drag, El, Key, Phase, SurfaceFit, col, el, row, text};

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

fn comparison(s: &Ink, review: &Review) -> Vec<El> {
    let Some(ready) = &review.ready else {
        return vec![];
    };
    let picture = &ready.pictures;
    let [x, y, w, h] = s.view.rect(picture.area);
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
    let new = matches!(&ready.token, super::Token::Draft(draft) if draft.new_frames);
    let offset = if new {
        0.
    } else {
        (review.split * w).round().min(w)
    };
    let line = x + offset;
    let k = &*kit();
    let mut out = vec![
        el().key("changes/preview")
            .absolute(line, y)
            .size(w - offset, h)
            .clip_rounded(0.)
            .fill(ink().canvas)
            .child(
                el().absolute(-offset, 0.)
                    .size(w, h)
                    .pixel_snap(false)
                    .pixels_fit(picture.after.pixels(), SurfaceFit::Fit),
            ),
    ];
    if y - top > 44. && w >= 110. {
        let start = if new {
            &review.title
        } else if review.proposal.is_some() {
            "Yours"
        } else {
            "On canvas"
        };
        let end = if review.proposal.is_some() {
            "Preview"
        } else {
            "After undo"
        };
        out.push(
            row()
                .absolute(x, y - 44.)
                .size(w, 18.)
                .gap(6.)
                .items_center()
                .child(
                    text(start)
                        .font(k.ty.small)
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
    if line >= left && line <= width - right {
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
    let Some(ready) = &review.ready else { return };
    let [_, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let room = width - right - edge - 40.;
    if room < 110. || width < 960. {
        return;
    }
    let marks = &ready.pictures.marks;
    let k = &*kit();
    let color = ink().selection;
    let mut placed = Vec::<f32>::new();
    for (id, rect) in marks.iter().take(24) {
        let [x, y, w, h] = s.view.rect(*rect);
        let visible_left = x.max(split + 14.);
        let visible_right = (x + w).min(edge - 10.);
        if visible_left > visible_right {
            continue;
        }
        let x = (visible_left + visible_right) / 2.;
        let y = y + h / 2.;
        if y < top + 18.
            || y > height - bottom - 32.
            || placed.iter().any(|other| (y - other).abs() < 44.)
        {
            continue;
        }
        placed.push(y);
        for dx in [-10., 10.] {
            for dy in [-10., 10.] {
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
        if marks.len() > 6 {
            continue;
        }
        let Some(layer) = review.set.layers().find(|r| &r.id == id) else {
            continue;
        };
        out.push(
            el().absolute(x + 11., y)
                .size(edge - x + 9., 1.)
                .fill(color),
        );
        out.push(
            col()
                .absolute(edge + 28., y - 8.)
                .w(room.min(180.))
                .gap(3.)
                .child(
                    row().items_center().gap(6.).child(review.mark()).child(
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
                ),
        );
    }
}
