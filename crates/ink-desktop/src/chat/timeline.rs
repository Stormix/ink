mod plan;
mod review;
mod shader_frames;
mod trace;
pub(super) mod usage;

use super::{Run, Thread, Turn, images, selection, team};
use crate::widgets::Button;
use crate::{
    icons,
    icons::icon,
    settings::{t, tf},
    state::Ink,
    theme::{self, ink, kit},
};
use rune::{Color, El, ScrollSpec, col, el, row, text};
use rune_kit::{ButtonVariant, Markdown, MarkdownStyle, MissingImage, markdown::Rendered};
pub(super) use usage::{context as usage_percent, usage_details};

#[derive(Clone, Copy)]
pub(super) struct Actor<'a> {
    pub(super) name: &'a str,
    pub(super) pair: Option<[Color; 2]>,
}

impl<'a> Actor<'a> {
    fn new(s: &'a Ink, session: Option<&str>, fallback: &'a str, slot: Option<usize>) -> Self {
        Self {
            name: session
                .and_then(|id| s.names.get(id))
                .map_or(fallback, String::as_str),
            pair: slot
                .map(|index| ink().participant(fallback, index))
                .or_else(|| session.and_then(|id| s.colors.assigned(id))),
        }
    }

    fn unassigned(name: &'a str) -> Self {
        Self { name, pair: None }
    }

    pub(super) fn mark(self) -> El {
        if let Some(wet) = ink().wet {
            return super::agent_drop(self.pair.unwrap_or_else(|| wet.agent(self.name)), 20.)
                .help(self.name);
        }
        self.pair
            .map_or_else(theme::unassigned, |pair| theme::stripe(pair).size(20., 8.))
            .shrink_by(0.)
            .help(self.name)
    }

    pub(super) fn working(self) -> El {
        if ink().wet.is_some() {
            return self.mark();
        }
        let Some(pair) = self.pair else {
            return self.mark();
        };
        row().gap(2.).help(self.name).children((0..3).map(|_| {
            el().size(5., 9.)
                .linear_gradient(std::f32::consts::FRAC_PI_2, [(0., pair[0]), (1., pair[1])])
        }))
    }
}

impl Thread {
    pub(super) fn actor<'a>(&'a self, s: &'a Ink) -> Actor<'a> {
        let session = self.grant.as_ref().map(|g| g.session());
        let mut actor = Actor::new(s, session, &self.name, None);
        if !session.is_some_and(|id| crate::canvas::others(s).any(|p| p.session == id)) {
            actor.pair = None;
        }
        actor
    }
}

impl Turn {
    pub(super) fn actor<'a>(&'a self, s: &'a Ink) -> Actor<'a> {
        Actor::new(s, self.session.as_deref(), &self.author, self.slot)
    }
}

pub(super) fn primary(label: &str) -> Button {
    if ink().wet.is_some() {
        return Button::new(label).variant(ButtonVariant::Contrast);
    }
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
    selectable(text(value))
}

fn selectable(text: El) -> El {
    text.font(ink().reading).wrap_anywhere().selectable(true)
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
        .on_link_tx(|s: &mut Ink, url, tx| crate::browser::panel::follow(s, url, tx))
        .missing_image(MissingImage::AltText)
        .render(style)
}

fn heading(value: impl Into<String>) -> El {
    text(value.into()).font(kit().ty.ui_medium).wrap_anywhere()
}

fn prompt(key: String, layers: &[super::Layer], images: Option<El>, message: Option<El>) -> El {
    let k = &*kit();
    col()
        .key(key)
        .w_full()
        .px(12.)
        .pt(9.)
        .pb(10.)
        .gap(8.)
        .fill(k.c.layer_02)
        .children(selection::sent(layers))
        .children(images)
        .children(message)
}

fn reply_text<'a>(thread: &Thread, turn: &'a Turn) -> &'a str {
    if thread.planning {
        team::visible_reply(&turn.reply)
    } else {
        &turn.reply
    }
}

