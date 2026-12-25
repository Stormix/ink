//! What a library refresh would do, by name: every changed token, style and component, the layers
//! it reaches, and a choice where both sides changed.

use std::collections::BTreeSet;

use ink_model::design::library::{Choices, Difference, LibraryAction, LibraryChange, LibraryItem};
use rune::{El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, SegmentedControl};

use super::{BOUND, Found, button, library, manager, note};
use crate::{
    icons,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
};

/// The library being looked at.
pub struct State {
    pub library: String,
    /// Conflicts where this design's version stays.
    keep: BTreeSet<String>,
}

pub fn open(s: &mut Ink, library: &str) {
    s.finish_drafts();
    s.open = None;
    s.ext.design.menu = None;
    s.ext.design.review = Some(State {
        library: library.into(),
        keep: BTreeSet::new(),
    });
}

fn close(s: &mut Ink) {
    s.ext.design.review = None;
}

fn title(action: LibraryAction) -> &'static str {
    match action {
        LibraryAction::Conflict => "Changed in both places",
        LibraryAction::Changed => "Changed",
        LibraryAction::Renamed => "Renamed",
        LibraryAction::Added => "New",
        LibraryAction::Removed => "Removed",
        LibraryAction::Retired => "Removed, but kept because you use them",
        LibraryAction::Edited => "Edited only here",
    }
}

/// How many of each there are, in a few words.
pub fn words(review: &[LibraryChange]) -> String {
    let mut parts = vec![];
    for (action, words) in [
        (LibraryAction::Conflict, "{0} changed in both places"),
        (LibraryAction::Changed, "{0} changed"),
        (LibraryAction::Renamed, "{0} renamed"),
        (LibraryAction::Added, "{0} added"),
        (LibraryAction::Removed, "{0} removed"),
        (LibraryAction::Retired, "{0} kept because you use them"),
        (LibraryAction::Edited, "{0} edited here"),
    ] {
        let count = review.iter().filter(|c| c.action == action).count();
        if count > 0 {
            parts.push(tf(words, &[&count.to_string()]));
        }
    }
    parts.join(", ")
}

/// The first few names, for a line under the library.
pub fn names(review: &[LibraryChange]) -> String {
    let own = review.iter().map(|change| match &change.was {
        Some(was) => format!("{} → {}", last(was), change.name),
        None => change.name.clone(),
    });
    library::some(&own.collect::<Vec<_>>())
}

