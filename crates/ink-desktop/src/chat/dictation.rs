use ink_provider::Provider;
use ink_voice::draft::Before;
use rune::Tx;

use super::{Chat, Thread, composer_shown, panel::COMPOSER};
use crate::state::Ink;

/// Pressing a control in the composer keeps the keyboard in the message.
pub fn focus(s: &Ink, tx: &mut Tx) {
    if composer_shown(s) && !s.chat.threads.is_empty() {
        tx.focus(COMPOSER, false);
    }
}

/// A thread's `dictation` says which recording its draft waits for, and moves with the draft.
impl Chat {
    /// Marks the draft on screen as the one recording `id` is for.
    pub fn dictate(&mut self, id: u64) -> Option<Before> {
        if !self.can_message(self.threads.first()?) {
            return None;
        }
        let thread = self.active();
        thread.dictation = Some(id);
        let (start, end) = thread.draft.range();
        Some(Before {
            text: thread.draft.text.clone(),
            selection: start..end,
        })
    }

    fn dictated(&mut self, id: u64) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|t| t.dictation == Some(id))
    }

    /// The provider and draft of the thread that recording `id` is for.
    pub fn dictating(&self, id: u64) -> Option<(&Provider, &str)> {
        let thread = self.threads.iter().find(|t| t.dictation == Some(id))?;
        Some((&thread.provider, &thread.draft.text))
    }

    /// Whether the message box is for the thread with this id.
    pub fn shows(&self, thread: u64) -> bool {
        self.current() == Some(thread)
    }

    /// Whether the draft on screen is the one recording `id` is for.
    pub fn dictates(&self, id: u64) -> bool {
        self.threads
            .first()
            .is_some_and(|t| t.dictation == Some(id))
    }

    pub fn end_dictation(&mut self, id: u64) {
        if let Some(thread) = self.dictated(id) {
            thread.dictation = None;
        }
    }

    /// Adds `spoken` as one undo step and returns the thread. `None` while an input method is in
    /// the middle of a word.
    pub fn place(&mut self, id: u64, before: &Before, spoken: &str) -> Option<u64> {
        let thread = self.dictated(id)?;
        let draft = &mut thread.draft;
        if draft.is_composing() {
            return None;
        }
        let (start, end) = draft.range();
        let change = before.place(&draft.text, start..end, spoken);
        draft.set_selection(change.at.start, change.at.end);
        draft.insert(&change.text);
        draft.set_selection(change.selection.start, change.selection.end);
        thread.dictation = None;
        Some(thread.id)
    }

    pub fn is_replying(&self) -> bool {
        self.threads.first().is_some_and(Thread::sending)
    }

    /// Whether an input method is halfway through a word in the message.
    pub fn is_composing(&self) -> bool {
        let thread = self.threads.first();
        thread.is_some_and(|thread| thread.draft.focused && thread.draft.is_composing())
    }

    pub fn has_menu(&self) -> bool {
        self.comments_open
            || self.picker.is_some()
            || self.more_agents.is_open()
            || self.access_picker.is_open()
    }
}
