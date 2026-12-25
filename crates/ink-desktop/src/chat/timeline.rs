use super::{
    Run, Thread,
    activity::{Change, Decision},
    panel::attachment,
    team,
};
use crate::{icons, settings::t, state::Ink, theme::kit, widgets::avatar};
use ink_provider::{Status, Usage};
use rune::{El, ScrollSpec, SurfaceFit, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Markdown, MarkdownStyle, MissingImage, markdown::Rendered};

fn note(value: impl Into<String>) -> El {
    let k = &*kit();
    text(value.into())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap_anywhere()
}
fn body(value: &str) -> El {
    text(value)
        .font(kit().ty.ui)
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
fn toggle(thread: &Thread, key: String, label: String, detail: El) -> El {
    let k = &*kit();
    let open = thread.expanded.contains(&key);
    let id = thread.id;
    let button = k
        .interactive(
            row()
                .w_full()
                .h(26.)
                .items_center()
                .gap(6.)
                .radius(k.radius.sm),
        )
        .key(format!("chat/{key}"))
        .role("button")
        .label(&label)
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| {
            let thread = s.chat.active();
            if thread.id == id && !thread.expanded.remove(&key) {
                thread.expanded.insert(key.clone());
            }
        })
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                14.,
            )
            .color(k.c.icon_muted),
        )
        .child(
            text(label)
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .shrink()
                .truncate(),
        );
    col()
        .w_full()
        .child(button)
        .children(open.then_some(detail))
}
fn measured(thread: &Thread) -> Usage {
    thread
        .turns
        .iter()
        .rev()
        .find_map(|turn| turn.activity.usage)
        .unwrap_or_default()
}
fn context(u: Usage) -> Option<u64> {
    Some(
        u.context_used?
            .saturating_mul(100)
            .checked_div(u.context_size?)?
            .min(100),
    )
}
pub(super) fn usage(thread: &Thread) -> El {
    let k = &*kit();
    let percent = context(measured(thread));
    let label = percent.map_or_else(
        || t("Context —").to_owned(),
        |p| format!("{} {p}%", t("Context")),
    );
    let id = thread.id;
    k.interactive(
        row()
            .gap(7.)
            .h(24.)
            .px(4.)
            .radius(k.radius.sm)
            .items_center(),
    )
    .key("chat/usage")
    .role("button")
    .label(t("Context and usage"))
    .keyboard_focus_only()
    .help(t("Context window and provider usage"))
    .on_press(move |s: &mut Ink| {
        let thread = s.chat.active();
        if thread.id == id && !thread.expanded.remove("usage") {
            thread.expanded.insert("usage".into());
        }
    })
    .children(percent.map(|p| {
        row().w(42.).h(4.).radius(2.).fill(k.c.border_base).child(
            el().w(0.42 * p as f32).h(4.).radius(2.).fill(if p >= 90 {
                k.c.danger.fg
            } else {
                k.c.bg_accent
            }),
        )
    }))
    .child(text(label).font(k.ty.small_medium).color(k.c.text_muted))
}
pub(super) fn usage_details(thread: &Thread) -> Option<El> {
    if !thread.expanded.contains("usage") {
        return None;
    }
    let u = measured(thread);
    let mut parts = vec![match (u.context_used, u.context_size) {
        (Some(n), Some(max)) => format!("{n} / {max} context tokens"),
        (Some(n), _) => format!("{n} context tokens"),
        _ => t("Context use has not been reported.").to_owned(),
    }];
    if let Some(n) = u.input {
        parts.push(format!("{n} input"))
    }
    if let Some(n) = u.output {
        parts.push(format!("{n} output"))
    }
    if let Some(n) = u.compacted_from {
        parts.push(format!("Compacted from {n} tokens"))
    }
    if let Some(n) = u.quota_used_percent {
        parts.push(format!("{}% quota remaining", 100u8.saturating_sub(n)))
    }
    if let Some(epoch) = u.quota_reset_at {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        parts.push(format!(
            "Quota resets in {} min",
            epoch.saturating_sub(now).div_ceil(60)
        ))
    }
    Some(note(parts.join(" · ")))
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
        .px(16.)
        .py(10.)
        .gap(14.)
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
    if thread.turns.is_empty() {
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
                    "Ask for a new frame or a change to existing layers. Review the preview before applying it.",
                ),
            }
        };
        messages = messages.child(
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
                ),
        );
    }
    for turn in &thread.turns {
        let id = turn.id;
        messages = messages.child(
            row()
                .key(format!("prompt/{id}"))
                .w_full()
                .pl(28.)
                .child(el().grow(1.))
                .child(
                    col()
                        .shrink()
                        .min_w(0.)
                        .px(12.)
                        .py(9.)
                        .gap(6.)
                        .radius(k.radius.lg)
                        .fill(k.c.layer_02)
                        .children(turn.attachment.as_ref().map(attachment))
                        .child(body(&turn.prompt)),
                ),
        );
        let session = thread
            .grant
            .as_ref()
            .map_or(thread.name.as_str(), |g| g.session());
        let mut reply = col().key(format!("reply/{id}")).w_full().gap(5.).child(
            row()
                .w_full()
                .items_center()
                .gap(7.)
                .child(avatar(s, session, &thread.name))
                .child(
                    text(&thread.name)
                        .font(k.ty.small_medium)
                        .shrink()
                        .truncate(),
                ),
        );
        let activity = &turn.activity;
        if !activity.steps.is_empty() && turn.plan.is_none() {
            let done = activity
                .steps
                .iter()
                .filter(|step| step.status == Status::Completed)
                .count();
            let steps = col().w_full().pl(18.).gap(4.).children(
                activity
                    .steps
                    .iter()
                    .map(|step| note(format!("{}  ·  {}", status(step.status), step.text))),
            );
            reply = reply.child(toggle(
                thread,
                format!("steps/{id}"),
                format!("Plan  {done}/{}", activity.steps.len()),
                steps,
            ))
        }
        let calls = activity.calls();
        if !calls.is_empty() {
            let mut list = col().w_full().pl(12.);
            let mut label = if calls.len() == 1 {
                t("1 tool call").to_owned()
            } else {
                format!("{} tool calls", calls.len())
            };
            if calls.iter().any(|c| c.status == Status::Failed) {
                label.push_str(t(" · Failed"))
            } else if let Some(c) = calls.iter().find(|c| c.status == Status::Running) {
                label.push_str(&format!(" · {}", c.name))
            }
            let group = format!("tools/{id}");
            if thread.expanded.contains(&group) {
                for (i, c) in calls.iter().enumerate() {
                    let actor = c
                        .parent
                        .as_ref()
                        .and_then(|id| activity.agents.iter().find(|a| &a.id == id))
                        .map_or(&thread.name, |a| &a.name);
                    let mut detail = col().w_full().pl(18.).gap(5.).child(note(actor));
                    for (title, value) in [("Input", &c.input), ("Result", &c.output)] {
                        if !value.is_empty() {
                            let output = col()
                                .w_full()
                                .max_h(128.)
                                .key(format!("chat/detail/{id}/{i}/{title}"))
                                .scroll(ScrollSpec::default())
                                .child(body(value));
                            detail = detail.child(note(t(title))).child(k.scroll_bar(output))
                        }
                    }
                    let duration = c
                        .duration_ms
                        .map_or(String::new(), |n| format!(" · {n} ms"));
                    list = list.child(toggle(
                        thread,
                        format!("tool/{id}/{i}"),
                        format!("{} · {}{duration}", c.name, status(c.status)),
                        detail,
                    ))
                }
            }
            reply = reply.child(toggle(thread, group, label, list))
        }
        for (i, agent) in activity.agents.iter().enumerate() {
            let key = format!("agent/{id}/{i}");
            let mut detail = col().w_full().pl(18.).gap(4.).child(note(&agent.task));
            if thread.expanded.contains(&key) && !agent.output.is_empty() {
                detail = detail.child(assistant_reply(
                    &agent.output,
                    format!("chat/reply/{key}"),
                    agent.status == Status::Running,
                    &style,
                ));
            }
            reply = reply.child(toggle(
                thread,
                key,
                format!("{} · {}", agent.name, status(agent.status)),
                detail,
            ))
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
            ))
        }
        if let Some(plan) = &turn.plan {
            reply = reply.child(team_plan(s, thread, plan, turn.attachment.as_ref()))
        }
        messages = messages.child(reply.children(turn.changes.iter().map(|c| comparison(s, c))));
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
        messages = messages.child(note(state.hint()).key("chat/t3-hint").color(
            if state.error.is_some() {
                k.c.danger.fg
            } else {
                k.c.text_muted
            },
        ));
    }
    k.scroll_bar(messages)
}
fn status(status: Status) -> &'static str {
    t(match status {
        Status::Completed => "Done",
        Status::Running => "Running",
        Status::Failed => "Failed",
        Status::Stopped => "Stopped",
        Status::Pending => "Pending",
    })
}

