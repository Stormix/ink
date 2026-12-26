use super::{Thread, Turn, avatar, body, caption, note};
use crate::{
    icons,
    settings::t,
    state::Ink,
    theme::{ink, kit},
};
use ink_provider::{Status, ToolCall};
use rune::{El, ScrollSpec, col, el, icon, row, text};

pub(super) fn status(status: Status) -> El {
    let k = &*kit();
    let (label, glyph, color) = match status {
        Status::Completed => ("Completed", k.glyph.check, ink().presence[1]),
        Status::Running => ("Running", &icons::OPEN_PATH, k.c.text_accent),
        Status::Pending => ("Queued", &icons::HISTORY, k.c.icon_muted),
        Status::Stopped => ("Stopped", &icons::MINUS, k.c.icon_muted),
        Status::Failed => ("Failed", k.glyph.circle_x, k.c.danger.fg),
    };
    icon(glyph, 15.)
        .color(color)
        .role("img")
        .label(t(label))
        .help(t(label))
}

pub(super) fn indent() -> El {
    col()
        .w_full()
        .pl(12.)
        .pb(4.)
        .border_sides([0., 0., 0., 1.], kit().c.border_base)
}

pub(super) fn toggle(
    thread: &Thread,
    key: String,
    leading: El,
    label: String,
    meta: El,
    default_open: bool,
    detail: impl FnOnce() -> El,
) -> El {
    let fold_key = format!("fold/{key}");
    let (button, open) = disclosure(thread, key, leading, label, meta, default_open);
    col()
        .key(fold_key)
        .w_full()
        .child(button.w_full())
        .children(open.then(detail))
}

pub(super) fn disclosure(
    thread: &Thread,
    key: String,
    leading: El,
    label: String,
    meta: El,
    default_open: bool,
) -> (El, bool) {
    let k = &*kit();
    let open = thread.expanded.contains(&key) != default_open;
    let id = thread.id;
    let button = k
        .interactive(
            row()
                .h(33.)
                .px(3.)
                .items_center()
                .gap(8.)
                .radius(k.radius.sm),
        )
        .key(format!("chat/{key}"))
        .role("button")
        .expanded(open)
        .label(&label)
        .keyboard_focus_only()
        .on_press(move |s: &mut Ink| {
            let thread = s.chat.active();
            if thread.id == id && !thread.expanded.remove(&key) {
                thread.expanded.insert(key.clone());
            }
        })
        .child(leading)
        .child(
            text(&label)
                .font(k.ty.ui_medium)
                .min_w(0.)
                .grow(1.)
                .shrink()
                .truncate()
                .help_when_truncated(label),
        )
        .child(meta)
        .child(
            icon(
                if open {
                    &icons::CHEVRON_DOWN
                } else {
                    &icons::CHEVRON_RIGHT
                },
                13.,
            )
            .color(k.c.icon_muted),
        );
    (button, open)
}

pub(super) fn progress(done: usize, total: usize) -> El {
    let k = &*kit();
    let mut group = row().gap(7.).items_center();
    if total <= 8 {
        group = group.child(row().gap(2.).children((0..total).map(|i| {
            el().w((38. / total as f32 - 2.).clamp(4., 12.))
                .h(4.)
                .radius(2.)
                .fill(if i < done {
                    ink().presence[1]
                } else {
                    k.c.border_base
                })
        })));
    }
    group.child(caption(format!("{done} of {total}")))
}

pub(super) fn trace(
    s: &Ink,
    thread: &Thread,
    turn: &Turn,
    index: usize,
    style: &rune_kit::MarkdownStyle,
) -> Option<El> {
    let k = &*kit();
    let id = turn.id;
    let activity = &turn.activity;
    let mut tools = Vec::new();
    collect(&mut tools, turn, &thread.name, index);
    if let Some(plan) = &turn.plan {
        for (i, task) in plan.tasks.iter().enumerate() {
            if let Some(first) = task
                .child
                .and_then(|id| s.chat.find(id))
                .and_then(|c| c.turns.first())
            {
                collect(&mut tools, first, &task.name, i + 1);
            }
        }
    }
    if tools.is_empty()
        && activity.steps.is_empty()
        && activity.agents.is_empty()
        && turn.plan.is_none()
    {
        return None;
    }
    let mut trace = col()
        .key(format!("trace/{id}"))
        .w_full()
        .py(5.)
        .border_sides([1., 0., 1., 0.], k.c.border_base);
    if let Some(plan) = &turn.plan {
        trace = trace.child(if plan.approved() {
            super::plan::team_rows(s, thread, plan)
        } else {
            super::plan::proposal(thread, plan, turn.attachment.as_ref())
        });
    } else if !activity.steps.is_empty() {
        let steps = &activity.steps;
        let done = steps
            .iter()
            .filter(|step| step.status == Status::Completed)
            .count();
        trace = trace.child(toggle(
            thread,
            format!("steps/{id}"),
            icon(&icons::PLAN, 16.).color(k.c.icon_muted),
            t("Plan").into(),
            progress(done, steps.len()),
            false,
            || {
                indent().children(steps.iter().map(|step| {
                    row()
                        .w_full()
                        .gap(8.)
                        .py(5.)
                        .items_center()
                        .child(status(step.status))
                        .child(note(&step.text).shrink().min_w(0.).color(
                            if step.status == Status::Running {
                                k.c.text_accent
                            } else {
                                k.c.text_muted
                            },
                        ))
                }))
            },
        ));
    }
    if !tools.is_empty() {
        trace = trace.child(tool_group(thread, id, &tools));
    }
    if !activity.agents.is_empty() {
        let count = activity.agents.len();
        let done = activity
            .agents
            .iter()
            .all(|a| a.status == Status::Completed);
        trace = trace.child(toggle(
            thread,
            format!("agents/{id}"),
            icon(&icons::FORK, 16.).color(k.c.icon_muted),
            agents_label(count),
            caption(if done { t("Completed") } else { "" }),
            true,
            || {
                indent().children(activity.agents.iter().enumerate().map(|(i, a)| {
                    toggle(
                        thread,
                        format!("agent/{id}/{i}"),
                        avatar(&a.name, i + 1),
                        a.name.clone(),
                        status(a.status),
                        false,
                        || {
                            col()
                                .w_full()
                                .pl(27.)
                                .gap(5.)
                                .pb(6.)
                                .children((!a.task.is_empty()).then(|| note(&a.task)))
                                .children((!a.output.is_empty()).then(|| {
                                    super::assistant_reply(
                                        &a.output,
                                        format!("chat/reply/agent/{id}/{i}"),
                                        a.status == Status::Running,
                                        style,
                                    )
                                }))
                        },
                    )
                }))
            },
        ));
    }
    Some(trace)
}

