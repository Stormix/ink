//! What the agent wants to do and may not until the user allows it.

use super::{Thread, caption, heading};
use crate::{
    settings::{t, tf},
    state::Ink,
    theme::kit,
    widgets::Button,
};
use ink_provider::{Answer, Ask, Kind};
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::ButtonVariant;

/// The question, and the button that answers it for the rest of the chat.
fn words(kind: &Kind) -> (String, String) {
    let (ask, always) = match kind {
        Kind::Command => ("Run this command?", "Always allow commands in this chat"),
        Kind::Files => (
            "Change this file?",
            "Always allow file changes in this chat",
        ),
        Kind::Page => ("Open this page?", "Always allow web pages in this chat"),
        Kind::Search => (
            "Search the web for this?",
            "Always allow web searches in this chat",
        ),
        Kind::Tool(name) => {
            return (
                tf("Use {0}?", &[name]),
                tf("Always allow {0} in this chat", &[name]),
            );
        }
    };
    (t(ask).into(), t(always).into())
}

fn answer(s: &mut Ink, thread: u64, ask: &str, answer: Answer) {
    if let Some(thread) = s.chat.threads.iter_mut().find(|t| t.id == thread) {
        thread.answer(ask, answer);
    }
}

pub(super) fn view(thread: &Thread) -> Option<El> {
    let k = &*kit();
    let Ask { id, kind, input } = thread.asks.first()?;
    let (title, always) = words(kind);
    let button = |label: &str, variant, key: &str, choice| {
        let (thread, id) = (thread.id, id.clone());
        Button::new(label)
            .variant(variant)
            .on_press(move |s: &mut Ink| answer(s, thread, &id, choice))
            .build(k)
            .key(format!("chat/ask/{key}"))
    };
    let waiting = thread.asks.len();
    let detail = col()
        .key("chat/ask/input")
        .w_full()
        .max_h(160.)
        .px(8.)
        .py(6.)
        .fill(k.c.layer_02)
        .scroll(ScrollSpec::default())
        .child(text(input).font(k.ty.mono).wrap_anywhere().selectable(true));
    Some(
        col()
            .key("chat/ask")
            .w_full()
            .gap(8.)
            .px(10.)
            .py(10.)
            .fill(k.c.layer_01)
            .role("group")
            .label(&title)
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .child(heading(title).grow(1.).min_w(0.))
                    .children(
                        (waiting > 1).then(|| caption(tf("1 of {0}", &[&waiting.to_string()]))),
                    ),
            )
            .child(k.scroll_bar(detail))
            .child(
                row()
                    .w_full()
                    .gap(6.)
                    .child(
                        button(
                            t("Allow once"),
                            ButtonVariant::Contrast,
                            "once",
                            Answer::Once,
                        )
                        .grow(1.),
                    )
                    .child(
                        button(t("Don’t allow"), ButtonVariant::Neutral, "no", Answer::No).grow(1.),
                    ),
            )
            .child(
                button(&always, ButtonVariant::Ghost, "always", Answer::Always)
                    .w_full()
                    .help_when_truncated(always),
            ),
    )
}
