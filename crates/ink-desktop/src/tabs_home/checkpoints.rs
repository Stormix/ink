use crate::widgets::Button;
use ink_owner::{NamedCheckpoint, explain};
use rune::{El, col, el, row, text};
use rune_kit::ButtonVariant;

use super::size;
use crate::{
    extensions::history::time,
    files::{self, Found, Loaded},
    link::guard,
    settings::{t, tf, tn},
    state::{Confirm, Ink},
    theme::{ink, kit, space},
};

#[derive(Default)]
pub(super) struct Shelf {
    read: u64,
    entries: Option<Result<Vec<NamedCheckpoint>, String>>,
}

pub(crate) fn refresh(s: &mut Ink) {
    let shelf = &mut s.home.checkpoints;
    shelf.read += 1;
    let read = shelf.read;
    let library = match s.library.clone() {
        Ok(library) => library,
        Err(error) => {
            shelf.entries = Some(Err(error));
            return;
        }
    };
    s.link.run(
        move || guard(|| library.checkpoints()),
        move |s, result, _| {
            let shelf = &mut s.home.checkpoints;
            if shelf.read == read {
                shelf.entries = Some(result.map_err(|error| explain(&error)));
            }
        },
    );
}

pub(crate) fn delete(s: &mut Ink, id: String) {
    super::change(s, "The checkpoint couldn’t be deleted", move |library| {
        library.delete_checkpoint(&id)
    });
}

fn restore(s: &mut Ink, id: String, name: String) {
    let Ok(library) = s.library.clone() else {
        return;
    };
    files::bring_in(
        s,
        name,
        Some(format!("checkpoint/{id}")),
        t("The checkpoint couldn’t be restored").to_owned(),
        move || {
            let owner = library.restore_checkpoint(&id).map_err(|e| explain(&e))?;
            Ok(Found::New(Loaded {
                owner,
                notes: vec![],
            }))
        },
        |s, _| super::refresh(s),
    );
}

fn date(created: u64) -> String {
    if time::local(created).is_none() {
        return t("Unknown date").into();
    }
    tf("{0}, {1}", &[&time::day(created), &time::clock(created)])
}

pub(crate) fn entries(s: &Ink) -> &[NamedCheckpoint] {
    s.home
        .checkpoints
        .entries
        .as_ref()
        .and_then(|result| result.as_deref().ok())
        .unwrap_or_default()
}

fn belongs(s: &Ink, entry: &NamedCheckpoint) -> bool {
    crate::tabs::status(s)
        .and_then(|status| status.place.as_ref())
        .is_some_and(|p| entry.belongs_to(&s.full().id, p))
}

pub(crate) fn usage_for(s: &Ink) -> El {
    if !matches!(s.home.checkpoints.entries, Some(Ok(_))) {
        return el();
    }
    let (count, bytes) = entries(s)
        .iter()
        .filter(|entry| belongs(s, entry))
        .fold((0, 0), |(count, bytes), entry| {
            (count + 1, bytes + entry.size)
        });
    text(tf(
        "{0}, {1}",
        &[
            &tn(count, "{0} checkpoint", "{0} checkpoints"),
            &size(bytes),
        ],
    ))
    .key("checkpoint-usage")
    .font(kit().ty.ui_medium)
    .color(kit().c.text_muted)
    .wrap()
}

pub(crate) fn usage(s: &Ink) -> El {
    let Some(Ok(entries)) = &s.home.checkpoints.entries else {
        return el();
    };
    let bytes: u64 = entries.iter().map(|e| e.size).sum();
    text(tf("{0} in library", &[&size(bytes)]))
        .key("checkpoint-usage")
        .help(tf("{0} bytes", &[&bytes.to_string()]))
        .font(kit().ty.mono)
        .color(kit().c.text_muted)
}

pub(super) fn home(s: &Ink) -> El {
    if matches!(&s.home.checkpoints.entries, Some(Ok(items)) if items.is_empty()) {
        return super::designs::empty(
            t("No checkpoints"),
            t(
                "Save a checkpoint in History to keep a revision here, even after you delete the draft.",
            ),
        );
    }
    col()
        .w_full()
        .pt(20.)
        .child(
            row()
                .w_full()
                .h(42.)
                .child(text(t("Checkpoints")).font(ink().panel_title).grow(1.))
                .child(usage(s)),
        )
        .child(list(s, true))
}

