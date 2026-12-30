use ink_owner::{NamedCheckpoint, explain};
use rune::{El, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, DateValue};

use super::size;
use crate::{
    files::{self, Found, Loaded},
    link::guard,
    settings::{t, tf},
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
    let minutes = created / 60_000;
    let Some(date) = DateValue::new(1970, 1, 1)
        .and_then(|epoch| epoch.add_days(i32::try_from(minutes / 1440).ok()?))
    else {
        return t("Unknown date").into();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        date.year(),
        date.month(),
        date.day(),
        minutes / 60 % 24,
        minutes % 60
    )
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
    let place = crate::tabs::status(s).and_then(|status| status.place.as_ref());
    let mut visible = entries
        .iter()
        .filter(|entry| home || place.is_some_and(|p| entry.belongs_to(&s.full().id, p)))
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
        .gap(if home { 0. } else { space::GROUP })
        .children(visible.map(|entry| item(entry, home)))
}

fn item(entry: &NamedCheckpoint, home: bool) -> El {
    let k = &*kit();
    let title = if home {
        tf("{0} / {1}", &[&entry.design, &entry.name])
    } else {
        entry.name.clone()
    };
    let detail = tf(
        "{0}, r{1}, {2}",
        &[
            &date(entry.created),
            &entry.revision.to_string(),
            &size(entry.size),
        ],
    );
    let mut info = col().min_w(0.).gap(space::TIGHT).child(
        text(title.clone())
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap_anywhere(),
    );
    let data = text(detail)
        .font(if home { k.ty.mono } else { k.ty.small })
        .color(k.c.text_muted)
        .wrap()
        .help(tf("{0} bytes", &[&entry.size.to_string()]));
    let note = (!entry.note.is_empty()).then(|| {
        text(entry.note.clone())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap_anywhere()
    });
    info = if home {
        info.gap(8.).children(note).child(data)
    } else {
        info.child(data).children(note)
    };
    let restore_id = entry.id.clone();
    let name = entry.name.clone();
    let delete_id = entry.id.clone();
    let delete_name = title.clone();
    let tight = !home && crate::widgets::is_tight();
    let actions = row()
        .items_center()
        .gap(if tight { 0. } else { space::ROW })
        .child(
            Button::new(t(if tight {
                "Restore draft"
            } else {
                "Restore as draft"
            }))
            .control_size(if home {
                ControlSize::Regular
            } else {
                ControlSize::Large
            })
            .on_press(move |s: &mut Ink| restore(s, restore_id.clone(), name.clone()))
            .build(k)
            .key(format!("restore-checkpoint/{}", entry.id))
            .label(tf("Restore {0} as a draft", &[&title]))
            .w(if home { 132. } else { 174. })
            .shrink()
            .min_w(0.),
        )
        .child(el().grow(1.))
        .child(
            Button::new(t(if home { "Delete…" } else { "Delete" }))
                .variant(ButtonVariant::Ghost)
                .control_size(if home {
                    ControlSize::Regular
                } else {
                    ControlSize::Large
                })
                .on_press(move |s: &mut Ink| {
                    s.confirm = Some(Confirm::DeleteCheckpoint {
                        id: delete_id.clone(),
                        name: delete_name.clone(),
                    });
                })
                .build(k)
                .key(format!("delete-checkpoint/{}", entry.id))
                .label(tf("Delete checkpoint {0}", &[&title])),
        );
    let item = if home {
        row()
            .items_center()
            .min_h(112.)
            .py(18.)
            .border_sides([1., 0., 0., 0.], k.c.border_muted)
            .child(info.grow(1.))
            .child(actions.w(216.))
    } else {
        col().child(info.w_full()).child(actions.w_full())
    };
    item.key(format!("checkpoint/{}", entry.id))
        .role("listitem")
        .w_full()
        .gap(space::FIELD)
}