fn last(name: &str) -> &str {
    // Copies carry the link's name in front.
    name.split_once('/').map_or(name, |(_, rest)| rest)
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(state) = &s.ext.design.review else {
        return;
    };
    let k = &*kit();
    let id = &state.library;
    let Some(link) = s.full().design.libraries.get(id) else {
        return;
    };
    let mut popovers = vec![];
    let (empty, none) = (vec![], vec![]);
    let (review, lost, pending) = match s.ext.design.libraries.get(id) {
        Some(Found::Known {
            review,
            lost,
            pending,
        }) => (review, lost, *pending),
        _ => (&empty, &none, false),
    };
    let mut body = col().w_full().px(16.).pt(4.).pb(16.).gap(4.);
    if review.is_empty() {
        body = body.child(note(t(if pending {
            "Only details that don’t show changed."
        } else {
            "This library is up to date."
        })));
    }
    let mut group = None;
    for change in review {
        if group != Some(change.action) {
            body = body.child(
                row().pt(12.).pb(2.).child(
                    text(t(title(change.action)))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                ),
            );
            if change.action == LibraryAction::Edited {
                body = body.child(note(t(
                    "These stay as they are until the library changes them too.",
                )));
            }
            group = Some(change.action);
        }
        body = body.child(line(s, &mut popovers, state, change));
    }
    if !lost.is_empty() {
        body = body.child(row().pt(10.).child(note(tf(
            "Refreshing can’t keep your changes on {0}",
            &[&lost.join(", ")],
        ))));
    }
    let (wanted, keep) = (id.clone(), state.keep.clone());
    let footer = row()
        .w_full()
        .gap(8.)
        .items_center()
        .child(
            text(t("One undo step brings everything back."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.),
        )
        .child(
            Button::new(t("Close"))
                .variant(ButtonVariant::Neutral)
                .on_press(close)
                .build(k)
                .key("review/close"),
        )
        .child(
            Button::new(t("Refresh"))
                .variant(ButtonVariant::Contrast)
                .disabled(!pending)
                .on_press(move |s: &mut Ink| {
                    let choices = Choices {
                        keep: keep.clone(),
                        ..Choices::default()
                    };
                    close(s);
                    library::refresh_with(s, &wanted, choices);
                })
                .build(k)
                .key("review/refresh"),
        );
    Dialog::new("library-review", tf("Changes in {0}", &[&link.name]))
        .open(true)
        .width(600.)
        .height((s.view.size[1] - 96.).clamp(300., 640.))
        .body_scrollable(true)
        .child(body)
        .footer(footer)
        .on_close(close)
        .build(k, layer);
    layer.extend(popovers);
}

/// A property path as people read it, such as `font_size` or `1.kind.blur`.
fn words_of(path: &str) -> String {
    let last = path.rsplit('.').next().unwrap_or(path).replace('_', " ");
    let mut letters = last.chars();
    let first = letters.next().map(|letter| letter.to_uppercase().to_string());
    t(&(first.unwrap_or_default() + letters.as_str())).to_owned()
}

fn detail(change: &LibraryChange, detail: &Difference) -> El {
    let k = &*kit();
    let small = |shown: String, color| text(shown).font(k.ty.small).color(color).truncate();
    let label = match (change.item, detail.label.as_str()) {
        (LibraryItem::Variable, "") => t("Default").to_owned(),
        (LibraryItem::Style, label) => words_of(label),
        (_, label) => label.to_owned(),
    };
    let mut line = row().gap(6.).items_center().pl(21.);
    if !label.is_empty() {
        line = line.child(small(label, k.c.text_muted).max_w(200.));
    }
    let swatch = |code: &str| {
        let color = rune::color::hex(code).filter(|_| code.starts_with('#'));
        color.map(|color| {
            el().size(11., 11.)
                .shrink_by(0.)
                .radius(k.radius.xs)
                .fill(color)
                .border(1., k.c.border_strong)
        })
    };
    if !detail.before.is_empty() {
        line = line
            .children(swatch(&detail.before))
            .child(small(detail.before.clone(), k.c.text_muted).max_w(150.))
            .child(icon(&icons::CHEVRON_RIGHT, 9.).color(k.c.text_faint));
    }
    let after = if change.item == LibraryItem::Component {
        let parts = detail.after.split(", ");
        let parts: Vec<_> = parts.map(|part| t(part).replace('_', " ")).collect();
        parts.join(", ")
    } else if detail.after.is_empty() {
        t("None").to_owned()
    } else {
        detail.after.clone()
    };
    line.children(swatch(&detail.after))
        .child(small(after, k.c.text_base).min_w(0.))
}

fn line(s: &Ink, layer: &mut Vec<El>, state: &State, change: &LibraryChange) -> El {
    let k = &*kit();
    let glyph = match change.item {
        LibraryItem::Component => icon(&icons::COMPONENT, 13.).color(ink().component),
        LibraryItem::Style => icon(&super::LETTERS, 13.).color(k.c.icon_muted),
        _ => icon(&BOUND, 13.).color(k.c.icon_muted),
    };
    let name = match &change.was {
        Some(was) => format!("{} → {}", last(was), change.name),
        None => change.name.clone(),
    };
    let mut head = row()
        .min_h(28.)
        .gap(8.)
        .items_center()
        .child(glyph)
        .child(
            text(name)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.),
        );
    if change.item != LibraryItem::Theme && change.action != LibraryAction::Added {
        let key = format!("review/{:?}/{}", change.item, change.id);
        head = head.child(manager::used(s, layer, &key, change.layers.clone()));
    }
    let id = change.id.clone();
    let mut side = row().w(160.).shrink_by(0.).justify_end();
    if change.action == LibraryAction::Conflict {
        let mine = state.keep.contains(&id);
        let labels = [t("Library’s"), t("Mine")];
        side = side.child(
            SegmentedControl::new(&labels, Some(usize::from(mine)))
                .width(Some(160.))
                .key(format!("review-side/{id}"))
                .label(t("Version to keep"))
                .on_pick(move |s: &mut Ink, index, _| {
                    if let Some(state) = &mut s.ext.design.review {
                        if index == 1 {
                            state.keep.insert(id.clone());
                        } else {
                            state.keep.remove(&id);
                        }
                    }
                })
                .build(k),
        );
    } else if change.action == LibraryAction::Edited {
        let library = state.library.clone();
        let key = format!("review-restore/{id}");
        let restore = button(&key, t("Use the library’s"), move |s, _| {
            let choices = Choices {
                restore: BTreeSet::from([id.clone()]),
                ..Choices::default()
            };
            library::refresh_with(s, &library, choices);
        });
        side = side.child(restore.h(28.));
    }
    if change.action != LibraryAction::Added {
        head = head.child(side);
    }
    let more = change.details.len().saturating_sub(6);
    let details = change.details.iter().take(6).map(|own| detail(change, own));
    let mut out = col()
        .key(format!("change/{:?}/{}", change.item, change.id))
        .gap(1.)
        .pb(4.)
        .child(head)
        .children(details);
    if more > 0 {
        let more = tn(more, "{0} more change", "{0} more changes");
        out = out.child(row().pl(21.).child(note(more)));
    }
    out
}
