//! The slide list: thumbnails in deck order, dragged to reorder.

use std::borrow::Cow;

use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant};

use super::{
    EXPORT, PLAY, Slide, add, addable, arrange, move_next_to, present, remove, step, thumbs,
};
use crate::{
    icons,
    layers::COMPACT_WIDTH,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::mini,
};

/// What a row holds beside its thumbnail.
const ROW_CHROME: f32 = 36.;
const LIST: &str = "slides";
/// Heights of the parts around the list.
const ACTIONS: f32 = 44.;
const PICKED: f32 = 30.;
const FOOTER: f32 = 44.;
const STACKED_FOOTER: f32 = 78.;

/// A slide dragged in the list.
pub struct Dragged(pub String);

/// The space a thumbnail fits in at the panel’s width.
fn room(s: &Ink) -> [f32; 2] {
    let [width, height] = thumbs::BOX;
    let fitted = width.min(s.layers_width() - 58.);
    [fitted, (height * fitted / width).round()]
}

fn row_height(s: &Ink) -> f32 {
    room(s)[1] + ROW_CHROME
}

fn key(id: &str) -> String {
    format!("slide/{id}")
}

/// The slide list and its actions, without a title.
pub fn panel(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.slides;
    state.watched.set(true);
    let slides = state.slides();
    let chosen = state
        .deck
        .as_ref()
        .is_some_and(|deck| !deck.document.slides.is_empty());
    let added = addable(s).len();

    let mut out = col().w_full().child(actions(s));
    let mut used = ACTIONS;
    if !state.picked.is_empty() {
        out = out.child(picked(s));
        used += PICKED;
    }
    let footer = chosen || added > 0;
    let stacked = chosen && added > 0 && s.layers_width() < 256.;
    let footer_height = if stacked { STACKED_FOOTER } else { FOOTER };
    if footer {
        used += footer_height;
    }
    if slides.is_empty() {
        out = out.child(
            col().px(17.).pt(8.).pb(16.).child(
                text(t(
                    "Every frame at the top level of a page is a slide. Draw one to start.",
                ))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
            ),
        );
    } else {
        out = out.child(list(s, (s.panel_height() - used).max(row_height(s))));
    }
    if footer {
        let buttons = if stacked {
            col().justify_center()
        } else {
            row().items_center()
        };
        let mut buttons = buttons
            .key("slides-footer")
            .h(footer_height)
            .px(17.)
            .gap(6.)
            .border_sides([1., 0., 0., 0.], k.c.border_base);
        if added > 0 {
            let label = tn(added, "Add {0} frame", "Add {0} frames");
            buttons = buttons.child(
                Button::new(label)
                    .on_press(|s: &mut Ink| add(s))
                    .build(k)
                    .h(28.),
            );
        }
        if chosen {
            buttons = buttons.child(
                Button::new(t("Use every frame"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Ink| arrange(s, "Reset deck", vec![]))
                    .build(k)
                    .h(28.)
                    .help(t("Go back to all top-level frames, in page order")),
            );
        }
        out = out.child(buttons);
    }
    out
}

fn actions(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.slides;
    let ready = state.slides().iter().any(|slide| slide.visible);
    let compact = s.layers_width() < COMPACT_WIDTH;
    let export = Button::new(t(if state.exporting {
        "Exporting"
    } else {
        "Export PDF"
    }));
    let export = if compact {
        export.label_with(|_, color| icon(&EXPORT, 14.).color(color))
    } else {
        export.leading_with(|color| icon(&EXPORT, 13.).color(color))
    };
    row()
        .key("slides-actions")
        .h(ACTIONS)
        .shrink_by(0.)
        .px(17.)
        .gap(6.)
        .items_center()
        .child(
            Button::new(t("Present"))
                .variant(ButtonVariant::Contrast)
                .leading_with(|color| icon(&PLAY, 13.).color(color))
                .disabled(!ready)
                .on_press(|s: &mut Ink, tx: &mut Tx| present(s, tx))
                .build(k)
                .h(28.)
                .help(t("Present from the first slide"))
                .help_keys(crate::settings::Action::find("present").unwrap().caps()),
        )
        .child(
            export
                .disabled(!ready || state.exporting)
                .on_press(|s: &mut Ink, tx: &mut Tx| super::export_all(s, tx))
                .build(k)
                .h(28.)
                .px(if compact { 7. } else { 12. })
                .help(t("Export the whole deck")),
        )
}

/// What can be done with the picked slides.
fn picked(s: &Ink) -> El {
    let k = &*kit();
    let count = s.ext.slides.picked.len();
    let summary = if s.layers_width() < COMPACT_WIDTH {
        tf("{0} selected", &[&count.to_string()])
    } else {
        tn(count, "{0} slide selected", "{0} slides selected")
    };
    row()
        .key("slides-picked")
        .h(PICKED)
        .shrink_by(0.)
        .px(17.)
        .gap(2.)
        .items_center()
        .child(
            text(summary)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.),
        )
        .child(mini(
            "slides-present".into(),
            &PLAY,
            "Present from here",
            super::present_here,
        ))
        .child(mini(
            "slides-export".into(),
            &EXPORT,
            "Export selected slides as PDF",
            super::export_selected,
        ))
        .child(mini(
            "slides-remove".into(),
            &icons::MINUS,
            "Remove from deck",
            |s, _| remove(s),
        ))
}

