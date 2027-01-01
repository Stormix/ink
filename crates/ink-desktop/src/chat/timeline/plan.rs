use super::{Actor, Thread, body, caption, note, primary, team, trace, usage};
use crate::chat::signal::waiting;
use crate::icons::icon;
use crate::widgets::Button;
use crate::{icons, settings::t, state::Ink, theme::kit, widgets::mini};
use ink_provider::Status;
use rune::{El, col, row};
use rune_kit::ButtonVariant;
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

pub(super) fn proposal(thread: &Thread, plan: &team::Plan, layers: &[crate::chat::Layer]) -> El {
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
            let mut list = col().w_full().gap(4.);
            if let Some(notice) = &plan.notice {
                list = list.child(note(notice).color(k.c.text_base));
            }

            list = list.child(trace::toggle(
                thread,
                format!("context/{id}"),
                icon(&icons::INFO, 16.).color(k.c.icon_muted),
                t("Shared context").into(),
                caption(&thread.provider.name).max_w(100.).truncate(),
                false,
                || trace::indent().child(body(&plan.context)),
            ));
            if !layers.is_empty()
                && plan
                    .tasks
                    .iter()
                    .any(|task| task.access != team::Access::Off)
            {
                list = list.child(note(format!(
                    "Canvas agents also receive references to {}.",
                    crate::chat::selection::summary(layers)
                )));
            }
            for (index, task) in plan.tasks.iter().enumerate() {
                let provider = &task.provider;
                let mut item = trace::toggle(
                    thread,
                    format!("task/{id}/{index}"),
                    Actor::unassigned(&task.name).mark(),
                    task.name.clone(),
                    caption(t(task.access.label())),
                    false,
                    || {
                        let model = if provider.model.is_empty() {
                            t("Default model")
                        } else {
                            &provider.model
                        };
                        let detail = format!("{}, {model}", provider.name);
                        trace::indent()
                            .gap(6.)
                            .child(note(detail))
                            .child(body(&task.prompt))
                    },
                );
                if provider != &thread.provider || provider.driver == ink_provider::Driver::T3 {
                    let suffix = if provider.driver == ink_provider::Driver::T3 {
                        t(", T3 Code, supervised")
                    } else {
                        ""
                    };
                    item = item.child(note(format!("{}{suffix}", provider.name)).pl(31.));
                }
                if !task.after.is_empty() {
                    let names = task
                        .after
                        .iter()
                        .map(|&i| plan.tasks[i].name.as_str())
                        .collect::<Vec<_>>();
                    item = item.child(note(format!("After {}", names.join(", "))).pl(31.));
                }
                list = list.child(item);
            }

            list.child(
                note(t(
                    "Each provider gets the shared context and may use credits.",
                ))
                .py(6.),
            )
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

pub(super) fn retry(id: u64, index: usize, name: &str, lead: u64) -> El {
    Button::new(t("Retry"))
        .variant(ButtonVariant::Neutral)
        .on_press(move |s: &mut Ink, tx: &mut rune::Tx| {
            if let Some(plan) = s.chat.plan_mut(id)
                && plan.retry(index)
            {
                s.chat.switch(lead);
                tx.focus(crate::chat::COMPOSER, false);
            }
        })
        .build(&kit())
        .label(format!("Retry {name}"))
        .key(format!("chat/retry/{id}/{index}"))
}

pub(super) fn team_rows(s: &Ink, thread: &Thread, plan: &team::Plan) -> El {
    let k = &*kit();
    let id = plan.id;
    let progress = plan.progress();
    let total = plan.tasks.len();
    let done = progress.done;
    let summary = match progress.status {
        Failed => caption(format!("Failed ({done}/{total} done)")).color(k.c.text_base),
        Stopped => caption(format!("Stopped ({done}/{total} done)")),
        Blocked | Queued => caption(format!("Waiting ({done}/{total} done)")),
        _ => caption(format!("{done} of {total} done")),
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
    for (index, task) in plan.tasks.iter().enumerate() {
        let child = task.child.and_then(|id| s.chat.find(id));
        let asks = child.is_some_and(waiting);
        if !open && !asks && !matches!(task.status, Failed | Stopped) {
            continue;
        }
        let meta = row()
            .items_center()
            .gap(6.)
            .children(
                child
                    .and_then(usage::context)
                    .map(|p| caption(format!("{p}%"))),
            )
            .child(if asks {
                caption(t("Waiting for you")).color(k.c.text_base)
            } else {
                state(task.status)
            });
        let (assignment, expanded) = trace::disclosure(
            thread,
            format!("assignment/{id}/{index}"),
            child
                .map_or_else(|| Actor::unassigned(&task.name), |child| child.actor(s))
                .mark(),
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
            line = line.child(mini(
                format!("chat/child/{cid}"),
                &icons::MESSAGE,
                &format!("Open chat with {}", task.name),
                move |s, _| s.chat.switch(cid),
            ));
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
            line = line.child(retry(id, index, &task.name, thread.id));
        }
        view = view.child(line.key(format!("member/{id}/{index}")));
        if expanded {
            view = view.child(col().w_full().pl(31.).pb(8.).child(body(&task.prompt)));
        }
        if (open || expanded)
            && let Some(error) = child.and_then(|c| c.error.as_ref())
        {
            view = view.child(note(error).color(k.c.text_base));
        }
    }
    view
}
