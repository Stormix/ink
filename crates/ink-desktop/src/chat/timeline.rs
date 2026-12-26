mod plan;
mod review;
mod trace;
mod usage;

use super::{Run, Thread, Turn, panel::attachment, team};
use crate::{
    icons,
    settings::t,
    state::Ink,
    theme::{ink, kit},
};
use rune::{El, ScrollSpec, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Markdown, MarkdownStyle, MissingImage, markdown::Rendered};
pub(super) use usage::usage;

pub(super) fn avatar(name: &str, index: usize) -> El {
    let colors = ink();
    let initial = name
        .trim_start_matches("Agent ")
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    row()
        .size(20., 20.)
        .shrink_by(0.)
        .radius(10.)
        .center()
        .fill(colors.presence[index % colors.presence.len()])
        .help(name)
        .child(
            text(initial)
                .font(kit().ty.small_medium)
                .color(colors.on_presence),
        )
}

fn agent_index(s: &Ink, thread: &Thread) -> usize {
    thread
        .parent
        .and_then(|id| s.chat.find(id))
        .and_then(|lead| {
            lead.turns
                .iter()
                .filter_map(|t| t.plan.as_ref())
                .find_map(|p| {
                    p.tasks
                        .iter()
                        .position(|task| task.child == Some(thread.id))
                })
        })
        .map_or(0, |i| i + 1)
}

pub(super) fn primary(label: &str) -> Button {
    let k = &*kit();
    let fill = k.c.bg_accent;
    let fg = rune_kit::legible_on_all(k.c.submit_fg, &[fill], 4.5);
    Button::new(label)
        .variant(ButtonVariant::Contrast)
        .skin_with(move |skin| skin.fill(fill).icon(fg).ink(fg).sheen(None).shadows(vec![]))
}

fn caption(value: impl Into<String>) -> El {
    let k = &*kit();
    text(value.into()).font(k.ty.small).color(k.c.text_muted)
}

fn note(value: impl Into<String>) -> El {
    caption(value).wrap_anywhere()
}

fn body(value: &str) -> El {
    text(value)
        .font(kit().ty.ui.lh(18.))
        .wrap_anywhere()
        .selectable(true)
}

fn assistant_reply(value: &str, key: String, streaming: bool, style: &MarkdownStyle) -> El {
    Markdown::new(value)
        .key(key)
        .streaming(streaming)
        .streaming_motion(false)
        .windowed(true)
        .selectable(true)
        .wrap_anywhere(true)
        .wrap_code(true)
        .html_as_text(true)
        .link_menu(false)
        .missing_image(MissingImage::AltText)
        .render(style)
}

fn heading(value: impl Into<String>) -> El {
    text(value.into()).font(kit().ty.ui_medium).wrap_anywhere()
}

fn prompt(turn: &Turn) -> El {
    let k = &*kit();
    row()
        .key(format!("prompt/{}", turn.id))
        .w_full()
        .pl(26.)
        .child(el().grow(1.))
        .child(
            col()
                .shrink()
                .min_w(0.)
                .px(13.)
                .py(10.)
                .gap(7.)
                .radius(13.)
                .fill(k.c.layer_02)
                .children(turn.attachment.as_ref().map(attachment))
                .child(body(&turn.prompt)),
        )
}