fn list(s: &Ink, height: f32) -> El {
    let rows = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        s.ext.slides.slides().len(),
        row_height(s),
        |s: &Ink, i| {
            let slide = s.ext.slides.slides().get(i);
            Cow::Owned(slide.map_or_else(|| i.to_string(), |slide| key(&slide.id)))
        },
        |s: &Ink, i| match s.ext.slides.slides().get(i) {
            Some(slide) => line(s, i, slide),
            None => el().h(row_height(s)),
        },
    );
    kit().scroll_bar(
        col()
            .key(LIST)
            .max_h(height)
            .scroll(ScrollSpec::default())
            .role("listbox")
            .label(t("Slides"))
            .focusable(true)
            .no_focus_ring()
            .on_key(keys)
            .child(rows.on_visible_rows(thumbs::see)),
    )
}

fn keys(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    match e.key {
        Key::Up | Key::Down if e.mods.alt => step(s, e.key == Key::Down),
        Key::Up | Key::Down => {
            let state = &s.ext.slides;
            let slides = state.slides();
            let last = state.picked.last();
            let at = last.and_then(|id| slides.iter().position(|slide| slide.id == *id));
            let to = match at {
                Some(at) if e.key == Key::Up => at.saturating_sub(1),
                Some(at) => at + 1,
                None => 0,
            };
            let Some(slide) = slides.get(to) else {
                return true;
            };
            let id = slide.id.clone();
            tx.scroll_into_view(key(&id));
            choose(s, id);
        }
        Key::Enter if !s.ext.slides.picked.is_empty() => super::present_here(s, tx),
        Key::Delete | Key::Backspace => remove(s),
        Key::Command('a') => s.ext.slides.picked = all(s),
        _ => return false,
    }
    true
}

fn all(s: &Ink) -> Vec<String> {
    let slides = s.ext.slides.slides().iter();
    slides.map(|slide| slide.id.clone()).collect()
}

/// Picks one slide and shows its frame on the canvas.
fn choose(s: &mut Ink, id: String) {
    if s.reveal_layer(&id) {
        s.ext.slides.picked = vec![id];
    }
}

fn press(s: &mut Ink, id: &str, tx: &mut Tx) {
    // Keys such as Delete then act on the deck, not on the frame selected on the canvas.
    tx.focus(LIST, false);
    if tx.press_clicks() == 2 {
        s.ext.slides.picked = vec![id.into()];
        return super::present_here(s, tx);
    }
    let mods = tx.mods();
    if mods.shift && !s.ext.slides.picked.is_empty() {
        let ids = all(s);
        let at = |id: &str| ids.iter().position(|other| other == id);
        let picked = &mut s.ext.slides.picked;
        if let (Some(from), Some(to)) = (at(&picked[0]), at(id)) {
            // The first pick stays the anchor.
            let mut range = ids[from.min(to)..=from.max(to)].to_vec();
            if from > to {
                range.reverse();
            }
            *picked = range;
        }
    } else if mods.cmd {
        let picked = &mut s.ext.slides.picked;
        match picked.iter().position(|other| other == id) {
            Some(at) => {
                picked.remove(at);
            }
            None => picked.push(id.into()),
        }
    } else {
        choose(s, id.into());
    }
}

