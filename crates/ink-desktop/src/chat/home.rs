//! Home can read open conversations, but its composer never borrows a design's draft.

use super::{Access, Thread, conversations, submit_with};
use crate::{
    settings::{self, t},
    state::Ink,
    tabs,
    theme::ink,
};
use ink_provider::{Driver, Provider};
use rune::{Color, Tx};
use rune_kit::shell::TabItemStatus;

pub(crate) struct Conversation {
    pub id: u64,
    pub title: String,
    pub name: String,
    pub pair: Option<[Color; 2]>,
    pub status: Option<&'static str>,
    pub waiting: bool,
    pub working: bool,
}

pub(crate) fn working(s: &Ink) -> Option<[Color; 2]> {
    let wet = ink().wet?;
    tabs::home_tabs(s).find_map(|(tab, _, _)| {
        let thread = tabs::chat(s, tab)?
            .threads
            .iter()
            .find(|thread| thread.sending())?;
        let pair = thread
            .turns
            .last()
            .and_then(|turn| turn.slot.map(|slot| ink().participant(&turn.author, slot)));
        Some(pair.unwrap_or_else(|| wet.agent(&thread.provider.name)))
    })
}

pub(crate) fn conversations(s: &Ink, tab: u64) -> impl Iterator<Item = Conversation> + '_ {
    tabs::chat(s, tab).into_iter().flat_map(move |chat| {
        chat.threads
            .iter()
            .filter(|thread| thread.parent.is_none())
            .map(move |thread| {
                let status = match chat.tab_status(thread) {
                    Some(TabItemStatus::Busy) => Some(t("Working")),
                    Some(TabItemStatus::Unread) => Some(t("New reply")),
                    Some(TabItemStatus::Failed) => Some(t("Failed")),
                    _ => None,
                };
                let status = if ink().wet.is_some() {
                    super::signal::status(thread).or(status)
                } else {
                    status
                };
                let last = thread.turns.last();
                let (name, pair) = if tab == s.tab_id {
                    let actor = last.map_or_else(|| thread.actor(s), |turn| turn.actor(s));
                    (actor.name, actor.pair)
                } else {
                    let pair = last.and_then(|turn| {
                        turn.slot.map(|slot| ink().participant(&turn.author, slot))
                    });
                    (
                        last.map_or(thread.name.as_str(), |turn| turn.author.as_str()),
                        pair,
                    )
                };
                Conversation {
                    id: thread.id,
                    title: thread.title(),
                    name: name.to_owned(),
                    pair,
                    status,
                    waiting: super::signal::waiting(thread).is_some(),
                    working: thread.sending(),
                }
            })
    })
}

pub(crate) fn review(s: &mut Ink, id: u64, tx: &mut Tx) {
    if let Some(thread) = s.chat.threads.iter().find(|thread| thread.id == id)
        && let Some(change) = super::signal::waiting(thread)
    {
        let proposal = change.proposal.id.clone();
        s.chat.switch(id);
        super::previews::review(s, &proposal, tx);
    } else {
        super::open_chat(s, id, tx);
    }
}

pub(crate) fn new_chat(s: &mut Ink, tab: u64, tx: &mut Tx) {
    if tabs::activate(s, tab) {
        conversations::new_chat(s, tx);
        super::open(s, tx);
    }
}

pub(crate) fn discover(s: &mut Ink) {
    super::t3::look(s);
}

pub(crate) fn available(s: &Ink, provider: &Provider) -> bool {
    let t3 = &s.ext.settings.t3;
    (provider.driver != Driver::T3
        || (ink_provider::t3::connected() && t3.model(provider).is_some()))
        && t3.all(&settings::prefs().providers).any(|p| p == provider)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
    Send,
    Attach,
    Dictate,
}

/// Called once, after the new design has a tab and its own canvas connection.
pub(crate) fn start(
    s: &mut Ink,
    tab: u64,
    provider: Provider,
    prompt: &str,
    intent: Intent,
) -> bool {
    if s.tab_id != tab
        || s.at_home
        || tabs::is_leaving(s)
        || !s.chat.threads.is_empty()
        || !available(s, &provider)
    {
        return false;
    }
    let mut thread = Thread::new(provider);
    if settings::prefs().chat_edits {
        thread.access = Access::Edit;
    }
    thread.draft.insert(prompt);
    let id = thread.id;
    s.chat.insert_tab(thread);
    super::show(s);
    super::prepare(s);
    match intent {
        Intent::Send => submit_with(s, id, false, Vec::new()),
        Intent::Attach => s.chat.plus = true,
        Intent::Dictate => s.link.post(Box::new(move |s, tx| {
            if !s.at_home && s.tab_id == tab && s.chat.current() == Some(id) {
                crate::voice::toggle(s, tx);
            }
        })),
    }
    true
}
