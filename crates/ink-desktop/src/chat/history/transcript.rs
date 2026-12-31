//! An allowlist of readable content. Sessions, provider commands, grants and tools stay in memory.
use super::super::{
    Access, Chat, Driver, Layer, Message, Provider, Run, Thread, Turn, next_id, team,
};
use crate::icons;
use anyhow::{Result, ensure};
use ink_model::Document;
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Deserialize, Serialize)]
pub(super) struct Transcript {
    version: u8,
    chats: Vec<SavedChat>,
}

#[derive(Deserialize, Serialize)]
struct SavedChat {
    provider_id: String,
    name: String,
    model: String,
    chat_only: bool,
    draft: String,
    mentions: Vec<(Range<usize>, Reference)>,
    turns: Vec<SavedTurn>,
    stopped: bool,
}

#[derive(Deserialize, Serialize)]
struct SavedTurn {
    #[serde(default)]
    recovery: super::super::recovery::Recovery,
    author: String,
    model: String,
    prompt: String,
    layers: Vec<Reference>,
    reply: String,
    started_at: u64,
    reply_at: Option<u64>,
    follow_ups: Vec<(String, Vec<Reference>)>,
    ended: Option<Boundary>,
}

#[derive(Deserialize, Serialize)]
enum Boundary {
    Interrupted,
    Failed,
    Restored,
    Switched,
    AccessChanged,
}

impl Boundary {
    fn label(self) -> &'static str {
        match self {
            Self::Interrupted => "Reply interrupted",
            Self::Failed => "Reply failed",
            Self::Restored => "Restored chat",
            Self::Switched => "Model changed",
            Self::AccessChanged => "Canvas access changed",
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Reference {
    page: String,
    id: String,
    name: String,
    selected: bool,
}

impl From<&Layer> for Reference {
    fn from(layer: &Layer) -> Self {
        Self {
            page: layer.page.clone(),
            id: layer.id.clone(),
            name: layer.name.clone(),
            selected: layer.selected,
        }
    }
}

impl Reference {
    fn layer(self, doc: &Document, missing: &mut bool) -> Layer {
        *missing |= doc.page_of(&self.id) != Some(self.page.as_str());
        Layer {
            token: format!("layer/{}", next_id()),
            document: doc.id.clone(),
            page: self.page,
            id: self.id,
            name: self.name,
            glyph: &icons::LAYERS,
            image: None,
            variation: None,
            selected: self.selected,
        }
    }
}

impl Transcript {
    pub(super) fn capture(chat: &Chat, keep: impl Fn(&Thread) -> bool) -> Self {
        let chats = chat
            .threads
            .iter()
            .filter(|t| keep(t) && (!t.turns.is_empty() || !t.draft.text.is_empty()))
            .map(SavedChat::capture)
            .collect();
        Self { version: 1, chats }
    }

    pub(super) fn restore(self, chat: &mut Chat, doc: &Document) -> Result<()> {
        ensure!(
            self.version == 1,
            "This version of Ink can’t open the saved chats."
        );
        // A teammate's messages remain readable without recreating a runnable team.
        for saved in self.chats.into_iter().rev() {
            chat.insert_tab(saved.restore(doc));
        }
        Ok(())
    }
}

impl SavedChat {
    fn capture(t: &Thread) -> Self {
        let mentions = t
            .draft
            .pills()
            .filter_map(|(range, token)| {
                let layer = t
                    .mentions
                    .layers
                    .iter()
                    .find(|layer| layer.token == token)?;
                Some((range, Reference::from(layer)))
            })
            .collect();
        let turns = t
            .turns
            .iter()
            .map(|turn| SavedTurn {
                recovery: turn.recovery.clone(),
                author: turn.author.clone(),
                model: turn.model.clone(),
                prompt: turn.prompt.clone(),
                layers: turn.layers.iter().map(Reference::from).collect(),
                reply: if t.planning {
                    team::visible_reply(&turn.reply).to_owned()
                } else {
                    turn.reply.clone()
                },
                started_at: turn.started_at,
                reply_at: turn.reply_at,
                follow_ups: turn
                    .follow_ups
                    .iter()
                    .map(|m| {
                        (
                            m.prompt.clone(),
                            m.layers.iter().map(Reference::from).collect(),
                        )
                    })
                    .collect(),
                ended: turn.ended.as_deref().map(|message| match message {
                    "Stopped" | "Reply interrupted" => Boundary::Interrupted,
                    "Restored chat" => Boundary::Restored,
                    "Model changed" => Boundary::Switched,
                    "Canvas access changed" => Boundary::AccessChanged,
                    _ => Boundary::Failed,
                }),
            })
            .collect();
        Self {
            provider_id: t.provider.id.clone(),
            name: t.provider.name.clone(),
            model: t.provider.model.clone(),
            chat_only: t.access == Access::Off,
            draft: t.draft.text.clone(),
            mentions,
            turns,
            stopped: matches!(t.run, Run::Sending(_) | Run::Stopped | Run::Failed),
        }
    }

    fn restore(self, doc: &Document) -> Thread {
        // Resolve the executable and model from current settings when discovery completes.
        let mut thread = Thread::new(Provider {
            id: self.provider_id,
            name: self.name,
            model: self.model,
            driver: Driver::Acp,
            executable: String::new(),
            args: vec![],
            home: None,
            options: Default::default(),
        });
        thread.restored = true;
        thread.access = if self.chat_only {
            Access::Off
        } else {
            Access::Review
        };
        let mut missing = false;
        thread.draft = TextEdit::new(&self.draft);
        let mut end = 0;
        for (range, reference) in self.mentions {
            let Some(label) = self.draft.get(range.clone()) else {
                continue;
            };
            if range.start < end || label.is_empty() {
                continue;
            }
            end = range.end;
            let layer = reference.layer(doc, &mut missing);
            thread.draft.replace_with_pill(range, &layer.token, label);
            thread.mentions.layers.push(layer);
        }
        thread
            .draft
            .set_selection(self.draft.len(), self.draft.len());
        thread.turns = self
            .turns
            .into_iter()
            .map(|saved| {
                let mut layers = |refs: Vec<Reference>| {
                    refs.into_iter()
                        .map(|r| r.layer(doc, &mut missing))
                        .collect()
                };
                Turn {
                    id: next_id(),
                    session: None,
                    slot: None,
                    recovery: saved.recovery,
                    author: saved.author,
                    model: saved.model,
                    prompt: saved.prompt,
                    layers: layers(saved.layers),
                    images: vec![],
                    names: vec![],
                    reply: saved.reply,
                    started_at: saved.started_at,
                    reply_at: saved.reply_at,
                    live_edits: vec![],
                    activity: Default::default(),
                    follow_ups: saved
                        .follow_ups
                        .into_iter()
                        .map(|(prompt, refs)| Message {
                            prompt,
                            layers: layers(refs),
                        })
                        .collect(),
                    plan: None,
                    changes: vec![],
                    ended: saved.ended.map(|end| end.label().into()),
                }
            })
            .collect();
        if missing {
            thread.error = Some(
                "A layer in this chat moved or was removed. Check your draft before sending."
                    .into(),
            );
        }
        if self.stopped {
            thread.run = Run::Stopped;
        }
        thread
    }
}
