//! Deletion is restricted to the design named in the confirmation.

use std::sync::Arc;

use crate::widgets::Button;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog};

use super::super::{preferences, t, tf};
use crate::{
    state::Ink,
    tabs,
    theme::{ink, kit},
};

#[derive(Default)]
pub(crate) enum Activity {
    #[default]
    Ready,
    Confirm(u64, ink_owner::OwnerIdentity),
    Clearing(u64, Arc<()>),
    Cleared(u64, u64),
    Failed(u64),
}

fn selected(s: &Ink, id: u64) -> bool {
    !s.at_home && s.tab_id == id && tabs::is_open(s, id)
}

pub(in crate::settings) fn cancel(s: &mut Ink) {
    if matches!(s.ext.settings.activity, Activity::Confirm(..)) {
        s.ext.settings.activity = Activity::Ready;
    }
}

fn confirm(s: &mut Ink, _: &mut Tx) {
    let Activity::Confirm(id, ref owner) = s.ext.settings.activity else {
        return;
    };
    if !selected(s, id) || !owner.matches(&s.owner) {
        cancel(s);
        return;
    }
    let owner = s.owner.clone();
    let request = Arc::new(());
    s.ext.settings.activity = Activity::Clearing(id, request.clone());
    s.link.run(
        move || {
            let revision = owner.revision();
            owner.clear_activity().map(|()| revision)
        },
        move |s, result, _| {
            if matches!(&s.ext.settings.activity, Activity::Clearing(_, pending) if Arc::ptr_eq(pending, &request)) {
                s.ext.settings.activity = match result {
                    Ok(revision) => Activity::Cleared(id, revision),
                    Err(_) => Activity::Failed(id),
                };
            }
        },
    );
}

pub(in crate::settings) fn control(s: &Ink) -> El {
    let id = s.tab_id;
    let title = tabs::title(s, id);
    let (detail, disabled) = if selected(s, id) {
        match s.ext.settings.activity {
            Activity::Cleared(tab, revision) if tab == id && revision == s.owner.revision() => {
                (tf("{0} has no local edit activity.", &[title]), true)
            }
            Activity::Failed(tab) if tab == id => (
                t("Ink couldn’t clear all activity. Check file permissions and try again.")
                    .to_owned(),
                false,
            ),
            Activity::Clearing(tab, _) if tab == id => {
                (tf("Clearing local edit activity for {0}…", &[title]), true)
            }
            _ => (
                tf(
                    "Ink keeps edit times, names and summaries for {0} on this computer for up to 90 days.",
                    &[title],
                ),
                false,
            ),
        }
    } else {
        (t("Open a design to clear its activity.").to_owned(), true)
    };
    let design = s.owner.identity();
    let button = Button::new(t("Clear activity…"))
        .variant(ButtonVariant::Neutral)
        .disabled(disabled)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            if selected(s, id) && design.matches(&s.owner) {
                s.ext.settings.activity = Activity::Confirm(id, s.owner.identity());
                tx.focus("activity/cancel", true);
            }
        })
        .build(&kit())
        .key("activity/clear")
        .w(142.);
    preferences::setting_with_detail("Local edit activity", &detail, button)
}

pub(super) fn dialog(s: &Ink, layer: &mut Vec<El>) {
    let Activity::Confirm(id, ref owner) = s.ext.settings.activity else {
        return;
    };
    if !selected(s, id) || !owner.matches(&s.owner) {
        return;
    }
    let k = &*kit();
    let title = tf("Clear local edit activity for {0}?", &[tabs::title(s, id)]);
    let body = col().w_full().gap(18.)
        .child(text(t("Ink permanently clears the local edit activity recorded for this design and for its current recovery copy.")).font(ink().reading).wrap())
        .child(text(t("Your design, undo history and checkpoints stay intact.")).font(k.ty.ui).color(k.c.text_muted).wrap());
    let footer = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(el().grow(1.))
        .child(
            Button::new(t("Cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press(cancel)
                .build(k)
                .key("activity/cancel"),
        )
        .child(
            Button::new(t("Clear activity"))
                .variant(ButtonVariant::Danger)
                .on_press(confirm)
                .build(&crate::theme::action_kit(ButtonVariant::Danger))
                .key("activity/confirm")
                .w(136.),
        );
    Dialog::new("activity/confirmation", title)
        .width(496.)
        .focus_return("activity/clear")
        .fit()
        .child(body)
        .footer(footer)
        .on_close(cancel)
        .open(true)
        .build(k, layer);
}
