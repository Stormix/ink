use super::{COMPOSER, Chat, Delivery, Run, Thread, panel, panel::short_label, signal::waiting};
use crate::{
    icons,
    settings::{t, tf},
    state::Ink,
    tabs,
    theme::{ink, kit},
    widgets,
};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};
use rune_kit::shell::{TabItem, TabItemStatus, TabOrientation, TabOverflow, TabStrip, TabWords};

impl Thread {
    pub(super) fn lead(&self) -> u64 {
        self.parent.unwrap_or(self.id)
    }

    pub(super) fn title(&self) -> String {
        if self.parent.is_some() {
            return self.name.clone();
        }
        let prompt = self
            .turns
            .first()
            .map_or(&self.draft.text, |turn| &turn.prompt);
        if let Some(line) = prompt.lines().map(str::trim).find(|line| !line.is_empty()) {
            return short_label(line, 96);
        }
        let sent = self.turns.first().map(|turn| &turn.images);
        if let Some(image) = sent.unwrap_or(&self.mentions.images).first() {
            return image.name.clone();
        }
        self.unnamed()
    }

    fn unnamed(&self) -> String {
        let label = t(if self.planning { "Plan" } else { "New chat" });
        format!("{label} {}", self.number)
    }

    /// Its title beside the message box, where a title made from the draft would repeat it.
    pub(super) fn title_beside_draft(&self) -> String {
        if self.turns.is_empty() && self.parent.is_none() {
            self.unnamed()
        } else {
            self.title()
        }
    }
}

impl Chat {
    pub(super) fn dismiss_menus(&mut self) {
        super::history::cancel(self);
        self.comments_open = false;
        self.picker = None;
        self.more_agents = Default::default();
        self.plus = false;
        self.website = None;
    }

    pub(super) fn insert_tab(&mut self, mut thread: Thread) {
        thread.number = self.threads.iter().map(|t| t.number).max().unwrap_or(0) + 1;
        self.open_tabs.open(thread.id);
        self.threads.insert(0, thread);
    }

    pub(super) fn switch(&mut self, id: u64) {
        let Some(index) = self.threads.iter().position(|t| t.id == id) else {
            return;
        };
        let lead = self.threads[index].lead();
        self.open_tabs.open(lead);
        self.threads[..=index].rotate_right(1);
        self.active().unread = false;
        self.history = false;
        self.dismiss_menus();
    }

    fn select_tab(&mut self, lead: u64) {
        // The most recent thread in a team is also the last teammate the designer visited.
        if let Some(thread) = self.threads.iter().find(|t| t.lead() == lead) {
            self.switch(thread.id);
        }
    }

    pub(super) fn restore_tab(&mut self) {
        let Some(first) = self.threads.first() else {
            self.history = false;
            self.dismiss_menus();
            return;
        };
        let open = self.open_tabs.ids();
        if !open.contains(&first.lead()) {
            self.select_tab(open.first().copied().unwrap_or(first.lead()));
        }
    }

    fn close_tab(&mut self, lead: u64) {
        let active = self.active().lead();
        match self.open_tabs.close(lead, active) {
            Some(next) if next != active => self.select_tab(next),
            Some(_) => {}
            None => {
                let access = self.active().access;
                self.fresh(access, false, false);
            }
        }
    }

    pub(super) fn tab_status(&self, thread: &Thread) -> Option<TabItemStatus> {
        let team = || self.threads.iter().filter(|t| t.parent == Some(thread.id));
        if waiting(thread) || (thread.planning && team().any(waiting)) {
            Some(TabItemStatus::Attention)
        } else if thread.sending() || (thread.planning && team().any(Thread::sending)) {
            Some(TabItemStatus::Busy)
        } else if thread.error.is_some() || matches!(thread.run, Run::Failed) {
            Some(TabItemStatus::Failed)
        } else if thread.unread || (thread.planning && team().any(|t| t.unread)) {
            Some(TabItemStatus::Unread)
        } else {
            None
        }
    }

    pub(super) fn show_agent_footer(&self, thread: &Thread) -> bool {
        thread.parent.is_some()
            && !self.can_message(thread)
            && !thread.has_draft()
            && thread.dictation.is_none()
    }
}

/// A teammate that takes no messages has no message box, so what is added goes to its lead.
pub fn leave_teammate(s: &mut Ink) {
    let thread = s.chat.threads.first();
    let closed = thread.filter(|thread| s.chat.show_agent_footer(thread));
    if let Some(lead) = closed.and_then(|thread| thread.parent) {
        s.chat.switch(lead);
    }
}

pub(super) fn focus_active(s: &mut Ink, tx: &mut Tx) {
    let thread = s.chat.threads.first();
    if thread.is_some_and(|thread| s.chat.show_agent_footer(thread)) {
        tx.focus("chat/lead", false);
    } else {
        // It can still be on its way, or wait for a provider.
        tx.focus_when_shown(COMPOSER, false);
    }
}

pub(super) fn new_chat(s: &mut Ink, tx: &mut Tx) {
    if super::chats_shown(s) {
        super::select_chats(s, false);
    }
    if let Some(thread) = s.chat.threads.first() {
        s.chat.fresh(thread.access, false, false);
        focus_active(s, tx);
    } else {
        tx.focus_when_shown("chat/add", tx.by_keys());
    }
}

