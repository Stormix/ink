mod transcript;

use super::{Chat, Link, Thread, next_id};
use crate::{
    settings::{t, tf},
    state::Ink,
    tabs,
    theme::kit,
    widgets,
};
use anyhow::Result;
use ink_owner::Owner;
use rune::{El, GridTrack, col, el, row, text};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};
use transcript::Transcript;

#[derive(Default)]
pub(super) struct Local {
    pub(super) enabled: bool,
    confirm: Option<Remove>,
    pending: Option<u64>,
    checked: Option<Instant>,
    saved: Option<u64>,
    error: Option<String>,
}

#[derive(Clone, Copy)]
enum Remove {
    One(u64),
    All,
    Disable,
}

impl Remove {
    fn includes(self, thread: &Thread) -> bool {
        match self {
            Self::One(id) => thread.lead() == id,
            Self::All => true,
            Self::Disable => false,
        }
    }
}

impl Chat {
    pub(crate) fn load(owner: &Owner, doc: &ink_model::Document) -> Self {
        let mut chat = Self::default();
        let result = owner.load_chats().and_then(|bytes| {
            if let Some(bytes) = bytes {
                let saved: Transcript = serde_json::from_slice(&bytes)?;
                saved.restore(&mut chat, doc)?;
                let lineage = owner.activity().ok().map(|log| log.lineage);
                for turn in chat.threads.iter_mut().flat_map(|t| &mut t.turns) {
                    turn.recovery.restore(lineage);
                }
                chat.local.enabled = true;
                chat.local.saved = Some(chat.stamp());
            }
            Ok(())
        });
        if let Err(e) = result {
            chat.local.error = Some(format!("{} {e}", t("Couldn’t open saved chats.")));
        }
        chat
    }

    // Replies only grow during streaming. Avoid copying or serializing old turns on idle ticks.
    fn stamp(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        for thread in &self.threads {
            thread.id.hash(&mut hash);
            thread.provider.id.hash(&mut hash);
            thread.provider.model.hash(&mut hash);
            (thread.access == super::Access::Off).hash(&mut hash);
            thread.draft.text.hash(&mut hash);
            for pill in thread.draft.pills() {
                pill.hash(&mut hash);
            }
            std::mem::discriminant(&thread.run).hash(&mut hash);
            for turn in &thread.turns {
                turn.recovery.hash(&mut hash);
            }
            if let Some(last) = thread.turns.last() {
                last.id.hash(&mut hash);
                last.reply.len().hash(&mut hash);
                last.follow_ups.len().hash(&mut hash);
            }
        }
        hash.finish()
    }