fn identity(thread: &Thread, index: usize) -> El {
    let k = &*kit();
    let role = if thread.parent.is_none() {
        t("Lead")
    } else {
        &thread.provider.name
    };
    row()
        .w_full()
        .items_center()
        .gap(7.)
        .child(avatar(&thread.name, index))
        .child(
            text(&thread.name)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(caption(role).min_w(0.).shrink().truncate())
}

fn empty(thread: &Thread) -> El {
    let (title, detail) = if thread.planning {
        (
            "Plan with a team",
            "The lead can only inspect a shared canvas. Review each agent’s access before starting.",
        )
    } else {
        match thread.access {
            team::Access::Off => (
                "Start a conversation",
                "The canvas is private. Choose Review only for feedback or Ask to edit to create a design.",
            ),
            team::Access::Review => (
                "Review the design",
                "This provider can inspect this tab. Attach a selected layer to focus the review.",
            ),
            team::Access::Propose => (
                "Design in this tab",
                "This agent can see the canvas. Drafts appear beside your work. You choose which changes to accept.",
            ),
        }
    };
    col()
        .w_full()
        .gap(6.)
        .pt(8.)
        .child(heading(t(title)))
        .child(note(t(detail)))
        .children(
            (thread.provider.driver == ink_provider::Driver::T3).then(|| {
                note(t(if thread.access == team::Access::Off {
                    "T3 Code saves this chat in Scratch."
                } else {
                    "T3 Code saves the chat, tab summary and tool results in Scratch."
                }))
            }),
        )
}

pub(super) fn messages(s: &Ink, thread: &Thread) -> El {
    let k = &*kit();
    let style = MarkdownStyle::from_kit(k)
        .body_font(k.ty.ui)
        .paragraph_margin(0., 8.)
        .heading_margin(1, 14., 6.)
        .heading_margin(2, 12., 6.)
        .heading_margin(3, 10., 4.)
        .code_block_font(k.ty.mono)
        .code_block_padding(8., 8.)
        .code_margin(8., 8.)
        .list(22., 4.);
    let thread_id = thread.id;
    let viewport = format!("chat/history/{thread_id}");
    let mut messages = col()
        .key(viewport.clone())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(18.)
        .py(17.)
        .gap(18.)
        .scroll(ScrollSpec::stick_bottom())
        .on_scroll_offset_state(move |s: &mut Ink, pos, tx| {
            if let Some(thread) = s.chat.threads.first_mut().filter(|t| t.id == thread_id) {
                thread.scroll_y = (pos.max[1] - pos.offset[1] > 1.).then_some(pos.offset[1]);
            }
            tx.live_only();
        });
    if let Some(y) = thread.scroll_y {
        messages = messages.on_mount_any(move |tx| tx.scroll_to_instant(viewport.clone(), 0., y));
    }
    if let Some(view) = review::active(s, thread) {
        return k.scroll_bar(
            col()
                .key("chat/review")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .px(18.)
                .py(14.)
                .scroll(ScrollSpec::default())
                .child(view),
        );
    }
    let index = agent_index(s, thread);
    if thread.turns.is_empty() {
        messages = messages.child(empty(thread));
    }
    for (number, turn) in thread.turns.iter().enumerate() {
        let id = turn.id;
        if number == 0
            && let Some(parent) = thread.parent
        {
            let name = s
                .chat
                .find(parent)
                .map_or(t("Lead"), |lead| lead.name.as_str());
            let task = turn
                .prompt
                .split_once("\n\nShared context: ")
                .map_or(turn.prompt.as_str(), |(task, _)| task);
            messages = messages.child(
                col()
                    .w_full()
                    .gap(8.)
                    .child(
                        row().child(
                            Button::new(format!("Back to {name}"))
                                .variant(ButtonVariant::GhostMuted)
                                .icon(&icons::PAGE_BACK)
                                .on_press(move |s: &mut Ink| s.chat.switch(parent))
                                .build(k)
                                .key("chat/back-to-lead"),
                        ),
                    )
                    .child(heading(task))
                    .child(trace::toggle(
                        thread,
                        format!("prompt/{id}"),
                        icon(&icons::INFO, 15.).color(k.c.icon_muted),
                        t("Shared context").into(),
                        el(),
                        false,
                        || trace::indent().child(body(&turn.prompt)),
                    )),
            );
        } else {
            messages = messages.child(prompt(turn));
        }
        let mut reply = col()
            .key(format!("reply/{id}"))
            .w_full()
            .gap(11.)
            .child(identity(thread, index).key("identity"));
        let activity = || trace::trace(s, thread, turn, index, &style);
        if turn.plan.is_none() {
            reply = reply.children(activity());
        }
        let value = if thread.planning {
            team::visible_reply(&turn.reply)
        } else {
            &turn.reply
        };
        if !value.is_empty() {
            let streaming = thread.sending() && thread.turns.last().is_some_and(|t| t.id == id);
            reply = reply.child(assistant_reply(
                value,
                format!("chat/reply/{id}"),
                streaming,
                &style,
            ));
        }
        if let Some(plan) = &turn.plan {
            reply = reply.children(activity());
            for task in &plan.tasks {
                if let Some(first) = task
                    .child
                    .and_then(|cid| s.chat.find(cid))
                    .and_then(|c| c.turns.first())
                {
                    if task.status == team::Status::Completed
                        && !first.reply.is_empty()
                        && first.changes.is_empty()
                    {
                        let summary = Rendered::new(&first.reply)
                            .texts()
                            .take(3)
                            .collect::<Vec<_>>()
                            .join("\n");
                        reply = reply.child(
                            row()
                                .key(format!("summary/{}", first.id))
                                .w_full()
                                .gap(7.)
                                .child(
                                    text(&task.name)
                                        .font(k.ty.small_medium)
                                        .min_w(48.)
                                        .max_w(84.)
                                        .shrink_by(0.)
                                        .help_when_truncated(&task.name)
                                        .truncate(),
                                )
                                .child(note(summary).w(0.).grow(1.).max_lines(3)),
                        );
                    }
                }
            }
        }
        if let Some(plan) = &turn.plan {
            for task in &plan.tasks {
                if let Some(first) = task
                    .child
                    .and_then(|id| s.chat.find(id))
                    .and_then(|c| c.turns.first())
                {
                    reply =
                        reply.children(first.changes.iter().map(|change| review::card(s, change)));
                }
            }
        }
        messages = messages.child(reply.children(turn.changes.iter().map(|c| review::card(s, c))));
    }
    if thread.sending() {
        let status = if thread.stopping() {
            "Stopping in T3 Code…"
        } else {
            thread.status.as_deref().unwrap_or("Replying…")
        };
        messages = messages.child(note(t(status)).key("replying"))
    } else if matches!(thread.run, Run::Stopped | Run::Failed) {
        messages = messages.child(note(t(if thread.parent.is_some() {
            "Return to the lead to retry this task."
        } else {
            "Your next message starts a new session."
        })))
    }
    if let Some(error) = &thread.error {
        messages = messages.child(body(error).key("error").color(k.c.danger.fg))
    }
    if thread.provider.driver == ink_provider::Driver::T3 && !ink_provider::t3::connected() {
        let state = &s.ext.settings.t3;
        messages = messages.child(
            col()
                .w_full()
                .gap(9.)
                .key("chat/t3-hint")
                .child(note(state.hint()).color(if state.error.is_some() {
                    k.c.danger.fg
                } else {
                    k.c.text_muted
                }))
                .child(row().child(super::t3::action(s, "chat/connect"))),
        );
    }
    k.scroll_bar(messages)
}
