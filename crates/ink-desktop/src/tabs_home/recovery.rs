//! Recovery actions always target the listed copy, never the position of its row.

use crate::widgets::Button;
use ink_owner::{
    Place, Recovery, RecoveryAuthor, RecoveryDetails, RecoveryOriginal as Original, explain,
};
use rune::{El, LocalTime, ScrollSpec, Tx, col, el, row, text};
use rune_kit::ButtonVariant;

use super::{designs, layout};
use crate::{
    files::{self, Found, Loaded},
    icons::{self, icon},
    settings::{t, tf, tn},
    state::{Confirm, Ink},
    tabs,
    theme::{ink, kit, stripe, weighted},
};

const HEIGHT: f32 = 320.;

fn restore(s: &mut Ink, id: String, name: String) {
    let Ok(library) = s.library.clone() else {
        return;
    };
    let work = id.clone();
    files::bring_in(
        s,
        name.clone(),
        Some(id.clone()),
        t("The work couldn’t be restored").to_owned(),
        move || {
            let owner = library
                .restore(&work)
                .map_err(|error| explain(&error))?
                .owner;
            Ok(Found::New(Loaded {
                owner,
                notes: vec![],
            }))
        },
        move |s, tab| {
            s.home.recoveries.retain(|work| work.id != id);
            s.home.details.remove(&id);
            if s.home.reading_recoveries || s.home.reading_entries {
                super::refresh(s);
            }
            tabs::with(s, tab, |s| {
                let status = s.owner.status();
                let message = if matches!(status.place, Some(Place::Draft(_))) {
                    "Restored as a new draft."
                } else if let Some(change) = status.external {
                    if change.missing {
                        "The file is missing. Save a copy to keep your edits."
                    } else {
                        "The file changed on disk. Save a copy to keep both versions."
                    }
                } else {
                    "Restored. Save to keep the edits in the file."
                };
                s.say(name, t(message));
            });
        },
    );
}

fn clock(ms: u64) -> Option<String> {
    let at = LocalTime::at(i64::try_from(ms).ok()?);
    (ms != 0).then(|| format!("{:02}:{:02}", at.hour, at.minute))
}

fn kept(work: &Recovery) -> String {
    clock(work.kept).map_or_else(
        || t("Time unavailable").to_owned(),
        |time| tf("Kept until {0}", &[&time]),
    )
}

fn location(work: &Recovery) -> String {
    let Some(path) = &work.path else {
        return t("No saved file").to_owned();
    };
    match (path.parent().and_then(|p| p.file_name()), path.file_name()) {
        (Some(folder), Some(file)) => {
            format!("{} / {}", folder.to_string_lossy(), file.to_string_lossy())
        }
        _ => files::display(path),
    }
}

fn status(details: &RecoveryDetails) -> String {
    match details.original {
        Original::Busy => t("File open elsewhere"),
        Original::Changed => t("File changed on disk"),
        Original::Missing => t("File not found"),
        Original::Unsaved => t("Unsaved design"),
        Original::Unknown => t("File status unavailable"),
        Original::Unchanged => {
            if let Some(time) = details.modified.and_then(clock) {
                return tf("File modified at {0}", &[&time]);
            }
            t("Unsaved changes")
        }
    }
    .to_owned()
}

fn author(change: &RecoveryAuthor) -> El {
    let k = kit();
    let pair = match change.slot {
        Some(slot) => stripe(ink().participant(&change.author, slot)),
        None => el().fill(ink().selection),
    };
    row()
        .role("listitem")
        .w_full()
        .h(22.)
        .shrink_by(0.)
        .items_center()
        .gap(10.)
        .child(pair.size(32., 8.))
        .child(
            text(change.author.as_str())
                .font(k.ty.ui)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help(change.author.as_str()),
        )
        .child(
            text(tn(change.count, "{0} change", "{0} changes"))
                .font(k.ty.mono)
                .color(k.c.text_weak),
        )
}

fn summary(details: &RecoveryDetails) -> El {
    let k = &*kit();
    let authors = details.changes.as_deref().filter(|items| !items.is_empty());
    if let Some(authors) = authors {
        let label = details.modified.and_then(clock).map_or_else(
            || t("Changes since the last save").to_owned(),
            |time| tf("Unsaved changes. File modified at {0}", &[&time]),
        );
        let list = col()
            .key("recovery/authors")
            .w_full()
            .h(72.)
            .role("list")
            .label(t("Unsaved changes"))
            .scroll(ScrollSpec::default())
            .children(authors.iter().map(author));
        return col()
            .w_full()
            .gap(8.)
            .child(text(label).font(k.ty.ui_medium).truncate())
            .child(k.scroll_bar(list));
    }
    let detail = match details.original {
        Original::Busy => "Restore opens a new draft. The open file stays as it is.",
        Original::Changed => {
            "Restore opens the recovery copy. Ink will warn you before you replace the changed file."
        }
        Original::Missing => {
            "The drive may be disconnected. Restore opens this copy as a new draft."
        }
        Original::Unsaved => "Restore opens this copy as a new draft.",
        Original::Unknown | Original::Unchanged => {
            "The change details are unavailable. Restore opens the unsaved work."
        }
    };
    col()
        .w_full()
        .pt(5.)
        .gap(11.)
        .child(text(status(details)).font(k.ty.ui_medium))
        .child(
            text(t(detail))
                .font(ink().reading)
                .color(k.c.text_weak)
                .wrap(),
        )
}