pub(super) fn agents_label(n: usize) -> String {
    if n == 1 {
        t("1 subagent").into()
    } else {
        format!("{n} subagents")
    }
}

struct Call<'a> {
    actor: &'a str,
    index: usize,
    tool: &'a ToolCall,
}

fn collect<'a>(tools: &mut Vec<Call<'a>>, turn: &'a Turn, name: &'a str, index: usize) {
    for tool in turn.activity.calls() {
        let (actor, index) = tool
            .parent
            .as_ref()
            .and_then(|id| {
                turn.activity
                    .agents
                    .iter()
                    .enumerate()
                    .find(|(_, a)| &a.id == id)
            })
            .map_or((name, index), |(i, a)| (a.name.as_str(), i + 1));
        tools.push(Call { actor, index, tool });
    }
}

fn tool_group(thread: &Thread, id: u64, tools: &[Call<'_>]) -> El {
    let k = &*kit();
    let label = if tools.len() == 1 {
        t("1 tool call").into()
    } else {
        format!("{} tool calls", tools.len())
    };
    let mut names = Vec::new();
    for call in tools {
        let name = call
            .tool
            .name
            .strip_prefix("mcp__ink__")
            .unwrap_or(&call.tool.name);
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() == 2 {
            break;
        }
    }
    let info = if tools.iter().any(|c| c.tool.status == Status::Failed) {
        caption(t("Failed")).color(k.c.danger.fg)
    } else {
        caption(names.join(", ")).max_w(112.).truncate()
    };
    toggle(
        thread,
        format!("tools/{id}"),
        icon(&icons::TOOL, 16.).color(k.c.icon_muted),
        label,
        info,
        false,
        || {
            indent().children(tools.iter().enumerate().map(|(i, call)| {
                let c = call.tool;
                let glyph = if c.name.contains("capture") {
                    &icons::IMAGE
                } else {
                    &icons::AGENT
                };
                toggle(
                    thread,
                    format!("tool/{id}/{i}"),
                    icon(glyph, 15.).color(k.c.icon_muted),
                    c.name.clone(),
                    status(c.status),
                    false,
                    || receipt(call, id, i),
                )
            }))
        },
    )
}

fn receipt(call: &Call<'_>, id: u64, i: usize) -> El {
    let k = &*kit();
    let c = call.tool;
    let duration = c.duration_ms.map(|n| {
        if n < 1000 {
            format!("{n} ms")
        } else {
            format!("{:.1} s", n as f64 / 1000.)
        }
    });
    let mut detail = col()
        .w_full()
        .px(11.)
        .py(10.)
        .gap(5.)
        .fill(k.c.layer_02)
        .radius(k.radius.md)
        .child(
            row()
                .w_full()
                .gap(7.)
                .items_center()
                .child(avatar(call.actor, call.index))
                .child(
                    text(call.actor)
                        .font(k.ty.ui_medium)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(el().grow(1.))
                .child(status(c.status))
                .children(duration.map(caption)),
        );
    for (title, value) in [("Input", &c.input), ("Output", &c.output)] {
        if !value.is_empty() {
            let output = col()
                .w_full()
                .max_h(128.)
                .key(format!("chat/detail/{id}/{i}/{title}"))
                .scroll(ScrollSpec::default())
                .child(body(value).font(k.ty.mono));
            detail = detail
                .child(note(t(title)).pt(4.))
                .child(k.scroll_bar(output));
        }
    }
    detail
}
