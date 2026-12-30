use rune::{Cursor, DragPayload, El, GridTrack, el, row, text};

use super::{
    paints,
    stack::{self, Spot, Stack},
};
use crate::{
    settings::{self, t},
    state::Ink,
    theme::{ink, kit, space},
    widgets::keyboard_button,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Entry {
    Paint(Spot),
    Effect(usize),
}

impl Entry {
    fn stack(self) -> Option<Stack> {
        match self {
            Self::Paint(spot) => Some(spot.stack),
            Self::Effect(_) => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Paint(spot) => spot.index,
            Self::Effect(index) => index,
        }
    }
}

struct Dragged {
    entry: Entry,
    tab: u64,
    revision: u64,
    ids: Vec<String>,
}

pub(super) fn reveal(title: &str) {
    if settings::prefs().folded.iter().any(|key| key == title) {
        settings::change(|prefs| prefs.folded.retain(|key| key != title));
    }
}

fn reorder(s: &mut Ink, moved: &Dragged, over: Entry, below: bool) {
    if moved.tab != s.tab_id || moved.ids != s.selection || !s.finish_drafts() {
        return;
    }
    if moved.revision != s.revision() {
        s.fail(
            t("The design changed"),
            t("Check the order and drag again."),
        );
        return;
    }
    // Both lists display the front of the stack first.
    let from = moved.entry.index();
    let gap = over.index() + usize::from(!below);
    let to = gap - usize::from(from < gap);
    if from == to {
        return;
    }
    let (label, commands) = match over.stack() {
        Some(stack) => (
            super::action(stack),
            stack::edit_stack(s, &moved.ids, stack, |paints, _| move_to(paints, from, to)),
        ),
        None => (
            "Reorder effects",
            stack::edit_effects(s, &moved.ids, |effects| move_to(effects, from, to)),
        ),
    };
    if s.apply_from(moved.revision, label, commands) {
        match over.stack() {
            Some(stack) => paints::unfold(s, Some(Spot { stack, index: to })),
            None => s.ext.appearance.effect = Some(to),
        }
    }
}

fn move_to<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from.max(to) >= items.len() {
        return false;
    }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

pub(super) fn line(s: &Ink, entry: Entry, key: String) -> El {
    let mut line = row()
        .key(key)
        .h(space::REGULAR)
        .items_center()
        .hover_group()
        .hover(kit().c.hover)
        .accepts_payload(move |s: &Ink, payload| {
            payload.downcast_ref::<Dragged>().is_some_and(|moved| {
                moved.entry.stack() == entry.stack()
                    && moved.tab == s.tab_id
                    && moved.ids == s.selection
            })
        })
        .on_payload_hover(move |s: &mut Ink, hover, _| {
            let drop = &mut s.ext.appearance.drop;
            if let Some(point) = hover.point() {
                *drop = Some((entry, point.y > point.h / 2.));
            } else {
                drop.take_if(|(at, _)| *at == entry);
            }
        })
        .on_payload_drop(move |s: &mut Ink, payload, event, _| {
            s.ext.appearance.drop = None;
            if let Some(moved) = payload.downcast_ref::<Dragged>() {
                reorder(s, moved, entry, event.y > event.h / 2.);
            }
        });
    if let Some((at, below)) = s.ext.appearance.drop
        && at == entry
    {
        let edge = if below {
            [0., 0., 2., 0.]
        } else {
            [2., 0., 0., 0.]
        };
        line = line.border_sides(edge, ink().selection);
    }
    line
}

pub(super) fn title(
    entry: Entry,
    key: String,
    label: &str,
    open: bool,
    visible: bool,
    reorderable: bool,
    press: impl Fn(&mut Ink) + 'static,
) -> El {
    let k = &*kit();
    let mut title = keyboard_button(row().key(key).role("button").expanded(open))
        .grow(1.)
        .min_w(0.)
        .h_full()
        .pl(6.)
        .items_center()
        .label(label.to_owned())
        .help(label.to_owned())
        .on_press(press);
    if reorderable {
        title = title
            .cursor(Cursor::Grab)
            .on_drag_payload(move |s: &Ink| {
                Some(DragPayload::new(Dragged {
                    entry,
                    tab: s.tab_id,
                    revision: s.revision(),
                    ids: s.selection.clone(),
                }))
            })
            .drag_preview_label(label.to_owned())
            .child(
                row()
                    .gap(2.)
                    .pr(4.)
                    .group_opacity(0., 1.)
                    .children((0..2).map(|_| {
                        rune::col()
                            .gap(2.)
                            .children((0..3).map(|_| el().size(1., 1.).fill(k.c.text_muted)))
                    })),
            );
    }
    title.child(
        text(label.to_owned())
            .font(k.ty.ui)
            .color(if visible {
                k.c.text_base
            } else {
                k.c.text_muted
            })
            .truncate()
            .grow(1.)
            .min_w(0.),
    )
}

pub(super) fn actions(summary: &str, visible: bool, eye: El, remove: El) -> El {
    let k = &*kit();
    let width = if settings::inspector_width() < 260. {
        46.
    } else {
        64.
    };
    el().w(width)
        .h_full()
        .grid_columns(&[GridTrack::fixed(width)])
        .children((visible && !summary.is_empty()).then(|| {
            row()
                .grid_place(0, 1, 0, 1)
                .items_center()
                .justify_end()
                .group_opacity(1., 0.)
                .child(
                    text(summary.to_owned())
                        .font(k.ty.mono)
                        .color(k.c.text_muted)
                        .truncate(),
                )
        }))
        .child(
            row()
                .key("actions")
                .grid_place(0, 1, 0, 1)
                .items_center()
                .justify_end()
                .group_opacity(if visible { 0. } else { 1. }, 1.)
                .child(eye)
                .child(remove),
        )
}
