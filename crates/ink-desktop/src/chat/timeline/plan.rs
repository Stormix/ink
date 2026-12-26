use super::{Thread, avatar, body, caption, heading, note, primary, team, trace, usage};
use crate::{icons, settings::t, state::Ink, theme::kit};
use ink_provider::Status;
use rune::{El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant};
use team::Status::*;

fn state(task: &team::Task) -> El {
    match task.status {
        Completed => trace::status(Status::Completed),
        Running => trace::status(Status::Running),
        Queued => caption(t("Queued")),
        Blocked => caption(t("Waiting")),
        Failed => trace::status(Status::Failed),
        Stopped => caption(t("Stopped")),
    }
}

pub(super) fn details(
    thread: &Thread,
    plan: &team::Plan,
    layer: Option<&crate::chat::Layer>,
) -> El {
    let k = &*kit();
    let id = plan.id;
    let done = plan
        .tasks
        .iter()
        .filter(|task| task.status == Completed)
        .count();
    let complete = done == plan.tasks.len();
    let approved = plan.approved();
    trace::toggle(
        thread,
        format!("plan/{id}"),
        icon(&icons::PLAN, 16.).color(k.c.icon_muted),
        t("Team plan").into(),
        trace::progress(done, plan.tasks.len()),
        !complete,
        || {
            let mut list = trace::indent().gap(6.);
            if let Some(notice) = &plan.notice {
                list = list.child(note(notice).color(k.c.danger.fg));
            }
            if !approved {
                list = list
                    .child(heading(t("Shared context")))
                    .child(body(&plan.context));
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
            }
            for (index, task) in plan.tasks.iter().enumerate() {
                let item = if approved {
                    row()
                        .w_full()
                        .gap(8.)
                        .py(3.)
                        .items_center()
                        .child(state(task))
                        .child(note(&task.prompt).shrink().min_w(0.).color(
                            if task.status == Running {
                                k.c.text_accent
                            } else {
                                k.c.text_muted
                            },
                        ))
                } else {
                    let provider = &task.provider;
                    let mut detail = [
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
                        detail.push_str(&format!(" · After {}", names.join(", ")));
                    }
                    col()
                        .w_full()
                        .pt(7.)
                        .gap(4.)
                        .border_sides([1., 0., 0., 0.], k.c.border_base)
                        .child(
                            row()
                                .w_full()
                                .items_center()
                                .gap(7.)
                                .child(avatar(&task.name, index + 1))
                                .child(heading(&task.name).shrink().min_w(0.)),
                        )
                        .child(note(detail))
                        .child(body(&task.prompt))
                };
                list = list.child(item.key(format!("task/{id}/{index}")));
            }
            if !approved {
                list = list
                    .child(note(t(
                        "Each provider gets the shared context and may use credits.",
                    )))
                    .child(
                        primary(t("Start plan"))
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
                    );
            }
            list
        },
    )
}

pub(super) fn team_rows(s: &Ink, thread: &Thread, plan: &team::Plan) -> El {
    let k = &*kit();
    let id = plan.id;
    let complete = plan.tasks.iter().all(|task| task.status == Completed);
    let active = plan
        .tasks
        .iter()
        .any(|task| matches!(task.status, Running | Queued | Blocked));
    let group = trace::toggle(
        thread,
        format!("team/{id}"),
        icon(&icons::FORK, 16.).color(k.c.icon_muted),
        trace::agents_label(plan.tasks.len()),
        caption(if complete { t("Completed") } else { "" }),
        true,
        || {
            let mut list = trace::indent();
            for (index, task) in plan.tasks.iter().enumerate() {
                let child = task.child.and_then(|id| s.chat.find(id));
                let mut line = row().w_full().items_center().gap(4.);
                let mut title = row()
                    .grow(1.)
                    .min_w(0.)
                    .h(34.)
                    .gap(7.)
                    .px(3.)
                    .items_center()
                    .radius(k.radius.sm)
                    .child(avatar(&task.name, index + 1))
                    .child(
                        text(&task.name)
                            .font(k.ty.ui_medium)
                            .max_w(90.)
                            .truncate()
                            .help_when_truncated(&task.name),
                    )
                    .child(
                        caption(&task.prompt)
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                            .help_when_truncated(&task.prompt),
                    )
                    .children(
                        child
                            .and_then(usage::context)
                            .map(|p| caption(format!("{p}%"))),
                    )
                    .child(state(task));
                if let Some(child) = child {
                    let cid = child.id;
                    title = k
                        .interactive(title)
                        .key(format!("chat/child/{cid}"))
                        .role("button")
                        .label(&task.name)
                        .keyboard_focus_only()
                        .on_press(move |s: &mut Ink| s.chat.switch(cid))
                        .child(icon(&icons::CHEVRON_RIGHT, 13.).color(k.c.icon_muted));
                }
                line = line.child(title);
                if let Some(cid) = task.child
                    && task.status == Running
                {
                    line = line.child(
                        Button::new(t("Stop"))
                            .variant(ButtonVariant::GhostMuted)
                            .on_press(move |s: &mut Ink| s.chat.stop_child(cid))
                            .build(k)
                            .key(format!("chat/stop/{cid}")),
                    );
                }
                if matches!(task.status, Stopped | Failed) {
                    line = line.child(
                        Button::new(t("Retry"))
                            .variant(ButtonVariant::Neutral)
                            .on_press(move |s: &mut Ink| {
                                if let Some(plan) = s.chat.plan_mut(id) {
                                    plan.retry(index);
                                }
                            })
                            .build(k)
                            .key(format!("chat/retry/{id}/{index}")),
                    );
                }
                list = list.child(line.key(format!("member/{id}/{index}")));
                if let Some(error) = child.and_then(|c| c.error.as_ref()) {
                    list = list.child(note(error).color(k.c.danger.fg));
                }
            }
            list
        },
    );
    let mut view = col().w_full().child(group);
    if active {
        let running = plan
            .tasks
            .iter()
            .filter(|t| t.status == Running)
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>();
        let label = if running.is_empty() {
            t("Waiting for tasks…").to_owned()
        } else {
            format!("{} working…", running.join(", "))
        };
        view = view.child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .pt(6.)
                .child(trace::status(Status::Running))
                .child(caption(label).shrink().min_w(0.).truncate())
                .child(el().grow(1.))
                .child(
                    Button::new(t("Stop plan"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut Ink| s.chat.stop_plan(id))
                        .build(k)
                        .key(format!("chat/stop-plan/{id}")),
                ),
        );
    }
    view
}
