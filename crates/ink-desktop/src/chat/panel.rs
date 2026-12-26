use ink_provider::Driver;
use rune::{El, EscapeBand, Key, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Select, SelectOption, TextArea};

use super::{Access, Layer, Thread, Visibility, attach, open, send, timeline};
use crate::{
    icons,
    settings::{self, Panel, t, tf},
    state::Ink,
    tabs,
    theme::{kit, menu_kit},
    voice,
    widgets::{mini, surface},
};

pub const COMPOSER: &str = "chat/message";
/// The height of the row of controls under the message.
pub const CONTROLS: f32 = 32.;

fn manage(s: &mut Ink, tx: &mut Tx) {
    settings::open(s, Panel::Providers, tx);
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let chat = &s.chat;
    if chat.visibility == Visibility::Hidden {
        return;
    }
    if chat.visibility == Visibility::Collapsed {
        let label = if chat.threads.iter().any(Thread::sending) {
            "Replying…"
        } else {
            "Chat"
        };
        layer.push(
            surface(row().px(4.).py(4.))
                .pin(None, None, Some(18.), Some(18.))
                .child(
                    Button::new(t(label))
                        .variant(ButtonVariant::Ghost)
                        .leading_with(|c| icon(&icons::MESSAGE, 16.).color(c))
                        .on_press(open)
                        .build(k)
                        .key("chat/restore"),
                ),
        );
        return;
    }

    let [w, h] = s.view.size;
    let width = 400f32.min((w - 24.).max(280.));
    let height = (h - 128.).clamp(340., 728.);
    let offset = chat
        .offset
        .unwrap_or([((w - width) / 2. - 18.).max(0.), 0.]);
    let edge = ((w - width) * 0.5 - 6.).max(0.);
    let top = ((h - height) * 0.5 - 6.).max(0.);
    let offset = [offset[0].clamp(-edge, edge), offset[1].clamp(-top, top)];
    let title = if chat.history {
        t("Chat history").to_owned()
    } else {
        short_label(tabs::title(s, s.tab_id), if width < 360. { 13 } else { 25 })
    };
    let mut popup = Vec::new();
    let mut dialog = Dialog::new("chat", title)
        .open(true)
        .modal(false)
        .click_outside(false)
        .body_padded(false)
        .body_scrollable(false)
        .width(width)
        .height(height)
        .movable(offset, |s: &mut Ink, pos| s.chat.offset = Some(pos))
        .on_close(|s: &mut Ink| {
            voice::chat_closed(s);
            s.chat.visibility = Visibility::Hidden;
        });
    // Setting up voice input needs all the room in the smallest window.
    let cramped = height < 440. && voice::is_offering(s);
    if let Some(thread) = chat.threads.first() {
        dialog = dialog.header_action(mini(
            "chat/history".into(),
            &icons::HISTORY,
            "History",
            |s, _| s.chat.history = !s.chat.history,
        ));
        if chat.history
            || !thread.turns.is_empty()
            || !thread.draft.text.is_empty()
            || thread.attachment.is_some()
            || thread.planning
            || thread.error.is_some()
        {
            dialog = dialog.header_action(
                Button::new(t("New chat"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Ink, tx: &mut Tx| {
                        let access = s.chat.active().access;
                        s.chat.fresh(access, false, false);
                        tx.focus(COMPOSER, false);
                    })
                    .build(k)
                    .key("chat/new"),
            );
        }
        let body = if chat.history {
            history(s).key("chat/history-view")
        } else if let Some(review) = timeline::active_review(s, thread) {
            review
        } else {
            let mut conversation = col()
                .key("chat/conversation")
                .w_full()
                .h_full()
                .min_h(0.)
                .preserve_focus_on_press(true);
            if cramped {
                conversation = conversation.child(
                    k.scroll_bar(
                        col()
                            .key("chat/setup")
                            .grow(1.)
                            .min_h(0.)
                            .scroll(ScrollSpec::default())
                            .children(voice::card(s)),
                    ),
                );
            } else {
                conversation = conversation
                    .child(agent_tabs(s, thread, &mut popup, width))
                    .child(timeline::messages(s, thread))
                    .children(voice::card(s));
            }
            if let Some(parent) = thread.parent
                && !chat.can_message(thread)
                && thread.draft.text.is_empty()
                && thread.dictation.is_none()
            {
                conversation.child(agent_footer(s, thread, parent, &mut popup))
            } else {
                conversation.child(composer(s, thread, &mut popup, width, height))
            }
        };
        dialog = dialog.child(body);
    } else if s.ext.settings.t3.scanning {
        dialog = dialog.child(text(t("Looking for providers…")).font(k.ty.ui).px(16.));
    } else {
        dialog = dialog.child(
            col()
                .w_full()
                .h_full()
                .center()
                .gap(12.)
                .child(text(t("Add a provider to start a chat.")).font(k.ty.ui))
                .child(
                    Button::new(t("Add provider"))
                        .on_press(manage)
                        .build(k)
                        .key("chat/add"),
                ),
        );
    }
    dialog
        .header_action(mini(
            "chat/collapse".into(),
            &icons::MINUS,
            "Collapse chat",
            |s, _| {
                s.chat.visibility = Visibility::Collapsed;
            },
        ))
        .build(&crate::theme::chat_kit(), layer);
    layer.extend(
        popup
            .into_iter()
            .map(|el| el.escape_band(EscapeBand::POPOVER)),
    );
}

fn short_label(value: &str, len: usize) -> String {
    let mut chars = value.chars();
    let mut label: String = chars.by_ref().take(len).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

fn follow_button(s: &Ink, thread: &Thread) -> Option<El> {
    let k = &*kit();
    thread.grant.as_ref().and_then(|g| {
        let id = g.session().to_owned();
        if !crate::canvas::others(s).any(|p| p.session == id) {
            return None;
        }
        let active = s.following.as_ref() == Some(&id);
        Some(
            Button::new(t(if active { "Unfollow" } else { "Follow" }))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut Ink| {
                    s.following = if active { None } else { Some(id.clone()) }
                })
                .build(k)
                .key("chat/follow"),
        )
    })
}

fn queued_message(thread: &Thread) -> Option<El> {
    let item = thread.queued.as_ref()?;
    let k = &*kit();
    let label = if item.paused { "Draft" } else { "Queued" };
    Some(
        row()
            .key("chat/queued")
            .w_full()
            .items_center()
            .gap(5.)
            .child(
                text(t(label))
                    .font(k.ty.small_medium)
                    .color(k.c.text_accent)
                    .help(t(if item.paused {
                        "Unsent draft"
                    } else {
                        "Sends when this reply finishes"
                    })),
            )
            .child(
                text(&item.draft.text)
                    .font(k.ty.small)
                    .min_w(0.)
                    .shrink()
                    .grow(1.)
                    .truncate()
                    .help_when_truncated(&item.draft.text),
            )
            .child(
                Button::new(t(if thread.draft.text.is_empty() {
                    "Edit"
                } else {
                    "Swap"
                }))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(thread.dictation.is_some())
                .on_press(|s: &mut Ink, tx: &mut Tx| {
                    s.chat.active().edit_queued();
                    tx.focus(COMPOSER, false);
                })
                .build(k)
                .key("chat/queue-edit"),
            )
            .child(mini(
                "chat/queue-remove".into(),
                &icons::CLOSE,
                "Remove",
                |s, tx| {
                    s.chat.active().queued = None;
                    tx.focus(COMPOSER, false);
                },
            )),
    )
}

fn stop_button(thread: &Thread, k: &rune_kit::Kit) -> El {
    let id = thread.id;
    Button::new(t(if thread.stopping() {
        "Stopping…"
    } else {
        "Stop"
    }))
    .variant(ButtonVariant::Neutral)
    .disabled(thread.stopping())
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        s.chat.stop_child(id);
        if s.chat.active().parent.is_none() {
            tx.focus(COMPOSER, false);
        }
    })
    .build(k)
    .key("chat/stop")
}