fn team_plan(s: &Ink, thread: &Thread, plan: &team::Plan, layer: Option<&super::Layer>) -> El {
    use team::Status::*;
    let k = &*kit();
    let id = plan.id;
    let done = plan
        .tasks
        .iter()
        .filter(|task| task.status == Completed)
        .count();
    let mut list = col().w_full().gap(8.).pt(6.).child(note(&plan.context));
    if let Some(layer) = layer
        && plan
            .tasks
            .iter()
            .any(|task| task.access != team::Access::Off)
    {
        list = list.child(note(format!(
            "Canvas agents also receive the layer reference for {}.",
            layer.name
        )));
    }
    if let Some(notice) = &plan.notice {
        list = list.child(note(notice).color(k.c.danger.fg))
    }
    let mut active = false;
    for (index, task) in plan.tasks.iter().enumerate() {
        let state = match task.status {
            Completed => "Done",
            Queued => "Queued",
            Running => "Running",
            Failed => "Failed",
            Stopped => "Stopped",
            Blocked => "Waiting",
        };
        active |= matches!(task.status, Running | Queued | Blocked);
        let child = task.child.and_then(|id| s.chat.find(id));
        let provider = &task.provider;
        let mut title = row().w_full().items_center().gap(6.);
        if let Some(child) = child {
            let cid = child.id;
            let name = &task.name;
            let meter = context(measured(child)).map_or(String::new(), |p| format!(" · {p}%"));
            title = title.child(
                k.interactive(
                    row()
                        .grow(1.)
                        .min_w(0.)
                        .h(26.)
                        .gap(5.)
                        .items_center()
                        .radius(k.radius.sm),
                )
                .key(format!("chat/child/{cid}"))
                .role("button")
                .label(name)
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink| s.chat.switch(cid))
                .child(avatar(
                    s,
                    child.grant.as_ref().map_or(&child.name, |g| g.session()),
                    name,
                ))
                .child(
                    text(format!("{name}{meter}"))
                        .font(k.ty.ui_medium)
                        .truncate()
                        .shrink(),
                )
                .child(icon(&icons::CHEVRON_RIGHT, 14.).color(k.c.icon_muted)),
            );
            if task.status == Running {
                title = title.child(
                    Button::new(t("Stop"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(move |s: &mut Ink| s.chat.stop_child(cid))
                        .build(k)
                        .key(format!("chat/stop/{cid}")),
                )
            }
        } else {
            title = title
                .child(avatar(s, &task.name, &task.name))
                .child(heading(&task.name).grow(1.).min_w(0.))
        }
        let color = match task.status {
            Running => k.c.text_accent,
            Failed => k.c.danger.fg,
            _ => k.c.text_muted,
        };
        title = title.child(note(t(state)).color(color));
        if matches!(task.status, Stopped | Failed) && plan.approved() {
            title = title.child(
                Button::new(t("Retry"))
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |s: &mut Ink| {
                        if let Some(plan) = s.chat.plan_mut(id) {
                            plan.retry(index);
                        }
                    })
                    .build(k)
                    .key(format!("chat/retry/{id}/{index}")),
            )
        }
        let mut detail = vec![
            provider.name.as_str(),
            if provider.model.is_empty() {
                t("Default model")
            } else {
                &provider.model
            },
            t(task.access.label()),
        ]
        .join(" · ");
        if provider.driver == ink_provider::Driver::T3 {
            detail.push_str(t(" · T3 Code · Supervised"));
        }
        if !task.after.is_empty() {
            let names = task
                .after
                .iter()
                .map(|&i| plan.tasks[i].name.as_str())
                .collect::<Vec<_>>();
            detail.push_str(&format!(" · After {}", names.join(", ")))
        }
        let mut item = col()
            .key(format!("task/{id}/{index}"))
            .w_full()
            .pt(6.)
            .gap(3.)
            .border_sides([1., 0., 0., 0.], k.c.border_base)
            .child(title)
            .child(note(detail))
            .child(body(&task.prompt));
        if let Some(child) = child {
            if let Some(error) = &child.error {
                item = item.child(note(error).color(k.c.danger.fg))
            }
            if let Some(result) = child.turns.first() {
                if task.status == Completed && !result.reply.is_empty() {
                    let summary = Rendered::new(&result.reply)
                        .texts()
                        .take(3)
                        .collect::<Vec<_>>()
                        .join("\n");
                    item = item.child(note(summary).max_lines(3))
                }
                item = item.children(result.changes.iter().map(|change| comparison(s, change)));
            }
        }
        list = list.child(item)
    }
    if !plan.approved() {
        list = list
            .child(note(t(
                "Each provider gets the shared context and may use credits.",
            )))
            .child(
                Button::new(t("Start plan"))
                    .variant(ButtonVariant::Contrast)
                    .disabled(
                        !plan.can_approve()
                            || (thread.provider.driver == ink_provider::Driver::T3
                                && !ink_provider::t3::connected()),
                    )
                    .on_press(move |s: &mut Ink| {
                        if let Some(plan) = s.chat.plan_mut(id) {
                            plan.approve(id);
                        }
                    })
                    .build(k)
                    .key(format!("chat/start/{id}")),
            )
    } else if active {
        list = list.child(
            Button::new(t("Stop plan"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink| s.chat.stop_plan(id))
                .build(k)
                .key(format!("chat/stop-plan/{id}")),
        )
    }
    let label = format!("Team plan  {done}/{}", plan.tasks.len());
    let key = format!("plan/{id}");
    let folded = thread.expanded.contains(&key);
    let summary = k
        .interactive(
            row()
                .w_full()
                .h(28.)
                .gap(6.)
                .items_center()
                .radius(k.radius.sm),
        )
        .role("button")
        .label(&label)
        .key(format!("chat/{key}"))
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| {
            let set = &mut s.chat.active().expanded;
            if !set.remove(&key) {
                set.insert(key.clone());
            }
        })
        .child(
            icon(
                if folded {
                    &icons::CHEVRON_RIGHT
                } else {
                    &icons::CHEVRON_DOWN
                },
                14.,
            )
            .color(k.c.icon_muted),
        )
        .child(heading(label));
    col()
        .w_full()
        .child(summary)
        .children((!folded).then_some(list))
}

