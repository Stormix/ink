//! The canvas selection beside a message. It follows the canvas, goes along when the message is
//! sent and never becomes part of the text.

use rune::{El, Tx, row, text};

use super::{Access, COMPOSER, Layer, Runtime, Thread, left_out, mentions, panel::attachment};
use crate::{
    icons,
    icons::icon,
    layers,
    settings::{t, tf, tn},
    state::Ink,
    theme::{kit, space},
};

/// The selected layers that a message of this conversation takes along.
fn ids<'a>(s: &'a Ink, thread: &'a Thread) -> impl Iterator<Item = &'a String> {
    let shown = s.committed();
    let shares = s.server.is_some()
        && thread.access != Access::Off
        && s.chat.current() == Some(thread.id)
        // A brief for variations already names its layer.
        && thread.variation_target().is_none()
        && !s.chat.left_out.covers(&s.page_id, &s.selection);
    let ids = s.selection.iter().filter(move |_| shares);
    ids.filter(|id| {
        shown.node(id).is_some() && !thread.tags(&shown.document.id, &s.page_id, id)
    })
}

/// Runs before every frame.
pub(super) fn follow(s: &mut Ink) {
    s.chat.left_out.follow(&s.page_id, &s.selection);
}

/// The selection as it is now, for the message that is about to be sent.
pub(super) fn gather(s: &mut Ink, thread: u64) -> Vec<Layer> {
    let Some(thread) = s.chat.find(thread).filter(|thread| thread.has_message()) else {
        return vec![];
    };
    let ids: Vec<_> = ids(s, thread).cloned().collect();
    let preview = ids.len() == 1;
    ids.iter()
        .filter_map(|id| mentions::capture(s, id, preview))
        .map(|layer| Layer {
            selected: true,
            ..layer
        })
        .collect()
}

/// What the agent reads about the selected ones of `layers`.
pub(super) fn note(rt: &Runtime, layers: &[Layer]) -> String {
    let selected: Vec<_> = layers.iter().filter(|layer| layer.selected).collect();
    let Some(first) = selected.first() else {
        return String::new();
    };
    // A queued message can outlive a layer. Looking one up walks the page, so the search stops
    // once there are enough to name and the others are only counted.
    let mut found = 0;
    let named: Vec<_> = selected
        .iter()
        .filter(|layer| {
            if found == left_out::MOST {
                return true;
            }
            let there = rt.server.is_some_and(|server| {
                server.contains_layer(&layer.document, &layer.page, &layer.id)
            });
            found += usize::from(there);
            there
        })
        .map(|layer| (layer.id.as_str(), layer.name.as_str()))
        .collect();
    left_out::note(&first.document, &first.page, &named)
}

fn count(layers: usize) -> String {
    tn(layers, "{0} layer", "{0} layers")
}

/// The names of a few layers and how many more there are.
fn names<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> String {
    const FEW: usize = 6;
    let more = names.len().saturating_sub(FEW);
    let names = names.take(FEW).collect::<Vec<_>>().join(", ");
    match more {
        0 => names,
        _ => tf("{0} and {1} more", &[&names, &more.to_string()]),
    }
}

/// The selection beside a message. Without a name in a very narrow box.
pub(super) fn chip(s: &Ink, thread: &Thread, named: bool) -> Option<El> {
    let k = &*kit();
    let shown = s.committed();
    let ids: Vec<_> = ids(s, thread).collect();
    let nodes: Vec<_> = ids.iter().filter_map(|id| shown.node(id)).collect();
    let (glyph, label) = match nodes.as_slice() {
        [] => return None,
        [node] => (layers::glyph(shown, node), mentions::label(node).to_owned()),
        many => (&icons::LAYERS, count(many.len())),
    };
    let names = names(nodes.iter().map(|node| mentions::label(node)));
    let bg = k.c.bg_accent.alpha(0.16);
    // The left panel and the chat card have different surfaces.
    let under = [k.c.bg_base, k.c.layer_02].map(|surface| rune_kit::over(bg, surface));
    let fg = rune_kit::legible_on_all(k.c.text_accent, &under, 4.5);
    let leave_out = k
        .interactive(
            row()
                .key("chat/selection-remove")
                .size(16., 16.)
                .shrink_by(0.)
                .center()
                .radius(k.radius.xs)
                .role("button")
                .label(t("Leave the selection out"))
                .help(t("Leave the selection out")),
        )
        .keyboard_focus_only()
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            s.chat.left_out.set(&s.page_id, &s.selection);
            tx.focus(COMPOSER, false);
        })
        .child(icon(&icons::CLOSE, 12.).color(fg));
    Some(
        row()
            .key("chat/selection")
            .h(space::MINI)
            .max_w(132.)
            .min_w(0.)
            .shrink()
            .items_center()
            .gap(space::TIGHT)
            .pl(space::LABEL)
            .pr(3.)
            .radius(k.radius.sm)
            .fill(bg)
            .child(
                row()
                    .min_w(0.)
                    .shrink()
                    .items_center()
                    .gap(space::TIGHT)
                    .label(tf("Selected: {0}", &[&names]))
                    .help(tf("Goes with your message: {0}", &[&names]))
                    .child(icon(glyph, 16.).color(fg))
                    .children(named.then(|| {
                        text(label)
                            .font(k.ty.small_medium)
                            .color(fg)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            )
            .child(leave_out),
    )
}

/// The layers of a sent message. A selection of several takes one row.
pub(super) fn sent(layers: &[Layer]) -> Vec<El> {
    let k = &*kit();
    let (selected, tagged): (Vec<_>, Vec<_>) = layers.iter().partition(|layer| layer.selected);
    let mut rows: Vec<_> = tagged.into_iter().map(attachment).collect();
    match selected.as_slice() {
        [] => {}
        [layer] => rows.push(attachment(layer)),
        many => rows.push(
            row()
                .gap(space::LABEL)
                .items_center()
                .child(icon(&icons::LAYERS, 16.).color(k.c.icon_muted))
                .child(text(count(many.len())).font(k.ty.small_medium))
                .help(names(many.iter().map(|layer| layer.name.as_str()))),
        ),
    }
    rows
}

/// What a team is told it also gets.
pub(super) fn summary(layers: &[Layer]) -> String {
    names(layers.iter().map(|layer| layer.name.as_str()))
}