fn identity(s: &Ink, thread: &Thread, actor: Actor<'_>, turn: &Turn) -> El {
    let k = &*kit();
    let latest = thread.turns.last().is_some_and(|last| last.id == turn.id);
    let show_model = thread.restored || turn.ended.is_some() || turn.model != thread.provider.model;
    let model = if turn.model.is_empty() {
        t("Default")
    } else {
        &turn.model
    };
    let id = turn.id;
    row()
        .w_full()
        .h(28.)
        .items_center()
        .gap(8.)
        .child(if let Some(wet) = ink().wet {
            let pair = actor.pair.unwrap_or_else(|| wet.agent(&turn.author));
            super::signal::turn_drop(thread, turn, pair)
        } else {
            actor.mark()
        })
        .child(
            text(actor.name)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(actor.name),
        )
        .children(show_model.then(|| {
            let info = turn.reply_at.map_or_else(
                || model.to_owned(),
                |time| format!("{model} · {}", super::previews::clock(time)),
            );
            caption(model).min_w(0.).shrink().truncate().help(info)
        }))
        .children(
            turn.reply_at
                .filter(|_| !show_model)
                .map(|time| caption(super::previews::clock(time)).font(k.ty.mono)),
        )
        .child(el().grow(1.))
        .children((!reply_text(thread, turn).trim().is_empty()).then(|| {
            crate::widgets::mini(
                format!("chat/copy/{id}"),
                k.glyph.copy,
                "Copy reply",
                move |s, tx| {
                    let thread = s.chat.active();
                    if let Some(turn) = thread.turns.iter().find(|t| t.id == id) {
                        tx.copy(reply_text(thread, turn).to_owned());
                        s.say(t("Reply copied"), "");
                    }
                },
            )
            .size(24., 24.)
            .group_opacity(0., 1.)
        }))
        .children(if !latest {
            None
        } else if thread.parent.is_some() {
            Some(
                text(super::panel::agent_status(thread))
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            )
        } else {
            super::panel::follow_button(s, thread)
                .map(|button| button.h(28.).preserve_focus_on_press(true))
        })
}