pub(super) fn cycle(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !e.mods.alt || e.mods.cmd || e.mods.ctrl || e.mods.shift {
        return false;
    }
    let forward = match e.key {
        Key::PageUp => false,
        Key::PageDown => true,
        _ => return false,
    };
    let Some(thread) = s.chat.threads.first().filter(|t| !t.draft.is_composing()) else {
        return false;
    };
    let Some(next) = s.chat.open_tabs.cycle(thread.lead(), forward) else {
        return false;
    };
    s.chat.select_tab(next);
    super::show(s);
    focus_active(s, tx);
    true
}

fn heading(title: &str, add: bool) -> El {
    row()
        .key("chat/header")
        .w_full()
        .h(42.)
        .pb(10.)
        .pl(16.)
        .pr(14.)
        .gap(8.)
        .shrink_by(0.)
        .items_center()
        .child(
            text(title)
                .key("chat/header-title")
                .font(ink().title)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(title),
        )
        .children(
            add.then(|| {
                panel::header_button("chat/new", &icons::PLUS, "New chat", new_chat).h(28.)
            }),
        )
}

pub(super) fn header(s: &Ink) -> El {
    let active = s.chat.threads.first();
    let lead = active.and_then(|thread| s.chat.find(thread.lead()));
    let title = lead.map_or_else(|| t("New chat").to_owned(), Thread::title_beside_draft);
    heading(&title, lead.is_some_and(|thread| !thread.planning))
}

pub fn chats(s: &Ink, width: f32, height: f32) -> El {
    col()
        .key("chat/chats")
        .size(width, height)
        .min_h(0.)
        .preserve_focus_on_press(true)
        .on_key_preview(cycle)
        .child(heading(tabs::title(s, s.tab_id), true))
        .child(list(s))
}

fn listed(chat: &Chat, thread: &Thread) -> bool {
    // The team tabs already show the initial assignment. Keep separate conversations and drafts.
    let Some(parent) = thread.parent else {
        return true;
    };
    thread.turns.len() != 1
        || thread.has_draft()
        || thread.dictation.is_some()
        || !chat.find(parent).is_some_and(|lead| {
            lead.turns
                .iter()
                .filter_map(|turn| turn.plan.as_ref())
                .any(|plan| {
                    plan.approved() && plan.tasks.iter().any(|task| task.child == Some(thread.id))
                })
        })
}

pub(super) fn list(s: &Ink) -> El {
    let k = &*kit();
    let mut list = col()
        .key("chat/threads")
        .focus_group()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_key(|s: &mut Ink, e, tx| {
            match e.key {
                Key::Escape if super::history::cancel(&mut s.chat) => {}
                Key::Escape if s.chat.history => panel::toggle_history(s, tx),
                Key::Escape => focus_active(s, tx),
                Key::Backspace | Key::Delete => {}
                _ => return false,
            }
            true
        });
    if s.chat.threads.is_empty() {
        list = list.child(
            text(t("No chats in this design"))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .px(16.)
                .py(8.),
        );
    }
    let selected = s.chat.threads.first().map(|thread| {
        if listed(&s.chat, thread) {
            thread.id
        } else {
            thread.lead()
        }
    });
    for thread in s
        .chat
        .threads
        .iter()
        .filter(|thread| listed(&s.chat, thread))
    {
        list = list.child(chat_row(s, thread, selected == Some(thread.id)));
    }
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(k.scroll_bar(list))
        .child(super::history::footer(s))
}

