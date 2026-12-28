use super::{COMPOSER, Chat, Run, Thread, panel::short_label};
use crate::{icons, settings::t, state::Ink, theme::kit};
use rune::{El, Key, KeyEvent, Tx, el};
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
    super::show(s);
    focus_active(s, tx);
    true
}

/// Rune keeps a place for an icon in every tab, and draws an empty one without it.
fn without_icon(mut slot: El) -> El {
    let mut parts = slot.children.iter_mut();
    if let Some(pill) = parts.find(|part| part.key_ref() == Some("pill")) {
        pill.children
            .retain(|part| part.key_ref() != Some("avatar"));
        *pill = std::mem::replace(pill, el()).pl(10.);
    }
    slot
}

pub(super) fn strip(s: &Ink, thread: &Thread, width: f32, card: bool, new_chat: El) -> El {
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
        // The left panel has no room for an icon that every tab has.
        Some(if thread.planning {
            tab.icon(&icons::PLAN)
        } else if card {
            tab.icon(&icons::MESSAGE)
        } else {
            tab.decorate(|slot, _| without_icon(slot))
        })
    });
    let active = format!("chat-{lead}");
    let tab_id = |tab: &str| tab.strip_prefix("chat-")?.parse::<u64>().ok();
    let strip = TabStrip::new("chat/tabs", TabOrientation::Horizontal)
        .label(t("Conversations"))
        .row_height(28.)
        // The left panel has no room for them. The tabs fade there and still scroll.
        .overflow_chevrons(card)
        .gap(4.)
        .tab_radius(k.radius.sm)
        .overflow(TabOverflow::ShrinkThenScroll {
            min_width: if card { 116. } else { 96. },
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
