//! Messages that other parts of the editor start with a skill, a layer and a few words.

use rune::Tx;

use super::{compose, mentions, skills};
use crate::{state::Ink, tabs};

/// Tags a layer in the message box and adds a skill with the start of a request. Nothing is sent.
pub fn draft_with_skill(s: &mut Ink, layer: &str, skill: &str, ask: &str, tx: &mut Tx) {
    if s.at_home || tabs::is_leaving(s) {
        return;
    }
    let Some(tag) = mentions::capture(s, layer, true) else {
        return;
    };
    let block = format!("{}{skill}\n{ask}", skills::PREFIX);
    // Pressing the button again returns to the same draft.
    let there = |text: &str| text.contains(block.trim_end());
    let waiting = &s.chat.pending_mentions;
    let staged = there(&s.chat.pending_text) && waiting.iter().any(|l| l.same_target(&tag));
    let drafted = s.chat.threads.first().is_some_and(|thread| {
        let tagged = |l: &super::Layer| {
            l.same_target(&tag) && thread.draft.pills().any(|(_, token)| token == l.token)
        };
        there(&thread.draft.text) && thread.mentions.layers.iter().any(tagged)
    });
    if !staged && !drafted {
        s.chat.pending_mentions.retain(|l| !l.same_target(&tag));
        s.chat.pending_mentions.push(tag);
        s.chat.stage_text(&block);
    }
    compose(s, tx);
}
