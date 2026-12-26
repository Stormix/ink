use super::{COMPOSER, Chat, Run, Thread, panel::short_label};
use crate::{icons, settings::t, state::Ink, theme::kit};
use rune::{El, Key, KeyEvent, Tx, el, row};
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
        let label = t(if self.planning { "Plan" } else { "New chat" });
        format!("{label} {}", self.number)
    }
}

impl Chat {
    pub(super) fn dismiss_menus(&mut self) {
        self.comments_open = false;
        self.picker = None;
        self.more_agents = Default::default();
        self.access_picker = Default::default();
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
        if thread.sending() || (thread.planning && team().any(Thread::sending)) {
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
            && thread.draft.text.is_empty()
            && thread.dictation.is_none()
    }
}

pub(super) fn focus_active(s: &mut Ink, tx: &mut Tx) {
    let Some(thread) = s.chat.threads.first_mut() else {
        return;
    };
    thread.unread = false;
    if let Some(id) = thread
        .expanded
        .iter()
        .find_map(|k| k.strip_prefix("review/"))
    {
        tx.focus(format!("chat/review-back/{id}"), false);
    } else if s.chat.show_agent_footer(&s.chat.threads[0]) {
        tx.focus("chat/lead", false);
    } else {
        tx.focus(COMPOSER, false);
    }
}

pub(super) fn new_chat(s: &mut Ink, tx: &mut Tx) {
    let access = s.chat.active().access;
    s.chat.fresh(access, false, false);
    tx.focus(COMPOSER, false);
}

pub(super) fn cycle(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !e.mods.alt || e.mods.cmd || e.mods.ctrl || e.mods.shift || s.chat.history {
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
    focus_active(s, tx);
    true
}

pub(super) fn strip(s: &Ink, width: f32) -> Option<El> {
    let chat = &s.chat;
    let lead = chat.threads.first()?.lead();
    if chat.history {
        return None;
    }
    let k = &*kit();
    let items = chat.open_tabs.ids().iter().filter_map(|&id| {
        let thread = chat.find(id)?;
        let icon = if thread.planning {
            &icons::PLAN
        } else {
            &icons::MESSAGE
        };
        Some(
            TabItem::new(format!("chat-{id}"), thread.title())
                .icon(icon)
                .status(chat.tab_status(thread))
                .help_detail(&thread.provider.name),
        )
    });
    let active = format!("chat-{lead}");
    let tab_id = |tab: &str| tab.strip_prefix("chat-")?.parse::<u64>().ok();
    let strip = TabStrip::new("chat/tabs", TabOrientation::Horizontal)
        .label(t("Conversations"))
        .row_height(28.)
        .gap(4.)
        .tab_radius(k.radius.sm)
        .overflow(TabOverflow::ShrinkThenScroll {
            min_width: 126.,
            max_width: 190.,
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
        .viewport_width(Some(width - 14.))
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
        .build(k);
    Some(
        row()
            .h(34.)
            .w_full()
            .px(6.)
            .items_center()
            .shrink_by(0.)
            .border_sides([0., 0., 1., 0.], k.c.border_base)
            .child(strip)
            .child(
                el().key(format!("reveal-{active}-{width}"))
                    .pin(Some(0.), Some(0.), None, None)
                    .on_mount_any(move |tx| {
                        tx.scroll_into_view_in("chat/tabs-scroll", format!("t-{active}"))
                    }),
            ),
    )
}