pub(crate) fn list(s: &Ink, home: bool) -> El {
    let k = &*kit();
    let message = |label: &str| {
        text(label.to_owned())
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap_anywhere()
    };
    let entries = match &s.home.checkpoints.entries {
        Some(Ok(entries)) => entries,
        Some(Err(error)) => return message(error).role("alert"),
        None => return message(t("Loading checkpoints…")).role("status"),
    };
    let mut visible = entries
        .iter()
        .filter(|entry| home || belongs(s, entry))
        .peekable();
    if visible.peek().is_none() {
        return message(if home {
            t(
                "Save a checkpoint in History to keep a revision here, even after you delete the draft.",
            )
        } else {
            t(
                "Checkpoints stay on this computer until you delete them. Find them on Home, even after you delete this draft.",
            )
        });
    }
    col()
        .key("checkpoint-list")
        .role("list")
        .label(t("Checkpoints"))
        .w_full()
        .gap(if home { 0. } else { 42. })
        .children(visible.map(|entry| item(s, entry, home)))
}

fn item(s: &Ink, entry: &NamedCheckpoint, home: bool) -> El {
    let k = &*kit();
    let title = if home {
        tf("{0} / {1}", &[&entry.design, &entry.name])
    } else {
        entry.name.clone()
    };
    let revision = format!("r{}", entry.revision);
    let date = date(entry.created);
    let bytes = size(entry.size);
    let note = (!entry.note.is_empty()).then(|| {
        text(&entry.note)
            .font(k.ty.ui)
            .color(if home { k.c.text_base } else { k.c.text_muted })
            .wrap_anywhere()
    });
    let measure = |value: &str| text(value).font(k.ty.mono).color(k.c.text_muted);
    let info = if home {
        col()
            .min_w(0.)
            .gap(8.)
            .child(text(&title).font(k.ty.ui_medium).wrap_anywhere())
            .children(note)
            .child(
                measure(&tf("{0}, {1}, {2}", &[&date, &revision, &bytes]))
                    .wrap()
                    .help(tf("{0} bytes", &[&entry.size.to_string()])),
            )
    } else {
        col()
            .w_full()
            .gap(6.)
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .child(
                        text(&title)
                            .font(ink().layer_active)
                            .grow(1.)
                            .min_w(0.)
                            .wrap_anywhere(),
                    )
                    .child(
                        measure(&revision)
                            .shrink()
                            .truncate()
                            .help_when_truncated(revision),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .child(text(date).font(k.ty.ui).grow(1.).min_w(0.).wrap())
                    .child(measure(&bytes).help(tf("{0} bytes", &[&entry.size.to_string()]))),
            )
            .children(note)
    };
    let restore_id = entry.id.clone();
    let name = entry.name.clone();
    let delete_id = entry.id.clone();
    let delete_name = title.clone();
    let open = Button::new(t(if home {
        "Restore as draft"
    } else {
        "Open as a new draft"
    }))
    .on_press(move |s: &mut Ink| restore(s, restore_id.clone(), name.clone()))
    .build(k)
    .key(format!("restore-checkpoint/{}", entry.id))
    .label(tf("Open {0} as a new draft", &[&title]));
    let delete = Button::new(t(if home { "Delete…" } else { "Delete" }))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Ink| {
            s.confirm = Some(Confirm::DeleteCheckpoint {
                id: delete_id.clone(),
                name: delete_name.clone(),
            });
        })
        .build(k)
        .key(format!("delete-checkpoint/{}", entry.id))
        .label(tf("Delete {0}", &[&title]));
    let item = if home {
        row()
            .items_center()
            .min_h(112.)
            .py(18.)
            .border_sides([1., 0., 0., 0.], k.c.border_muted)
            .gap(space::FIELD)
            .child(info.grow(1.))
            .child(
                row()
                    .items_center()
                    .w(216.)
                    .child(open.w(132.))
                    .child(el().grow(1.))
                    .child(delete),
            )
    } else {
        let actions = if crate::extensions::right_width(s) < 260. {
            col()
                .w_full()
                .gap(6.)
                .child(open.w_full())
                .child(delete.w_full())
        } else {
            row()
                .w_full()
                .gap(12.)
                .child(open.grow(1.).min_w(0.))
                .child(delete.w(70.))
        };
        col().gap(14.).child(info).child(actions)
    };
    item.key(format!("checkpoint/{}", entry.id))
        .role("listitem")
        .w_full()
}