fn agent_footer(s: &Ink, thread: &Thread, parent: u64, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let action = if thread.sending() {
        stop_button(thread, k)
    } else {
        Button::new(t("Back to lead"))
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut Ink| s.chat.switch(parent))
            .build(k)
            .key("chat/back-to-lead")
    };
    let model = super::picker::label(&s.ext.settings.t3, &thread.provider);
    row()
        .key("chat/agent-status")
        .w_full()
        .h(42.)
        .px(12.)
        .items_center()
        .gap(7.)
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .children(timeline::latest(thread, true))
        .child(
            text(&model)
                .font(k.ty.small_medium)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(model),
        )
        .child(
            text(t(thread.access.label()))
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .children(timeline::usage(thread, layer))
        .children(follow_button(s, thread))
        .child(action)
}

fn agent_status(thread: &Thread) -> &'static str {
    match thread.run {
        super::Run::New => t("Queued"),
        super::Run::Sending(_) if thread.stopping() => t("Stopping…"),
        super::Run::Sending(_) => t("Working"),
        super::Run::Ready(_) => t("Completed"),
        super::Run::Stopped => t("Stopped"),
        super::Run::Failed => t("Failed"),
    }
}

fn agent_tabs(s: &Ink, thread: &Thread, layer: &mut Vec<El>, width: f32) -> El {
    let k = &*kit();
    let lead = thread
        .parent
        .and_then(|id| s.chat.find(id))
        .unwrap_or(thread);
    // Keep task order even though switching a conversation moves it to the front of history.
    let plan = lead
        .turns
        .iter()
        .rev()
        .filter_map(|turn| turn.plan.as_ref())
        .find(|plan| {
            plan.tasks.iter().any(|task| {
                task.child.is_some() && (thread.parent.is_none() || task.child == Some(thread.id))
            })
        });
    let mut children: Vec<_> = plan
        .into_iter()
        .flat_map(|plan| plan.tasks.iter().enumerate())
        .filter_map(|(i, task)| Some((i + 1, s.chat.find(task.child?)?)))
        .collect();
    if thread.parent.is_some() && !children.iter().any(|(_, c)| c.id == thread.id) {
        children.push((children.len() + 1, thread));
    }
    let limit = if width < 360. { 1 } else { 2 };
    let overflow = children.len() > limit;
    if overflow
        && let Some(i) = children.iter().position(|(_, child)| child.id == thread.id)
        && i >= limit
    {
        children.swap(limit - 1, i);
    }
    if children.is_empty() {
        return el().h(0.);
    }
    let mut tabs = row()
        .key("chat/agents")
        .w_full()
        .h(36.)
        .items_center()
        .px(12.)
        .gap(6.)
        .border_sides([0., 0., 1., 0.], k.c.border_base);
    let active = thread.id == lead.id;
    let mut lead_tab = row().key("chat/lead-tab").h(35.).items_center();
    if active {
        lead_tab = lead_tab
            .border_sides([0., 0., 2., 0.], k.c.border_focus)
            .gap(7.)
            .px(6.)
            .child(timeline::avatar(&lead.name, 0))
            .child(text(t("Lead")).font(k.ty.ui_medium))
            .help(&lead.name);
    } else {
        let id = lead.id;
        lead_tab = lead_tab.child(
            k.interactive(
                row()
                    .key("chat/lead")
                    .h(32.)
                    .items_center()
                    .gap(7.)
                    .px(6.)
                    .radius(k.radius.sm),
            )
            .role("button")
            .keyboard_focus_only()
            .label(t("Back to lead"))
            .help(&lead.name)
            .on_press(move |s: &mut Ink| s.chat.switch(id))
            .child(timeline::avatar(&lead.name, 0))
            .child(text(t("Lead")).font(k.ty.ui_medium).color(k.c.text_muted)),
        );
    }
    tabs = tabs.child(lead_tab);
    for &(index, child) in children.iter().take(limit) {
        let id = child.id;
        let current = thread.id == id;
        let mut tab = row()
            .key(format!("chat/agent/{id}"))
            .w(0.)
            .grow(1.)
            .shrink()
            .h(35.)
            .items_center()
            .gap(6.)
            .px(5.);
        if current {
            tab = tab.border_sides([0., 0., 2., 0.], k.c.border_focus);
        }
        tabs = tabs.child(
            k.interactive(tab)
                .role("button")
                .label(format!("{} · {}", child.name, agent_status(child)))
                .a11y_selected(current)
                .keyboard_focus_only()
                .help(format!(
                    "{} · {} · {}",
                    child.name,
                    agent_status(child),
                    child.provider.name
                ))
                .on_press(move |s: &mut Ink| s.chat.switch(id))
                .child(timeline::avatar(&child.name, index))
                .child(
                    text(&child.name)
                        .font(k.ty.ui_medium)
                        .truncate()
                        .min_w(0.)
                        .shrink()
                        .color(if current {
                            k.c.text_base
                        } else {
                            k.c.text_muted
                        }),
                )
                .children(match child.run {
                    super::Run::Failed => Some(icon(k.glyph.circle_x, 14.).color(k.c.danger.fg)),
                    super::Run::Sending(_) => {
                        Some(icon(&icons::OPEN_PATH, 14.).color(k.c.text_accent))
                    }
                    super::Run::Stopped => Some(icon(&icons::MINUS, 14.).color(k.c.icon_muted)),
                    _ => None,
                }),
        );
    }
    if overflow {
        tabs = tabs.child(
            Select::options(
                "chat/more-agents",
                children.iter().skip(limit).map(|(_, c)| {
                    SelectOption::new(
                        c.id.to_string(),
                        format!("{} · {}", c.name, agent_status(c)),
                    )
                }),
            )
            .placeholder(format!("+{}", children.len() - limit))
            .label(t("More agents"))
            .menu_min_width(252.)
            .open_state(&s.chat.more_agents, |s: &mut Ink| &mut s.chat.more_agents)
            .on_choose(|s: &mut Ink, value, _| {
                if let Ok(id) = value.parse() {
                    s.chat.switch(id);
                }
            })
            .build(&menu_kit(), layer),
        );
    }
    tabs
}