/// The size a slide is drawn at in the list.
fn fitted(s: &Ink, slide: &Slide) -> [f32; 2] {
    let [width, height] = room(s);
    let scale = (width / slide.size[0]).min(height / slide.size[1]);
    slide.size.map(|side| (side * scale).max(1.))
}

fn picture(s: &Ink, slide: &Slide) -> El {
    let k = &*kit();
    let [width, height] = fitted(s, slide);
    let paper = el().size(width, height).fill(k.c.white).radius(k.radius.xs);
    let paper = match thumbs::of(s, &slide.id) {
        Some(pixels) => paper.pixels(pixels),
        None => paper,
    };
    // Pixels cover a border of their own element.
    paper.child(
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .radius(k.radius.xs)
            .border(1., k.c.border_base),
    )
}

fn line(s: &Ink, index: usize, slide: &Slide) -> El {
    let k = &*kit();
    let state = &s.ext.slides;
    let id = slide.id.clone();
    let picked = state.picked.contains(&id);
    let faded = if slide.visible { 1. } else { 0.45 };
    let color = if picked { ink().on_row } else { k.c.text_base };

    let mut caption = row().h(16.).gap(6.).items_center().child(
        text(slide.name.as_str())
            .font(k.ty.ui)
            .color(color)
            .truncate()
            .shrink()
            .min_w(0.),
    );
    if let Some(page) = &slide.page {
        caption = caption.child(
            text(page.as_str())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .shrink_by(0.)
                .max_w_frac(0.4),
        );
    }
    if !slide.visible {
        caption = caption
            .child(icon(&icons::EYE_OFF, 12.).color(k.c.icon_muted))
            .help(t("Left out of the show and the PDF"));
    }

    let [_, height] = fitted(s, slide);
    let [_, tallest] = room(s);
    let (pressed, over, dropped, preview) = (id.clone(), id.clone(), id.clone(), id.clone());
    let mut content = row()
        .key("slide")
        .grow(1.)
        .min_w(0.)
        .shrink()
        .h(row_height(s) - 4.)
        .px(9.)
        .py(6.)
        .gap(6.)
        .items_start()
        .radius(k.radius.sm)
        .role("option")
        .label(tf(
            "Slide {0}: {1}",
            &[&(index + 1).to_string(), &slide.name],
        ))
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink, tx: &mut Tx| press(s, &pressed, tx))
        .drag_payload(Dragged(id.clone()))
        .drag_preview(move |s: &Ink| {
            let slide = s
                .ext
                .slides
                .deck
                .as_ref()
                .and_then(|deck| deck.get(&preview));
            slide.map_or_else(el, |slide| picture(s, slide).opacity(0.85))
        })
        .accepts_payload(|_: &Ink, payload| payload.is::<Dragged>())
        .on_payload_hover(move |s: &mut Ink, hover, _| {
            let after = hover.point().map(|p| p.y > p.h / 2.);
            s.ext.slides.drop = after.map(|after| (over.clone(), after));
        })
        .on_payload_drop(move |s: &mut Ink, payload, e, _| {
            s.ext.slides.drop = None;
            if let Some(Dragged(moved)) = payload.downcast_ref() {
                let picked = &s.ext.slides.picked;
                let moved = if picked.contains(moved) {
                    picked.clone()
                } else {
                    vec![moved.clone()]
                };
                move_next_to(s, &moved, &dropped, e.y > e.h / 2.);
            }
        })
        .child(
            row()
                .w(18.)
                .h(height)
                .mt(tallest - height)
                .shrink_by(0.)
                .items_center()
                .justify_end()
                .child(
                    text((index + 1).to_string())
                        .font(k.ty.small.features("'tnum' 1"))
                        .color(if picked { color } else { k.c.text_muted }),
                ),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .opacity(faded)
                .child(row().h(tallest).items_end().child(picture(s, slide)))
                .child(caption),
        );
    content = if picked {
        content.fill(ink().row)
    } else {
        content.hover(k.c.hover)
    };

    let mut line = row()
        .w_full()
        .h(row_height(s))
        .px(8.)
        .items_center()
        .child(content);
    if let Some((_, after)) = state.drop.as_ref().filter(|(target, _)| *target == id) {
        let (top, bottom) = if *after {
            (None, Some(-1.))
        } else {
            (Some(-1.), None)
        };
        line = line.child(
            el().key("drop")
                .pin(Some(14.), top, Some(14.), bottom)
                .h(2.)
                .fill(ink().selection),
        );
    }
    line
}
