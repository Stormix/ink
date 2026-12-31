//! A screen's fold limits the player viewport without resizing its contents.

use rune::{Cursor, Drag, El, Key, LineCap, Phase, Shape, Tx, el, row, text};
use serde_json::json;

use crate::{
    settings::{t, tf},
    state::{Ink, Tool, patch},
    theme::{ink, kit},
};

pub(super) struct DragFold {
    tab: u64,
    screen: String,
    base: u64,
    start: f32,
    height: f32,
}

pub(super) fn initial(height: f32) -> f32 {
    let fold = if height > 620. {
        (height * 0.7).min(552.)
    } else {
        height / 1.6
    };
    fold.round().max(1.)
}

fn save(s: &mut Ink, id: &str, base: u64, height: f32) {
    let design = json!({ "prototype": { "fold": height } });
    let commands = s.set(id, patch([("design", design)]));
    s.apply_from(base, "Change fold", commands);
}

pub(super) fn marker(s: &Ink) -> Option<El> {
    let id = s.single()?;
    let item = s.shown().item(id)?;
    let node = &item.node;
    if s.tool != Tool::Select
        || !item.visible
        || node.locked
        || s.shown().parent(id).is_some()
        || !node.design.scroll()?.axes()[1]
        || node.rotation != 0.
        || node.flip_y
        || s.editing.is_some()
        || s.writing.is_some()
    {
        return None;
    }
    let saved = node.design.fold()?;
    let held = s
        .ext
        .prototype
        .fold
        .as_ref()
        .filter(|drag| drag.tab == s.tab_id && drag.screen == id);
    let max = item.local.height.floor().max(1.);
    let height = held.map_or(saved, |drag| drag.height).clamp(1., max);
    let [x, y, w, _] = s.view.rect(item.bounds);
    let zoom = s.view.camera.zoom;
    let y = y + height * zoom;
    let left = x.max(0.);
    let width = (x + w).min(s.view.size[0]) - left;
    if width <= 0. || y < 0. || y > s.view.size[1] {
        return None;
    }
    let k = kit();
    let color = if held.is_some() {
        ink().wet.map_or(ink().guide, |wet| wet.line)
    } else {
        k.c.text_muted
    };
    let mut line = Shape::new();
    let mut start = 0.;
    while start < width {
        line = line.line(
            [start, 12.],
            [(start + 6.).min(width), 12.],
            1.5,
            LineCap::Butt,
            color,
        );
        start += 10.;
    }
    let title = tf("Fold {0}", &[&height.round().to_string()]);
    let name = id.to_owned();
    let drag_id = name.clone();
    let tag = row()
        .h(24.)
        .px(6.)
        .items_center()
        .fill(if held.is_some() {
            ink().measure
        } else {
            k.c.bg_base
        })
        .child(
            text(title)
                .font(k.ty.small_medium)
                .color(if held.is_some() {
                    ink().on_measure
                } else {
                    k.c.text_base
                }),
        );
    Some(
        el().key(format!("prototype-fold/{id}"))
            .absolute(left, y - 12.)
            .size(width, 24.)
            .items_start()
            .shape(line)
            .child(tag)
            .cursor(Cursor::ResizeNs)
            .role("slider")
            .label(t("Fold"))
            .range_value(height.into(), 1., max.into())
            .range_step(1.)
            .orientation(rune::Orientation::Vertical)
            .focusable(true)
            .focus_ring(1., 0., k.c.border_focus)
            .on_key(move |s: &mut Ink, e, tx: &mut Tx| {
                let by = match e.key {
                    Key::Up => -1.,
                    Key::Down => 1.,
                    _ => return false,
                };
                if s.single() == Some(name.as_str()) && s.finish_drafts() {
                    let next = (height + by * if e.mods.shift { 10. } else { 1. }).clamp(1., max);
                    if next != height {
                        let base = s.revision();
                        save(s, &name, base, next);
                    }
                }
                tx.instant();
                true
            })
            .on_drag(move |s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
                tx.instant();
                if d.phase == Phase::Down {
                    if s.finish_drafts() {
                        s.ext.prototype.fold = Some(DragFold {
                            tab: s.tab_id,
                            screen: drag_id.clone(),
                            base: s.revision(),
                            start: height,
                            height,
                        });
                    }
                    return;
                }
                let Some(mut drag) = s.ext.prototype.fold.take() else {
                    return;
                };
                if d.cancelled() || drag.tab != s.tab_id || s.single() != Some(drag.screen.as_str())
                {
                    return;
                }
                drag.height = (drag.start + d.dy / zoom).round().clamp(1., max);
                if d.phase == Phase::Move {
                    s.ext.prototype.fold = Some(drag);
                } else if drag.height != drag.start {
                    save(s, &drag.screen, drag.base, drag.height);
                }
            }),
    )
}