fn composer(s: &Ink, thread: &Thread, layer: &mut Vec<El>, width: f32, height: f32) -> El {
    let k = &*kit();
    let compact = width < 365.;
    let narrow = width < 320.;
    let short = height < 350.;
    let prompt = if thread.planning {
        t("What should the team do?").to_owned()
    } else {
        tf("Message {0}…", &[&short_label(&thread.name, 28)])
    };
    let field = TextArea::new(&thread.draft)
        .label(t("Message"))
        .placeholder(prompt)
        .plain()
        .width(None)
        .auto_grow(1, if short { 2 } else { 5 })
        .on_edit(|s: &mut Ink| &mut s.chat.active().draft)
        .on_submit(send)
        .on_key(|_: &mut Ink, e, tx| {
            if e.key == Key::Escape {
                tx.blur();
                return true;
            }
            false
        })
        .build(k)
        .key(COMPOSER);
    let from_t3 = thread.provider.driver == Driver::T3;
    let action = if thread.sending() {
        row()
            .items_center()
            .gap(2.)
            .children(
                (!thread.draft.text.trim().is_empty() && s.chat.can_message(thread)).then(|| {
                    Button::new(t("Queue"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(send)
                        .build(k)
                        .key("chat/queue")
                        .help(t("Send after this reply · Enter"))
                }),
            )
            .child(stop_button(thread, k))
    } else {
        let enabled = (!thread.draft.text.trim().is_empty() || voice::is_awaited(s))
            && s.chat.can_message(thread)
            && (!from_t3 || ink_provider::t3::connected());
        let button = row()
            .key("chat/send")
            .role("button")
            .label(t("Send"))
            .help(t("Send"))
            .size(30., 30.)
            .radius(15.)
            .center()
            .aria_disabled(!enabled);
        if enabled {
            k.interactive(button.fill(k.c.bg_accent))
                .keyboard_focus_only()
                .on_press(send)
                .child(icon(&icons::UP, 17.).color(rune_kit::legible_on_all(
                    k.c.submit_fg,
                    &[k.c.bg_accent],
                    4.5,
                )))
        } else {
            button
                .fill(k.c.surface_raised)
                .child(icon(&icons::UP, 17.).color(k.c.icon_muted))
        }
    };
    let recorder = voice::recorder(s, (!thread.sending()).then(|| action.clone()));
    let mut controls = row()
        .w_full()
        .h(CONTROLS)
        .items_center()
        .gap(if compact { 2. } else { 5. });
    let access = thread.access;
    let planning = thread.planning;
    let can_share = s.server.is_some();
    if thread.parent.is_none() {
        if can_share {
            let can_attach = s.single().is_some() && access != Access::Off;
            let hint = if access == Access::Off {
                "Choose Review only or Ask to edit to attach a layer"
            } else if s.single().is_none() {
                "Select a layer to attach"
            } else {
                "Attach selected layer"
            };
            let add = row()
                .key("chat/attach")
                .size(24., 28.)
                .center()
                .radius(k.radius.sm)
                .role("button")
                .label(t("Attach selected layer"))
                .help(t(hint))
                .aria_disabled(!can_attach);
            let add = if can_attach {
                k.interactive(add).keyboard_focus_only().on_press(attach)
            } else {
                add
            };
            controls = controls.child(add.child(icon(&icons::PLUS, 17.).color(if can_attach {
                k.c.icon_base
            } else {
                k.c.icon_muted
            })));
        }
    }
    if thread.parent.is_none() && !thread.sending() {
        let mut plan = row()
            .key("chat/plan")
            .h(28.)
            .items_center()
            .gap(5.)
            .px(5.)
            .radius(k.radius.sm);
        if planning {
            plan = plan.fill(k.c.hover);
        }
        let tone = if planning {
            k.c.text_accent
        } else {
            k.c.text_base
        };
        if !compact {
            plan = plan.child(icon(&icons::PLAN, 15.).color(tone));
        }
        let label = if thread.turns.is_empty() {
            "Plan"
        } else if planning {
            "Exit plan"
        } else {
            "New plan"
        };
        plan = plan.child(text(t(label)).font(k.ty.small_medium).color(tone));
        controls = controls.child(
            k.interactive(plan)
                .role("button")
                .label(t(label))
                .keyboard_focus_only()
                .a11y_selected(planning)
                .help(t(if planning {
                    "Move this draft to a new regular chat"
                } else {
                    "Move this draft to a new team chat"
                }))
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    s.chat.fresh(access, !planning, true);
                    tx.focus(COMPOSER, false);
                }),
        );
    }
    controls = controls.child(
        super::picker::button(s, thread, layer)
            .min_w(0.)
            .grow(1.)
            .shrink(),
    );
    let access_button = if thread.parent.is_some() {
        Some(
            text(t(access.label()))
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
    } else if can_share {
        let options = [
            (Access::Propose, "You approve each edit"),
            (Access::Review, "View the canvas"),
            (Access::Off, "Keep the canvas private"),
        ]
        .map(|(a, detail)| {
            SelectOption::new(a.label(), format!("{} · {}", t(a.label()), t(detail)))
                .group(t("Changing access starts a new chat"))
        });
        let mut picker = Select::options("chat/access", options)
            .label(t("Canvas access"))
            .control_size(ControlSize::Small);
        if !narrow {
            picker = picker.icon(if access == Access::Review {
                &icons::EYE
            } else {
                &icons::SHIELD
            });
        }
        Some(
            picker
                .menu_min_width(300.)
                .press_on_return(true)
                .current(Some(access.label()))
                .current_label(Some(t(access.label())))
                .open_state(&s.chat.access_picker, |s: &mut Ink| {
                    &mut s.chat.access_picker
                })
                .on_choose(move |s: &mut Ink, value, tx| {
                    let level = match value {
                        "Review only" => Access::Review,
                        "Ask to edit" => Access::Propose,
                        _ => Access::Off,
                    };
                    if level != access {
                        s.chat.fresh(level, planning, true);
                        tx.focus(COMPOSER, false)
                    }
                })
                .build(&menu_kit(), layer)
                .help(t("Changing canvas access starts a new conversation.")),
        )
    } else {
        None
    };
    let follow = follow_button(s, thread);

    let scope = if let Some(attached) = &thread.attachment {
        Some(
            row()
                .key("chat/attachment")
                .min_w(0.)
                .shrink()
                .items_center()
                .gap(3.)
                .pl(3.)
                .pr(1.)
                .h(26.)
                .radius(k.radius.sm)
                .fill(k.c.surface_raised)
                .child(attachment(attached))
                .child(mini(
                    "chat/remove".into(),
                    &icons::CLOSE,
                    "Remove attachment",
                    |s, _| s.chat.active().attachment = None,
                )),
        )
    } else if from_t3 && (access == Access::Off || s.single().is_none()) {
        Some(
            text(t("T3 Code · Scratch"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
    } else if !short
        && follow.is_none()
        && can_share
        && access != Access::Off
        && s.single().is_some()
        && thread.parent.is_none()
    {
        Some(
            k.interactive(
                row()
                    .key("chat/selection")
                    .min_w(0.)
                    .shrink()
                    .h(24.)
                    .px(4.)
                    .radius(k.radius.sm)
                    .items_center(),
            )
            .role("button")
            .label(t("Attach selection"))
            .keyboard_focus_only()
            .on_press(attach)
            .child(
                text(t("Attach selection"))
                    .truncate()
                    .min_w(0.)
                    .shrink()
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            ),
        )
    } else {
        None
    };
    let latest = timeline::latest(thread, scope.is_some() || follow.is_some());
    let scope =
        (scope.is_some() || follow.is_some() || access_button.is_some() || latest.is_some()).then(
            || {
                row()
                    .key("chat/scope")
                    .w_full()
                    .items_center()
                    .gap(5.)
                    .px(4.)
                    .min_h(24.)
                    .children(latest)
                    .children(scope)
                    .child(el().grow(1.))
                    .children(follow)
                    .children(access_button)
            },
        );
    let border = if thread.draft.focused {
        k.c.border_strong
    } else {
        k.c.border_base
    };
    col().w_full().px(11.).pb(11.).pt(5.).child(
        col()
            .w_full()
            .radius(13.)
            .border(1., border)
            .fill(k.c.layer_02)
            .px(8.)
            .py(8.)
            .gap(4.)
            .children(queued_message(thread))
            .children(scope)
            .child(
                row()
                    .w_full()
                    .items_start()
                    .child(field.min_w(0.).shrink())
                    .children(timeline::usage(thread, layer)),
            )
            .children(voice::notice(s))
            .child(recorder.unwrap_or_else(|| controls.children(voice::button(s)).child(action))),
    )
}

pub(super) fn attachment(layer: &Layer) -> El {
    let k = &*kit();
    row()
        .min_w(0.)
        .shrink()
        .gap(6.)
        .items_center()
        .children(layer.image.as_ref().map(|img| {
            el().size(18., 18.)
                .radius(k.radius.sm)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit)
        }))
        .child(
            text(&layer.name)
                .font(k.ty.small_medium)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .help(format!("{} · {}", layer.name, layer.id))
}
fn history(s: &Ink) -> El {
    let k = &*kit();
    let mut list = col()
        .key("chat/threads")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(10.)
        .py(8.)
        .gap(3.)
        .scroll(ScrollSpec::default());
    for thread in &s.chat.threads {
        let id = thread.id;
        if let Some(parent) = thread.parent
            && thread.turns.len() == 1
            && thread.draft.text.is_empty()
            && thread.dictation.is_none()
            && s.chat.find(parent).is_some_and(|lead| {
                lead.turns
                    .iter()
                    .filter_map(|turn| turn.plan.as_ref())
                    .any(|plan| {
                        plan.approved() && plan.tasks.iter().any(|task| task.child == Some(id))
                    })
            })
        {
            continue;
        }
        let title = if thread.parent.is_some() {
            thread.name.as_str()
        } else {
            thread.turns.first().map_or_else(
                || {
                    if thread.draft.text.is_empty() {
                        t("New chat")
                    } else {
                        &thread.draft.text
                    }
                },
                |turn| turn.prompt.as_str(),
            )
        };
        let meta = if thread.queued.as_ref().is_some_and(|item| !item.paused) {
            "Queued"
        } else if thread.sending() {
            "Replying…"
        } else if thread.parent.is_some() {
            "Agent"
        } else if thread.planning {
            "Plan"
        } else {
            "Chat"
        };
        list = list.child(
            k.interactive(
                col()
                    .key(format!("chat/thread/{id}"))
                    .w_full()
                    .gap(4.)
                    .px(10.)
                    .py(9.)
                    .radius(k.radius.md),
            )
            .role("button")
            .label(title)
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| s.chat.switch(id))
            .child(text(title).font(k.ty.ui_medium).truncate())
            .child(
                text(format!(
                    "{} · {} · {}",
                    super::picker::label(&s.ext.settings.t3, &thread.provider),
                    t(meta),
                    t(thread.access.label())
                ))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
            ),
        )
    }
    col().w_full().h_full().child(k.scroll_bar(list))
}