fn chat_row(s: &Ink, thread: &Thread, selected: bool) -> El {
    let k = &*kit();
    let id = thread.id;
    let title = thread.title();
    let open = s.chat.open_tabs.ids().contains(&thread.lead());
    let can_close = open && thread.parent.is_none();
    let actor = thread.actor(s);
    let name = super::agent_menu::name(s, thread);
    let status = s.chat.tab_status(thread);
    let subtitle = match thread.queued.as_ref().map(|item| &item.delivery) {
        Some(Delivery::Steering(_)) => tf("Steering {0}", &[name]),
        Some(Delivery::Queued) => tf("{0}, message queued", &[name]),
        Some(Delivery::Paused) => tf("{0}, draft", &[name]),
        None => match status {
            Some(TabItemStatus::Attention) => tf("{0} is waiting for you", &[name]),
            Some(TabItemStatus::Busy) => tf("{0} is working", &[name]),
            Some(TabItemStatus::Failed) => tf("{0} couldn’t finish", &[name]),
            Some(TabItemStatus::Unread) => tf("{0}, new reply", &[name]),
            _ if thread
                .turns
                .last()
                .and_then(|turn| turn.plan.as_ref())
                .is_some_and(|plan| !plan.approved()) =>
            {
                tf("{0} is waiting for you", &[name])
            }
            _ if thread.has_draft() => tf("{0}, draft", &[name]),
            _ => name.to_owned(),
        },
    };
    let mark = match status {
        Some(TabItemStatus::Failed) => icons::icon(&icons::ALERT, 14.).color(k.c.icon_muted),
        Some(TabItemStatus::Busy) => actor.working(),
        _ => actor.mark(),
    };
    let action = t(if open { "Open" } else { "Reopen" });
    let mut item = widgets::keyboard_button(
        row()
            .key(format!("chat/thread/{id}"))
            .w_full()
            .h(50.)
            .shrink_by(0.)
            .items_center()
            .pl(16.)
            .pr(if can_close { 44. } else { 16. })
            .gap(8.)
            .hover_group()
            .role("button")
            .a11y_selected(selected)
            .focus_selected(selected)
            .label(format!("{action} {title}, {subtitle}"))
            .help(format!(
                "{action} {title}\n{}, {}",
                super::picker::label(&s.ext.settings.t3, &thread.provider),
                t(thread.scope(&s.access).label())
            ))
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                s.chat.switch(id);
                focus_active(s, tx);
            }),
    )
    .focus_ring(1., -1., k.c.border_focus)
    .child(
        col()
            .grow(1.)
            .min_w(0.)
            .gap(3.)
            .child(
                text(&title)
                    .font(k.ty.ui_medium)
                    .truncate()
                    .help_when_truncated(&title),
            )
            .child(
                text(&subtitle)
                    .font(k.ty.ui)
                    .color(k.c.text_weak)
                    .truncate()
                    .help_when_truncated(&subtitle),
            ),
    )
    .child(
        row()
            .size(20., 16.)
            .center()
            .child(mark)
            .group_opacity(1., if thread.parent.is_none() { 0. } else { 1. }),
    );
    item = if selected {
        item.fill(ink().row).color(ink().on_row)
    } else {
        item.hover(k.c.hover)
    };
    if thread.parent.is_none() {
        item = item.child(
            panel::header_button(
                &format!("chat/delete/{id}"),
                &icons::TRASH,
                "Delete chat",
                move |s, _| super::history::ask(s, id),
            )
            .label(tf("Delete “{0}”", &[&title]))
            .pin(
                None,
                Some(11.),
                Some(if can_close { 42. } else { 14. }),
                None,
            )
            .h(28.)
            .preserve_focus_on_press(true)
            .group_opacity(0., 1.),
        );
    }
    if can_close {
        item = item.child(
            panel::header_button(
                &format!("chat/close/{id}"),
                &icons::CLOSE,
                "Close chat tab",
                move |s, tx| {
                    let history = s.chat.history;
                    s.chat.close_tab(id);
                    s.chat.history = history;
                    if tx.by_keys() {
                        tx.focus(format!("chat/thread/{id}"), true);
                    }
                },
            )
            .pin(None, Some(11.), Some(14.), None)
            .h(28.)
            .preserve_focus_on_press(true)
            .group_opacity(0., 1.),
        );
    }
    item
}

pub(super) fn strip(s: &Ink, thread: &Thread, width: f32, new_chat: El) -> El {
    let chat = &s.chat;
    let lead = thread.lead();
    // The open tab stands out as much as the browser's does.
    let mut k = (*kit()).clone();
    k.c.pressed = k.c.layer_03;
    let items = chat.open_tabs.ids().iter().filter_map(|&id| {
        let thread = chat.find(id)?;
        let tab = TabItem::new(format!("chat-{id}"), thread.title())
            .status(chat.tab_status(thread))
            .help_detail(&thread.provider.name);
        Some(tab.icon(if thread.planning {
            &icons::PLAN
        } else {
            &icons::MESSAGE
        }))
    });
    let active = format!("chat-{lead}");
    let tab_id = |tab: &str| tab.strip_prefix("chat-")?.parse::<u64>().ok();
    let strip = TabStrip::new("chat/tabs", TabOrientation::Horizontal)
        .label(t("Conversations"))
        .row_height(28.)
        .overflow_chevrons(true)
        .gap(4.)
        .tab_radius(k.radius.sm)
        .overflow(TabOverflow::ShrinkThenScroll {
            min_width: 116.,
            max_width: 164.,
            pinned_width: 32.,
            fade_width: 16.,
        })
        .words(TabWords {
            close: t("Close chat tab"),
            busy: t("Replying…"),
            unread: t("New reply"),
            ..Default::default()
        })
        .tabs(items)
        .active(Some(&active))
        .viewport_width(Some(width))
        .trailing_action(new_chat)
        .trailing_width(super::panel::HEADER_BUTTON)
        .fill(k.c.bg_base)
        .on_select(move |s: &mut Ink, tab, tx| {
            if let Some(id) = tab_id(tab) {
                s.chat.select_tab(id);
                focus_active(s, tx);
            }
        })
        .on_close(move |s: &mut Ink, tab, tx| {
            if let Some(id) = tab_id(tab) {
                s.chat.close_tab(id);
                focus_active(s, tx);
            }
        })
        .build(&k);
    strip.child(
        el().key(format!("reveal-{active}-{width}"))
            .pin(Some(0.), Some(0.), None, None)
            .on_mount_any(move |tx| {
                tx.scroll_into_view_in("chat/tabs-scroll", format!("t-{active}"))
            }),
    )
}
