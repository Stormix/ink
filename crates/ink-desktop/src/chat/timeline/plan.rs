use super::{Thread, avatar, body, caption, heading, note, primary, team, trace, usage};
use crate::{icons, settings::t, state::Ink, theme::kit};
use ink_provider::Status;
use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant};
use team::Status::*;

fn state(status: team::Status) -> El {
    match status {
        Completed => trace::status(Status::Completed),
        Running => trace::status(Status::Running),
        Queued => caption(t("Queued")),
        Blocked => caption(t("Waiting")),
        Failed => trace::status(Status::Failed),
        Stopped => caption(t("Stopped")),
    }
}

pub(super) fn proposal(
    thread: &Thread,
    plan: &team::Plan,
    layer: Option<&crate::chat::Layer>,
) -> El {
    let k = &*kit();
    let id = plan.id;
    trace::toggle(
        thread,
        format!("plan/{id}"),
        icon(&icons::PLAN, 16.).color(k.c.icon_muted),
        t("Team plan").into(),
        caption(trace::agents_label(plan.tasks.len())),
        true,
        || {
            let mut list = trace::indent().gap(6.);
            if let Some(notice) = &plan.notice {
                list = list.child(note(notice).color(k.c.danger.fg));
            }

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
            for (index, task) in plan.tasks.iter().enumerate() {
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
                let item = col()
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
                    .child(body(&task.prompt));
                list = list.child(item.key(format!("task/{id}/{index}")));
            }

            list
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
                )
        },
    )
}

pub(super) fn team_rows(s: &Ink, thread: &Thread, plan: &team::Plan) -> El {
    let k = &*kit();
    let id = plan.id;
    let progress = plan.progress();
    let total = plan.tasks.len();
    let count = format!("{} of {total} done", progress.done);
    let summary = match progress.status {
        Failed => caption(format!("{count} · Failed")).color(k.c.danger.fg),
        Stopped => caption(format!("{count} · Stopped")),
        Blocked | Queued => caption(format!("{count} · Waiting")),
        _ => caption(count),
    };
    let (toggle, open) = trace::disclosure(
        thread,
        format!("team/{id}"),
        match progress.status {
            Queued | Blocked => trace::status(Status::Pending),
            Stopped => trace::status(Status::Stopped),
            status => state(status),
        },
        t("Team").into(),
        summary,
        false,
    );
    let mut header = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(toggle.grow(1.).min_w(0.));
    if progress.active {
        header = header.child(
            Button::new(t("Stop plan"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink| s.chat.stop_plan(id))
                .build(k)
                .key(format!("chat/stop-plan/{id}")),
        );
    }
    let mut view = col().key(format!("fold/team/{id}")).w_full().child(header);
    if !open {
        return view;
    }
    for (index, task) in plan.tasks.iter().enumerate() {
        let child = task.child.and_then(|id| s.chat.find(id));
        let meta = row()
            .items_center()
            .gap(6.)
            .children(
                child
                    .and_then(usage::context)
                    .map(|p| caption(format!("{p}%"))),
            )
            .child(state(task.status));
        let (assignment, expanded) = trace::disclosure(
            thread,
            format!("assignment/{id}/{index}"),
            avatar(&task.name, index + 1),
            task.name.clone(),
            meta,
            false,
        );
        let mut line = row()
            .w_full()
            .items_center()
            .gap(4.)
            .child(assignment.grow(1.).min_w(0.));
        if let Some(child) = child {
            let cid = child.id;
            line = line.child(
                Button::new(t("Open"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut Ink| s.chat.switch(cid))
                    .build(k)
                    .label(format!("Open chat with {}", task.name))
                    .key(format!("chat/child/{cid}")),
            );
            if task.status == Running {
                line = line.child(
                    Button::new(t("Stop"))
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(move |s: &mut Ink| s.chat.stop_child(cid))
                        .build(k)
                        .label(format!("Stop {}", task.name))
                        .key(format!("chat/stop/{cid}")),
                );
            }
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
                    .label(format!("Retry {}", task.name))
                    .key(format!("chat/retry/{id}/{index}")),
            );
        }
        view = view.child(line.key(format!("member/{id}/{index}")));
        if expanded {
            view = view.child(col().w_full().pl(31.).pb(8.).child(body(&task.prompt)));
        }
        if let Some(error) = child.and_then(|c| c.error.as_ref()) {
            view = view.child(note(error).color(k.c.danger.fg));
        }
    }
    view
}
