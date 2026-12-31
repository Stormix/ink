//! What a library refresh would do, by name: every changed token, style and component, the layers
//! it reaches, and a choice where both sides changed.

mod sync;

use std::collections::BTreeMap;

use crate::widgets::Button;
use ink_model::design::library::{Choices, Difference, LibraryAction, LibraryChange, LibraryItem};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog, SegmentedControl};

use super::{BOUND, Found, library, manager, note};
use crate::{
    icons,
    icons::icon,
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
};

pub(super) type Versions = BTreeMap<String, (String, String)>;

pub struct State {
    pub library: String,
    pub selected: Option<String>,
    pub choices: Choices,
    versions: Versions,
}

impl State {
    pub fn restore(self, s: &mut Ink, tx: &mut Tx) {
        if !s.full().design.libraries.contains_key(&self.library) {
            return s.say(t("This library is no longer linked"), "");
        }
        if let Some(key) = &self.selected {
            tx.scroll_into_view(format!("usage-button/{key}"));
            tx.focus(format!("usage-button/{key}"), false);
        }
        s.ext.design.review = Some(self);
        library::check(s);
    }

    fn needs_choice(&self, change: &LibraryChange, versions: &Versions) -> bool {
        (change.action == LibraryAction::Conflict
            || (change.action == LibraryAction::Edited
                && self.choices.restore.contains(&change.id)))
            && self.versions.get(&change.id) != versions.get(&change.id)
    }

    pub fn accepts(&self, review: &[LibraryChange], versions: &Versions) -> bool {
        !review
            .iter()
            .any(|change| self.needs_choice(change, versions))
    }
}

pub fn open(s: &mut Ink, library: &str) {
    s.finish_drafts();
    s.open = None;
    s.ext.design.menu = None;
    let versions = match s.ext.design.libraries.get(library) {
        Some(Found::Known { versions, .. }) => versions.clone(),
        _ => Versions::new(),
    };
    s.ext.design.review = Some(State {
        library: library.into(),
        selected: None,
        choices: Choices::default(),
        versions,
    });
}

fn close(s: &mut Ink) {
    s.ext.design.review = None;
}

fn title(action: LibraryAction) -> &'static str {
    match action {
        LibraryAction::Conflict => "Choose which version to keep",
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
    if let Some(review) = &s.token_review {
        return sync::build(s, review, layer);
    }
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
    let versions = Versions::new();
    let found = s.ext.design.libraries.get(id);
    let (review, lost, pending, versions) = match found {
        Some(Found::Known {
            review,
            lost,
            pending,
            versions,
        }) => (review, lost, *pending, versions),
        _ => (&empty, &none, false, &versions),
    };
    let mut body = col().w_full().px(16.).pb(12.).gap(4.);
    if let Some(Found::Failed(error)) = found {
        body = body.child(note(library::brief(error)));
    } else if found.is_none() {
        body = body.child(note(t("Checking library…")));
    } else if review.is_empty() {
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
                row().pt(8.).pb(2.).child(
                    text(t(title(change.action)))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                ),
            );
            if change.action == LibraryAction::Edited {
                body = body.child(note(t("Keep your edits or choose the library’s version.")));
            }
            group = Some(change.action);
        }
        body = body.child(line(s, &mut popovers, state, change, versions));
    }
    if !lost.is_empty() {
        body = body.child(row().pt(8.).child(note(tf(
            "Refreshing can’t keep your changes on {0}",
            &[&lost.join(", ")],
        ))));
    }
    let unresolved = review
        .iter()
        .filter(|change| state.needs_choice(change, versions))
        .count();
    let restoring = review.iter().any(|change| {
        change.action == LibraryAction::Edited && state.choices.restore.contains(&change.id)
    });
    let hint = if unresolved > 0 {
        tn(
            unresolved,
            "Choose again for {0} change",
            "Choose again for {0} changes",
        )
    } else {
        t("One undo step brings everything back.").to_owned()
    };
    let footer = row()
        .w_full()
        .gap(8.)
        .items_center()
        .child(
            text(hint)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate()
                .grow(1.),
        )
        .child(
            Button::new(t("Close"))
                .variant(ButtonVariant::Ghost)
                .on_press(close)
                .build(k)
                .key("review/close"),
        )
        .child(
            Button::new(t("Refresh"))
                .variant(ButtonVariant::Contrast)
                .disabled(s.ext.design.busy || unresolved > 0 || (!pending && !restoring))
                .on_press(|s: &mut Ink| {
                    if let Some(state) = s.ext.design.review.take() {
                        library::refresh_with(s, state.library.clone(), Some(state));
                    }
                })
                .build(k)
                .key("review/refresh"),
        );
    Dialog::new("library-review", tf("Review changes in {0}", &[&link.name]))
        .open(true)
        .width((s.view.size[0] - 48.).clamp(320., 560.))
        .fit()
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
    let first = letters
        .next()
        .map(|letter| letter.to_uppercase().to_string());
    t(&(first.unwrap_or_default() + letters.as_str())).to_owned()
}