fn actions(work: &Recovery, details: &RecoveryDetails) -> El {
    let k = &*kit();
    let (id, name) = (work.id.clone(), work.name.clone());
    let open = matches!(details.original, Original::Unchanged | Original::Changed);
    let mut buttons = col().w_full().gap(6.).child(
        Button::new(t("Restore"))
            .variant(ButtonVariant::Contrast)
            .on_press(move |s: &mut Ink| restore(s, id.clone(), name.clone()))
            .build(k)
            .w_full()
            .key("recovery/restore")
            .label(tf("Restore {0}", &[&work.name])),
    );
    if open && let Some(path) = work.path.clone() {
        let name = work.name.clone();
        buttons = buttons.child(
            Button::new(t("Open the file"))
                .on_press(move |s: &mut Ink| {
                    let name = name.clone();
                    files::open_place(s, Place::File(path.clone()), move |s, tab| {
                        tabs::with(s, tab, |s| {
                            s.say(name, t("Opened the file. The recovery copy stays on Home."));
                        });
                    });
                })
                .build(k)
                .w_full()
                .key("recovery/open-file"),
        );
    }
    let (id, name) = (work.id.clone(), work.name.clone());
    buttons.child(
        Button::new(t("Discard…"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut Ink| {
                s.confirm = Some(Confirm::DiscardRecovery {
                    id: id.clone(),
                    name: name.clone(),
                });
            })
            .build(k)
            .w_full()
            .h(26.)
            .key("recovery/discard")
            .label(tf("Discard recovered work on {0}…", &[&work.name])),
    )
}

fn hero(s: &Ink, work: &Recovery, details: &RecoveryDetails, width: f32) -> El {
    let k = &*kit();
    let preview = layout::preview_width(width);
    let entry = s.home.entries.iter().find(
        |entry| matches!(&entry.place, Place::File(path) if Some(path) == work.path.as_ref()),
    );
    let art = match entry.filter(|entry| entry.thumbnail.is_some()) {
        Some(entry) => designs::picture(&s.home, entry, preview, HEIGHT)
            .help(t("Last file preview. Recovered edits may look different.")),
        None => col()
            .size(preview, HEIGHT)
            .center()
            .gap(12.)
            .child(icon(&icons::HISTORY, 20.).color(k.c.icon_muted))
            .child(text(t("Recovery copy")).font(k.ty.ui).color(k.c.text_muted)),
    };
    let info = col()
        .w(width - preview)
        .h(HEIGHT)
        .px(24.)
        .pt(17.)
        .border_sides([0., 0., 0., 1.], k.c.border_muted)
        .child(
            col()
                .h(92.)
                .w_full()
                .child(
                    text(work.name.as_str())
                        .font(ink().display)
                        .mb(7.)
                        .truncate()
                        .help(work.name.as_str()),
                )
                .child(
                    text(kept(work))
                        .font(k.ty.ui_medium)
                        .mb(5.)
                        .color(k.c.text_weak),
                )
                .child(
                    text(location(work))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .truncate()
                        .help(work.path.as_deref().map(files::display).unwrap_or_default()),
                ),
        )
        .child(summary(details).h(110.))
        .child(actions(work, details));
    row()
        .key("recovered")
        .role("group")
        .label(t("Recovered work"))
        .size(width, HEIGHT)
        .border(1., k.c.border_muted)
        .child(art)
        .child(info)
}

fn other(work: &Recovery, details: &RecoveryDetails, compact: bool) -> El {
    let k = &*kit();
    let id = work.id.clone();
    let where_kept = work
        .path
        .as_deref()
        .map(files::display)
        .unwrap_or_else(|| location(work));
    let button = row()
        .key(format!("recovery/{}", work.id))
        .w_full()
        .h(if compact { 44. } else { 60. })
        .pl(8.)
        .pr(12.)
        .items_center()
        .border_sides([1., 0., 0., 0.], k.c.border_muted)
        .role("button")
        .label(tf(
            "Review {0}, {1}, {2}",
            &[&work.name, &kept(work), &status(details)],
        ))
        .help(where_kept);
    k.interactive(button)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., -2., k.c.border_focus)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.home.reviewed_recovery = Some(id.clone());
            tx.scroll_into_view("recovered");
            tx.focus("recovery/restore", tx.by_keys());
        })
        .child(
            col()
                .w(298.)
                .pr(18.)
                .gap(4.)
                .child(
                    text(work.name.as_str())
                        .font(weighted(ink().reading, 500.))
                        .truncate(),
                )
                .children((!compact).then(|| {
                    text(location(work))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .truncate()
                })),
        )
        .child(
            text(kept(work))
                .w(194.)
                .font(k.ty.mono)
                .color(k.c.text_weak)
                .truncate(),
        )
        .child(
            text(status(details))
                .grow(1.)
                .min_w(0.)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate(),
        )
        .child(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.icon_base))
}

pub(super) fn view(s: &Ink, listed: &[&Recovery], width: f32) -> El {
    let Some(first) = listed.first().copied() else {
        return el();
    };
    let current = listed
        .iter()
        .copied()
        .find(|work| s.home.reviewed_recovery.as_ref() == Some(&work.id))
        .unwrap_or(first);
    let compact = !super::placement(s).docked;
    let fallback = RecoveryDetails::default();
    let unsaved = RecoveryDetails {
        original: Original::Unsaved,
        ..Default::default()
    };
    let details = |work: &Recovery| {
        s.home
            .details
            .get(&work.id)
            .unwrap_or(if work.path.is_some() {
                &fallback
            } else {
                &unsaved
            })
    };
    let mut group = col()
        .w_full()
        .gap(24.)
        .child(hero(s, current, details(current), width));
    if listed.len() > 1 {
        group = group.child(
            col().w_full().children(
                listed
                    .iter()
                    .copied()
                    .filter(|work| work.id != current.id)
                    .map(|work| other(work, details(work), compact)),
            ),
        );
    }
    group
}