fn empty(s: &Ink, thread: &Thread, compact: bool) -> El {
    let access = thread.scope(&s.access);
    let target = thread.variation_target();
    let (title, detail) = if thread.planning {
        (
            "Plan with a team",
            "The lead can only inspect a shared canvas. Review each agent’s access before starting.",
        )
    } else {
        match access {
            team::Access::Off => (
                "Start a conversation",
                "The canvas is private. Choose Review only to share this tab for feedback.",
            ),
            team::Access::Review if target.is_some() => {
                ("Review {0}", "Get written feedback on each direction.")
            }
            team::Access::Propose if target.is_some() => (
                "Explore {0}",
                "Review a separate preview for each direction before accepting changes.",
            ),
            team::Access::Edit if target.is_some() => (
                "Explore {0}",
                "Each direction appears on the canvas as a separate frame.",
            ),
            team::Access::Edit => (
                "Design in this tab",
                "This agent edits the canvas directly. Undo any of its edits in History.",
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
    let title = match target {
        Some(layer) => tf(title, &[&layer.name]),
        None => t(title).to_owned(),
    };
    let heading = text(&title)
        .font(kit().ty.ui_medium)
        .truncate()
        .help_when_truncated(title);
    if compact {
        return heading.help(t(detail));
    }
    col()
        .w_full()
        .gap(6.)
        .pt(8.)
        .child(heading)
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

fn viewport(thread: &Thread) -> String {
    let latest = thread.turns.last().map_or(0, |turn| turn.id);
    format!("chat/history/{}/{latest}", thread.id)
}

fn latest(thread: &Thread, width: f32, height: f32) -> Option<El> {
    thread.scroll_y?;
    let target = viewport(thread);
    let go = move |s: &mut Ink, tx: &mut rune::Tx| {
        tx.scroll_to_bottom(target.clone());
        super::conversations::focus_active(s, tx);
    };
    let label = "Scroll to latest message";
    Some(
        crate::widgets::soft_button(t("Latest"))
            .variant(ButtonVariant::Neutral)
            .control_size(rune_kit::ControlSize::Small)
            .on_press(go)
            .build(&kit())
            .key("chat/latest")
            .size(64., 28.)
            .pin(
                Some((width - 64.) / 2.),
                None,
                None,
                Some(if height < 180. { 6. } else { 26. }),
            )
            .label(t(label)),
    )
}

/// `width` and `height` are what the conversation gets.
pub(super) fn messages(s: &Ink, thread: &Thread, width: f32, height: f32) -> El {
    let k = &*kit();
    let style = MarkdownStyle::from_kit(k)
        .body_font(ink().reading)
        .paragraph_margin(0., 8.)
        .heading_margin(1, 14., 6.)
        .heading_margin(2, 12., 6.)
        .heading_margin(3, 10., 4.)
        .code_block_font(k.ty.mono)
        .code_block_padding(8., 8.)
        .code_margin(8., 8.)
        .list(22., 4.);
    let thread_id = thread.id;
    let viewport = viewport(thread);
    let mut messages = col()
        .key(viewport.clone())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(if width < 300. { 12. } else { 16. })
        .pt(10.)
        .pb(if thread.planning { 4. } else { 16. })
        .gap(16.)
        .scroll(if thread.turns.is_empty() {
            ScrollSpec::default()
        } else {
            ScrollSpec::stick_bottom()
        })
        .on_scroll_offset_state(move |s: &mut Ink, pos, tx| {
            if let Some(thread) = s.chat.threads.first_mut().filter(|t| t.id == thread_id)
                && !thread.turns.is_empty()
            {
                let before = thread.scroll_y.is_some();
                thread.scroll_y = (pos.max[1] - pos.offset[1] > 1.).then_some(pos.offset[1]);
                if before != thread.scroll_y.is_some() {
                    return;
                }
            }
            tx.live_only();
        });
    if !thread.turns.is_empty() {
        let target = viewport;
        let saved = thread.scroll_y;
        messages = messages.on_mount_any(move |tx| match saved {
            Some(y) => tx.scroll_to_instant(target.clone(), 0., y),
            None => tx.scroll_to_bottom_instant(target.clone()),
        });
    }
    if thread.turns.is_empty() {
        messages = messages.child(empty(s, thread, height < 150.));
    }
    let mut evidence = None;
    for (number, turn) in thread.turns.iter().enumerate() {
        let id = turn.id;
        let assignment = number == 0 && thread.parent.is_some();
        if !assignment {
            messages = messages.child(prompt(
                format!("prompt/{id}"),
                &turn.layers,
                images::sent(&turn.images, width - 84.),
                (!turn.prompt.is_empty())
                    .then(|| selectable(images::words(&turn.prompt, &turn.names))),
            ));
        }
        let actor = turn.actor(s);
        let mut reply = col()
            .key(format!("reply/{id}"))
            .w_full()
            .hover_group()
            .px(4.)
            .gap(10.)
            .child(identity(s, thread, actor, turn).key("identity"));
        if assignment {
            let (task, context) = turn
                .prompt
                .split_once("\n\nShared context: ")
                .unwrap_or((&turn.prompt, ""));
            reply = reply.child(col().w_full().gap(8.).child(body(task)).children(
                (!context.is_empty()).then(|| {
                    trace::toggle(
                        thread,
                        format!("prompt/{id}"),
                        icon(&icons::INFO, 16.).color(k.c.icon_muted),
                        t("Shared context").into(),
                        el(),
                        false,
                        || trace::indent().child(body(context)),
                    )
                }),
            ));
        }
        let value = reply_text(thread, turn);
        reply = reply.children(trace::reply(thread, turn, actor, value, &style));
        if turn.recovery.needs_review()
            && !(number + 1 == thread.turns.len() && thread.sending())
            && thread.scope(&s.access) != team::Access::Off
        {
            let snapshot = evidence.get_or_insert_with(|| s.owner.snapshot());
            reply = reply.child(note(turn.recovery.describe(Some(snapshot), false)));
        }
        if let Some(plan) = &turn.plan {
            if !plan.approved() {
                reply = reply.child(plan::proposal(thread, plan, &turn.layers));
            }
            let mut reports = Vec::new();
            for task in &plan.tasks {
                if let Some(problem) = task.problem {
                    reply = reply.child(note(format!("{} · {problem}", task.name)));
                }
                for cid in task.reports() {
                    if let Some(first) = s.chat.find(cid).and_then(|c| c.turns.first()) {
                        if (task.status == team::Status::Completed
                            || task.reviewed.iter().any(|(_, id)| *id == cid))
                            && !first.reply.is_empty()
                            && first.changes.is_empty()
                        {
                            let summary = Rendered::new(&first.reply)
                                .texts()
                                .take(3)
                                .collect::<Vec<_>>()
                                .join("\n");
                            reports.push(
                                k.interactive(
                                    row()
                                        .radius(k.radius.sm)
                                        .py(4.)
                                        .px(4.)
                                        .items_center()
                                        .key(format!("summary/{}", first.id))
                                        .w_full()
                                        .gap(8.),
                                )
                                .role("button")
                                .keyboard_focus_only()
                                .label(format!("Open chat with {}", task.name))
                                .on_press(move |s: &mut Ink| s.chat.switch(cid))
                                .child(first.actor(s).mark())
                                .child(
                                    text(&task.name)
                                        .font(k.ty.small_medium)
                                        .min_w(48.)
                                        .max_w(84.)
                                        .shrink_by(0.)
                                        .help_when_truncated(&task.name)
                                        .truncate(),
                                )
                                .child(note(summary).w(0.).grow(1.).max_lines(3))
                                .child(icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.icon_muted)),
                            );
                        }
                    }
                }
            }
            if plan.tasks.len() > 2 && !reports.is_empty() {
                reply = reply.child(trace::toggle(
                    thread,
                    format!("reports/{id}"),
                    icon(&icons::MESSAGE, 16.).color(k.c.icon_muted),
                    t("Agent replies").into(),
                    caption(reports.len().to_string()),
                    false,
                    || col().w_full().children(reports),
                ));
            } else {
                reply = reply.children(reports);
            }
            for task in &plan.tasks {
                if let Some(first) = task
                    .child
                    .and_then(|id| s.chat.find(id))
                    .and_then(|c| c.turns.first())
                {
                    reply = reply.children(
                        first
                            .changes
                            .iter()
                            .map(|change| review::card(s, first.actor(s), change)),
                    );
                }
            }
            if plan.approved() {
                reply = reply.child(plan::team_rows(s, thread, plan));
            }
        }
        messages = messages.child(
            reply
                .children(turn.changes.iter().map(|c| review::card(s, actor, c)))
                .children(review::live(s, turn)),
        );
        if let Some(reason) = &turn.ended {
            messages = messages.child(
                col().w_full().gap(6.).child(note(t(reason))).child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.)
                        .child(el().grow(1.).h(1.).fill(k.c.border_base))
                        .child(caption(t("New session")))
                        .child(el().grow(1.).h(1.).fill(k.c.border_base)),
                ),
            );
        }
    }
    if thread.restored {
        let detail = if matches!(thread.run, Run::Stopped) {
            "The last reply was interrupted and may be incomplete. Before you send again, Ink will ask what to share from this chat."
        } else {
            "Before you send again, Ink will ask what to share from this chat."
        };
        messages = messages.child(note(t(detail)).key("chat/restored"));
    }
    if thread.sending() && (thread.parent.is_none() || thread.status.is_some()) {
        let status = if thread.stopping() {
            "Stopping in T3 Code…"
        } else {
            thread.status.as_deref().unwrap_or("Replying…")
        };
        messages = messages.child(note(t(status)).key("replying"))
    }
    if let Some(error) = &thread.error {
        messages = messages.child(
            row()
                .w_full()
                .gap(6.)
                .child(icon(k.glyph.circle_x, 16.).color(k.c.icon_base))
                .child(
                    body(error)
                        .key("error")
                        .shrink()
                        .min_w(0.)
                        .color(k.c.text_base),
                ),
        )
    }
    if !thread.restored && matches!(thread.run, Run::Stopped | Run::Failed) {
        let label = if matches!(thread.run, Run::Stopped) {
            "Stopped"
        } else {
            "Failed"
        };
        let mut state = col().w_full().gap(4.).key("chat/outcome").children(
            (thread.parent.is_none() || thread.turns.is_empty()).then(|| heading(t(label))),
        );
        if let Some(parent) = thread.parent {
            if let Some((id, index)) = s.chat.find(parent).and_then(|lead| {
                lead.turns
                    .iter()
                    .filter_map(|turn| turn.plan.as_ref())
                    .filter(|plan| plan.approved())
                    .find_map(|plan| {
                        plan.tasks
                            .iter()
                            .position(|task| {
                                task.child == Some(thread.id)
                                    && matches!(
                                        task.status,
                                        team::Status::Failed | team::Status::Stopped
                                    )
                            })
                            .map(|i| (plan.id, i))
                    })
            }) {
                state = state.child(row().child(plan::retry(id, index, &thread.name, parent)));
            }
        } else {
            state = state.child(note(t(if thread.context.is_some() {
                "Ink will share this summary with your next message."
            } else {
                "The next message starts a new session without earlier messages."
            })));
            if thread.sent.is_some() && thread.dictation.is_none() {
                state = state.child(
                    row().child(
                        Button::new(t("Retry"))
                            .variant(ButtonVariant::Neutral)
                            .on_press(super::retry)
                            .build(k)
                            .key("chat/retry-last"),
                    ),
                );
            }
        }
        messages = messages.child(state);
    }
    if thread.provider.driver == ink_provider::Driver::T3 && !ink_provider::t3::connected() {
        let state = &s.ext.settings.t3;
        messages = messages.child(
            col()
                .w_full()
                .gap(8.)
                .key("chat/t3-hint")
                .child(note(state.hint()).color(if state.error.is_some() {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }))
                .child(row().child(super::t3::action(s, "chat/connect"))),
        );
    }
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(k.scroll_bar(messages))
        .children(latest(thread, width, height))
}