fn comparison(s: &Ink, change: &Change) -> El {
    let k = &*kit();
    let proposal = &change.proposal;
    let mut block = col()
        .key(format!("proposal/{}", proposal.id))
        .w_full()
        .gap(6.)
        .pt(8.)
        .child(heading(&proposal.label))
        .child(note(format!(
            "{} · {}",
            proposal.author,
            proposal.names.join(", ")
        )));
    let mut pair = row().w_full().gap(8.);
    for (title, image) in [
        ("Original", &change.original),
        ("Proposed", &change.proposed),
    ] {
        pair = pair.child(
            col().w(0.).grow(1.).gap(4.).child(note(t(title))).child(
                el().w_full()
                    .h(164.)
                    .radius(k.radius.md)
                    .fill(k.c.layer_02)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit)
                    .role("img")
                    .label(t(title)),
            ),
        )
    }
    block = block.child(pair);
    let mut actions = row().items_center().gap(6.).w_full();
    match &change.decision {
        Decision::Pending if proposal.valid() => {
            actions = actions.child(note(t("Review edit"))).child(el().grow(1.));
            for apply in [false, true] {
                let id = proposal.id.clone();
                let (title, action, style) = if apply {
                    ("Apply", "apply", ButtonVariant::Contrast)
                } else {
                    ("Decline", "decline", ButtonVariant::Neutral)
                };
                actions = actions.child(
                    Button::new(t(title))
                        .variant(style)
                        .on_press(move |s: &mut Ink| {
                            if apply && !s.finish_drafts() {
                                return;
                            }
                            if let Some(change) = s
                                .chat
                                .threads
                                .iter_mut()
                                .flat_map(|t| &mut t.turns)
                                .flat_map(|turn| &mut turn.changes)
                                .find(|c| c.proposal.id == id)
                            {
                                change.decide(apply);
                            }
                        })
                        .build(k)
                        .key(format!("chat/{action}/{}", proposal.id)),
                )
            }
        }
        Decision::Pending => return block.child(note(t("Access expired. Ask for a new preview."))),
        Decision::Declined => return block.child(note(t("Declined"))),
        Decision::Failed(e) => return block.child(note(e).color(k.c.danger.fg)),
        Decision::Applied(rev) => {
            let revision = *rev;
            let undone = s
                .history
                .iter()
                .find(|e| e.revision == revision)
                .is_some_and(|e| e.undone);
            if undone {
                return block.child(note(t("Restored")));
            }
            actions = actions.child(note(t("Applied"))).child(
                Button::new(t("Restore"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut Ink| s.undo(Some(revision)))
                    .build(k)
                    .key(format!("chat/restore/{revision}")),
            )
        }
    }
    block.child(actions)
}