/// A small sample of a color code, and nothing for other values.
pub fn swatch(code: &str) -> Option<El> {
    let k = &*kit();
    let color = rune::color::hex(code).filter(|_| code.starts_with('#'))?;
    Some(
        el().size(11., 11.)
            .shrink_by(0.)
            .radius(k.radius.xs)
            .fill(color)
            .border(1., k.c.border_strong),
    )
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
    if !detail.before.is_empty() {
        line = line
            .children(swatch(&detail.before))
            .child(small(detail.before.clone(), k.c.text_muted).max_w(150.))
            .child(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.text_faint));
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

fn line(
    s: &Ink,
    layer: &mut Vec<El>,
    state: &State,
    change: &LibraryChange,
    versions: &Versions,
) -> El {
    let k = &*kit();
    let glyph = match change.item {
        LibraryItem::Component => icon(&icons::COMPONENT, 16.).color(ink().component),
        LibraryItem::Style => icon(&super::LETTERS, 16.).color(k.c.icon_muted),
        _ => icon(&BOUND, 12.).color(k.c.icon_muted),
    };
    let name = match &change.was {
        Some(was) => format!("{} → {}", last(was), change.name),
        None => change.name.clone(),
    };
    let mut head = row().min_h(28.).gap(8.).items_center().child(glyph).child(
        text(name)
            .font(k.ty.ui)
            .color(k.c.text_base)
            .truncate()
            .grow(1.),
    );
    let key = format!("review/{:?}/{}", change.item, change.id);
    if change.item != LibraryItem::Theme && change.action != LibraryAction::Added {
        head = head.child(manager::used(s, layer, &key, change.layers.clone()));
    }
    let id = change.id.clone();
    let mut side = row().w(160.).shrink_by(0.).justify_end();
    let stale = state.needs_choice(change, versions);
    let edited = change.action == LibraryAction::Edited;
    if edited || change.action == LibraryAction::Conflict {
        let mine = if edited {
            !state.choices.restore.contains(&id)
        } else {
            state.choices.keep.contains(&id)
        };
        let version = versions[&id].clone();
        let labels = [t("Library’s"), t("Mine")];
        side = side.child(
            SegmentedControl::new(&labels, (!stale).then_some(usize::from(mine)))
                .width(Some(160.))
                .key(format!("review-side/{id}"))
                .label(tf("Version to keep for {0}", &[&change.name]))
                .on_pick(move |s: &mut Ink, index, _| {
                    if let Some(state) = &mut s.ext.design.review {
                        state.versions.insert(id.clone(), version.clone());
                        state.choices.keep.remove(&id);
                        state.choices.restore.remove(&id);
                        if edited && index == 0 {
                            state.choices.restore.insert(id.clone());
                        } else if !edited && index == 1 {
                            state.choices.keep.insert(id.clone());
                        }
                    }
                })
                .build(k),
        );
    }
    if change.action != LibraryAction::Added {
        head = head.child(side);
    }
    let more = change.details.len().saturating_sub(6);
    let details = change.details.iter().take(6).map(|own| detail(change, own));
    let mut out = col()
        .key(format!("change/{:?}/{}", change.item, change.id))
        .gap(2.)
        .pb(4.)
        .child(head)
        .children(details);
    if state.selected.as_ref() == Some(&key) {
        out = out.radius(k.radius.sm).fill(ink().field);
    }
    if stale {
        out = out.child(
            row()
                .pl(21.)
                .child(note(t("Changed since review. Choose again."))),
        );
    }
    if more > 0 {
        let more = tn(more, "{0} more change", "{0} more changes");
        out = out.child(row().pl(21.).child(note(more)));
    }
    out
}
