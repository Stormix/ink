use super::{Thread, Turn, avatar, body, caption, note};
use crate::chat::activity::Row;
use crate::{
    icons,
    icons::icon,
    settings::t,
    state::Ink,
    theme::{ink, kit},
};
use ink_provider::{Event, Status, Step, ToolCall};
use rune::{El, ScrollSpec, col, el, row, text};

pub(super) fn status(status: Status) -> El {
    let k = &*kit();
    let (label, glyph, color) = match status {
        Status::Completed => ("Completed", k.glyph.check, ink().presence[1]),
        Status::Running => ("Running", &icons::OPEN_PATH, k.c.text_accent),
        Status::Pending => ("Queued", &icons::QUEUED, k.c.icon_muted),
        Status::Stopped => ("Stopped", &icons::MINUS, k.c.icon_muted),
        Status::Failed => ("Failed", k.glyph.circle_x, k.c.danger.fg),
    };
    icon(glyph, 16.)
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
                .px(4.)
                .items_center()
                .gap(8.)
                .radius(k.radius.sm),
        )
        .key(format!("chat/{key}"))
        .role("button")
        .expanded(open)
        .label(&label)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut Ink, tx: &mut rune::Tx| {
            let thread = s.chat.active();
            if thread.id != id {
                return;
            }
            if !thread.expanded.remove(&key) {
                thread.expanded.insert(key.clone());
            }
            if !open {
                tx.scroll_key_to(format!("chat/{key}"), 4.);
            }
            if thread.parent.is_none() {
                tx.focus(crate::chat::COMPOSER, false);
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
    let mut group = row().gap(8.).items_center();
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

pub(super) fn reply(
    thread: &Thread,
    turn: &Turn,
    index: usize,
    value: &str,
    style: &rune_kit::MarkdownStyle,
) -> Vec<El> {
    let mut parts = Vec::new();
    let mut cursor = 0;
    let mut agent_index = 0;
    let mut follow_ups = turn.follow_ups.iter().enumerate();
    let id = turn.id;
    for (group, rows) in turn.activity.groups().enumerate() {
        let first = &rows[0];
        let key = format!("{id}/{group}");
        let activity = match &first.event {
            Event::Steered => {
                col()
                    .w_full()
                    .gap(12.)
                    .children(follow_ups.by_ref().take(rows.len()).map(|(i, item)| {
                        super::prompt(
                            format!("prompt/{id}/steer/{i}"),
                            &item.layers,
                            None,
                            Some(body(&item.prompt)),
                        )
                    }))
            }
            Event::Tool(_) => {
                let tools: Vec<_> = rows
                    .iter()
                    .filter_map(Row::tool)
                    .map(|tool| {
                        let (actor, index) = tool
                            .parent
                            .as_ref()
                            .and_then(|id| {
                                turn.activity
                                    .agents()
                                    .enumerate()
                                    .find(|(_, a)| &a.id == id)
                            })
                            .map_or((thread.name.as_str(), index), |(i, a)| {
                                (a.name.as_str(), i + 1)
                            });
                        Call { actor, index, tool }
                    })
                    .collect();
                tool_group(thread, &key, &tools)
            }
            Event::Agent(_) => {
                let agents = agent_group(thread, &key, rows, agent_index, style);
                agent_index += rows.len();
                agents
            }
            Event::Plan(steps) if !steps.is_empty() && turn.plan.is_none() => {
                step_group(thread, id, steps)
            }
            _ => continue,
        };
        // A team reply hides the trailing structured plan from the transcript.
        let end = first.offset.min(value.len());
        let text = &value[cursor..end];
        if !text.trim().is_empty() {
            parts.push(super::assistant_reply(
                text,
                format!("chat/reply/{id}/{cursor}"),
                false,
                style,
            ));
        }
        parts.push(activity);
        cursor = end;
    }
    let tail = &value[cursor..];
    if !tail.trim().is_empty() {
        let streaming = thread.sending() && thread.turns.last().is_some_and(|t| t.id == id);
        parts.push(super::assistant_reply(
            tail,
            format!("chat/reply/{id}/{cursor}"),
            streaming,
            style,
        ));
    }
    parts
}

fn step_group(thread: &Thread, id: u64, steps: &[Step]) -> El {
    let k = &*kit();
    let done = steps
        .iter()
        .filter(|step| step.status == Status::Completed)
        .count();
    toggle(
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
                    .py(6.)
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
    )
}

fn agent_group(
    thread: &Thread,
    id: &str,
    rows: &[Row],
    start: usize,
    style: &rune_kit::MarkdownStyle,
) -> El {
    let k = &*kit();
    let summary = group_status(rows.iter().filter_map(Row::agent).map(|a| a.status))
        .unwrap_or_else(|| caption(t("Completed")));
    toggle(
        thread,
        format!("agents/{id}"),
        icon(&icons::FORK, 16.).color(k.c.icon_muted),
        agents_label(rows.len()),
        summary,
        false,
        || {
            indent().children(
                rows.iter()
                    .filter_map(Row::agent)
                    .enumerate()
                    .map(|(i, a)| {
                        toggle(
                            thread,
                            format!("agent/{id}/{i}"),
                            avatar(&a.name, start + i + 1),
                            a.name.clone(),
                            status(a.status),
                            false,
                            || {
                                col()
                                    .w_full()
                                    .pl(27.)
                                    .gap(6.)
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
                    }),
            )
        },
    )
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

fn group_status(states: impl Iterator<Item = Status>) -> Option<El> {
    let mut failed = 0;
    let mut running = 0;
    let mut stopped = 0;
    for state in states {
        match state {
            Status::Failed => failed += 1,
            Status::Running | Status::Pending => running += 1,
            Status::Stopped => stopped += 1,
            Status::Completed => {}
        }
    }
    if failed > 0 {
        Some(caption(format!("{failed} failed")).color(kit().c.danger.fg))
    } else if running > 0 {
        Some(caption(format!("{running} working")).color(kit().c.text_accent))
    } else if stopped > 0 {
        Some(caption(format!("{stopped} stopped")))
    } else {
        None
    }
}

fn tool_label(name: &str) -> &str {
    match name.strip_prefix("mcp__ink__").unwrap_or(name) {
        "get_state" => t("Read canvas"),
        "get_document" => t("Read document"),
        "capture" => t("Capture canvas"),
        "check_shader" => t("Check shader"),
        "list_shader_costs" => t("Read shader costs"),
        "check_motion" => t("Check motion"),
        "export_effect" => t("Export effect code"),
        "execute" => t("Run Ink script"),
        name => name,
    }
}

fn tool_group(thread: &Thread, id: &str, tools: &[Call<'_>]) -> El {
    let k = &*kit();
    if let [call] = tools {
        return toggle(
            thread,
            format!("tools/{id}"),
            icon(&icons::TOOL, 16.).color(k.c.icon_muted),
            tool_label(&call.tool.name).into(),
            status(call.tool.status),
            false,
            || receipt(call, id, 0),
        );
    }
    let label = format!("{} tool calls", tools.len());
    let mut names = Vec::new();
    for call in tools {
        let name = tool_label(&call.tool.name);
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() == 2 {
            break;
        }
    }
    let info = group_status(tools.iter().map(|c| c.tool.status))
        .unwrap_or_else(|| caption(names.join(", ")).max_w(112.).truncate());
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
                    icon(glyph, 16.).color(k.c.icon_muted),
                    tool_label(&c.name).into(),
                    status(c.status),
                    false,
                    || receipt(call, id, i),
                )
            }))
        },
    )
}

fn receipt(call: &Call<'_>, id: &str, i: usize) -> El {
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
        .px(12.)
        .py(8.)
        .gap(6.)
        .fill(k.c.layer_02)
        .radius(k.radius.md)
        .child(
            row()
                .w_full()
                .gap(8.)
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
    if tool_label(&c.name) != c.name {
        detail = detail.child(note(&c.name).selectable(true));
    }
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