    pub(crate) fn save_chats(&mut self, owner: &Owner, link: &Arc<Link>, tab: u64) {
        if !self.local.enabled
            || self.local.pending.is_some()
            || self
                .local
                .checked
                .is_some_and(|then| then.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.local.checked = Some(Instant::now());
        let stamp = self.stamp();
        if self.local.saved == Some(stamp) || self.local.error.is_some() {
            return;
        }
        let saved = Transcript::capture(self, |_| true);
        let store = owner.chat_store();
        let ticket = next_id();
        self.local.pending = Some(ticket);
        link.run(
            move || store.save(Some(&serde_json::to_vec(&saved)?)),
            move |s, result, _| {
                let Some(chat) = tabs::chat_mut(s, tab) else {
                    return;
                };
                if chat.local.pending != Some(ticket) {
                    return;
                }
                chat.local.pending = None;
                match result {
                    Ok(()) => chat.local.saved = Some(stamp),
                    Err(error) => {
                        chat.local.error = Some(error.to_string());
                        tabs::with(s, tab, |s| {
                            s.fail(t("Couldn’t save chats"), error.to_string())
                        });
                    }
                }
            },
        );
    }

    fn store(&mut self, owner: &Owner, remove: Option<Remove>) -> Result<()> {
        let keep = !matches!(remove, Some(Remove::Disable));
        let data = keep
            .then(|| {
                serde_json::to_vec(&Transcript::capture(self, |t| {
                    !remove.is_some_and(|r| r.includes(t))
                }))
            })
            .transpose()?;
        self.local.pending = None;
        owner.chat_store().save(data.as_deref())?;
        self.local.enabled = keep;
        self.local.error = None;
        self.local.saved = keep.then(|| self.stamp());
        Ok(())
    }
}

pub(crate) fn flush(s: &mut Ink) -> bool {
    if !s.chat.local.enabled
        || (s.chat.local.pending.is_none() && s.chat.local.saved == Some(s.chat.stamp()))
    {
        return true;
    }
    if let Err(e) = s.chat.store(&s.owner, None) {
        s.fail(t("Couldn’t save chats"), e.to_string());
        return false;
    }
    true
}

pub(super) fn ask(s: &mut Ink, id: u64) {
    s.chat.local.confirm = Some(Remove::One(id));
}

pub(super) fn cancel(chat: &mut Chat) -> bool {
    chat.local.confirm.take().is_some()
}

fn update(s: &mut Ink, remove: Option<Remove>) {
    if s.saving || tabs::is_leaving(s) {
        return s.fail(
            t("Wait for the design to finish saving"),
            t("Try again in a moment."),
        );
    }
    if let Some(action) = remove {
        if s.chat
            .threads
            .iter()
            .any(|t| action.includes(t) && (t.sending() || t.dictation.is_some()))
        {
            return s.fail(
                t("This chat is still active"),
                t("Stop the reply or dictation before deleting the chat."),
            );
        }
    }
    if (s.chat.local.enabled || remove.is_none())
        && let Err(e) = s.chat.store(&s.owner, remove)
    {
        return s.fail(t("Couldn’t update saved chats"), e.to_string());
    }
    s.chat.local.confirm = None;
    let Some(action @ (Remove::One(_) | Remove::All)) = remove else {
        return;
    };
    let chat = &mut s.chat;
    chat.threads.retain(|t| !action.includes(t));
    chat.open_tabs
        .retain(|id| chat.threads.iter().any(|t| t.id == *id));
    chat.viewer = None;
    chat.preview_from = None;
    chat.dismiss_menus();
    chat.restore_tab();
    chat.history = true;
    chat.local.saved = chat.local.enabled.then(|| chat.stamp());
}

fn action(key: &str, label: &'static str, press: impl Fn(&mut Ink) + 'static) -> El {
    let k = &*kit();
    widgets::keyboard_button(
        row()
            .key(key)
            .role("button")
            .label(t(label))
            .h(28.)
            .items_center()
            .hover(k.c.hover)
            .on_press(press)
            .font(k.ty.ui_medium)
            .child(text(t(label)).truncate()),
    )
}

pub(super) fn footer(s: &Ink) -> El {
    let k = &*kit();
    let local = &s.chat.local;
    let panel = col()
        .key("chat/local-history")
        .w_full()
        .shrink_by(0.)
        .fill(k.c.layer_01)
        .child(el().w_full().h(1.).fill(k.c.border_base));
    let mut content = col().w_full().px(16.).pt(11.).pb(12.).gap(4.);
    let title = |label| text(t(label)).font(k.ty.ui_medium).truncate();
    let detail = |label| {
        text(t(label))
            .font(k.ty.ui)
            .color(k.c.text_weak)
            .wrap()
            .min_h(36.)
    };
    if let Some(remove) = local.confirm {
        let (heading, description, confirm) = match remove {
            Remove::All => (
                "Delete all chats?",
                "This removes this design’s chats and drafts from this device.",
                "Delete all chats",
            ),
            Remove::One(_) => (
                "Delete this chat?",
                "This removes the conversation and its drafts from this device.",
                "Delete chat",
            ),
            Remove::Disable => (
                "Stop saving chats?",
                "Saved chats will be deleted from this device. Open chats stay until you close the design.",
                "Stop saving",
            ),
        };
        let heading = match remove {
            Remove::One(id) => s
                .chat
                .find(id)
                .map(|thread| tf("Delete “{0}”?", &[&thread.title()])),
            _ => None,
        }
        .unwrap_or_else(|| t(heading).to_owned());
        content = content
            .child(
                row().h(20.).items_center().child(
                    text(&heading)
                        .font(k.ty.ui_medium)
                        .truncate()
                        .help_when_truncated(&heading),
                ),
            )
            .child(detail(description))
            .child(
                row()
                    .w_full()
                    .mt(2.)
                    .gap(12.)
                    .child(
                        action("chat/history-cancel", "Cancel", |s| {
                            cancel(&mut s.chat);
                        })
                        .w(98.),
                    )
                    .child(
                        action("chat/history-confirm", confirm, move |s| {
                            update(s, Some(remove))
                        })
                        .grow(1.)
                        .min_w(0.),
                    ),
            );
    } else {
        let label = "Keep chats on this device";
        let description = "Save messages and drafts for this design without attachments.";
        let on = local.enabled;
        content = content
            .child(
                widgets::switch(on, t(label))
                    .on_toggle(move |s: &mut Ink| {
                        if on {
                            s.chat.local.confirm = Some(Remove::Disable);
                        } else {
                            update(s, None);
                        }
                    })
                    .build()
                    .key("chat/history-toggle")
                    .description(t(description))
                    .grid_columns(&[GridTrack::new(0., 1.), GridTrack::auto()])
                    .w_full()
                    .h(20.)
                    .gap(8.)
                    .items_center()
                    .child(title(label).a11y_hidden().grid_place(0, 1, 0, 1).min_w(0.)),
            )
            .child(detail(description));
        if on {
            content = content.child(
                action("chat/history-delete-all", "Delete all chats…", |s| {
                    s.chat.local.confirm = Some(Remove::All);
                })
                .font(k.ty.ui)
                .color(k.c.text_weak),
            );
        }
        if let Some(error) = &local.error {
            content = content.child(
                text(error)
                    .font(k.ty.ui)
                    .wrap_anywhere()
                    .color(k.c.danger.fg),
            );
            if on {
                content = content.child(action("chat/history-retry", "Try again", |s| {
                    update(s, None)
                }));
            }
        }
    }
    panel.child(content)
}
